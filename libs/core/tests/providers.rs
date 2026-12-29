#![allow(clippy::unwrap_used)]

use chrono::{Duration, Utc};
use matos_common::{CoreError, OrganizationId, ProviderKeyId};
use matos_core::{
    MatosUseCase,
    domain::{
        agent::SecretToken,
        authorization::Subject,
        provider::{
            KeyAuth, KeyPriority, ModelAssignments, ModelRef, ProviderAccess, ProviderKind,
            RoutingStrategy,
            keys::{AddKey, ChangeKey, KeyOwner},
            ports::{CatalogModel, ModelCatalog},
            service::PutProvider,
        },
        run::service::SubmitTranscript,
    },
    infrastructure::{crypto::SecretCipher, postgres},
};
use sqlx::PgPool;
use uuid::Uuid;

const SECRET: &str = "sk-ant-api03-supersecretvalue-a1b2";

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

async fn pool() -> Option<PgPool> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    Some(postgres::connect(&url, 2).await.unwrap())
}

async fn organization(pool: &PgPool) -> OrganizationId {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(id)
    .bind(format!("test-{}", id.simple()))
    .bind(format!("http://idp.test/realms/{id}"))
    .execute(pool)
    .await
    .unwrap();
    OrganizationId(id)
}

fn subject(organization_id: OrganizationId, is_admin: bool) -> Subject {
    Subject {
        id: "user-1".into(),
        organization_id,
        actor: None,
        is_admin,
    }
}

fn usecase(pool: &PgPool) -> MatosUseCase {
    MatosUseCase::with_test_policies(pool.clone())
        .with_secrets_cipher(SecretCipher::new(&[7u8; 32]).unwrap())
}

fn anthropic(subject: Subject) -> PutProvider {
    PutProvider {
        subject,
        kind: ProviderKind::Anthropic,
        secret: SecretToken::new(SECRET),
        base_url: None,
    }
}

struct FakeCatalog;

impl ModelCatalog for FakeCatalog {
    async fn list_models(&self, access: &ProviderAccess) -> Result<Vec<CatalogModel>, CoreError> {
        let model = |id: &str, chat: bool, embeddings: bool| CatalogModel {
            provider: access.kind,
            id: id.into(),
            display_name: id.into(),
            chat,
            embeddings,
            transcription: id.contains("whisper"),
            ocr: false,
            image_input: false,
            pdf_input: false,
            context_window: Some(200_000),
            input_price_per_mtok_micros: None,
            output_price_per_mtok_micros: None,
        };
        match access.kind {
            ProviderKind::Anthropic => Ok(vec![model("claude-haiku-5-5", true, false)]),
            ProviderKind::Mistral => Err(CoreError::Internal("mistral is down".into())),
            ProviderKind::OpenAi => Ok(vec![model("gpt-6-luna", true, false)]),
            ProviderKind::Google => Ok(vec![model("gemini-3.8-flash", true, false)]),
            ProviderKind::OpenAiCompatible => Ok(vec![
                model("qwen2.5:7b-instruct", true, false),
                model("bge-m3", false, true),
                model("whisper-large-v3", false, false),
            ]),
        }
    }
}

fn model_ref(provider: ProviderKind, model: &str) -> ModelRef {
    ModelRef {
        provider,
        model: model.into(),
        key: None,
    }
}

fn assignments(chat: ModelRef) -> ModelAssignments {
    ModelAssignments {
        extractor: chat.clone(),
        judge: chat.clone(),
        writer: chat,
        embeddings: model_ref(ProviderKind::OpenAiCompatible, "bge-m3"),
        transcriber: None,
        reader: None,
        captain: None,
        integrator: None,
        router: None,
        executor: Default::default(),
        fallbacks: Default::default(),
    }
}

async fn configure_local_endpoint(usecase: &MatosUseCase, organization_id: OrganizationId) {
    usecase
        .put_provider(PutProvider {
            subject: subject(organization_id, true),
            kind: ProviderKind::OpenAiCompatible,
            secret: SecretToken::new(""),
            base_url: Some("http://localhost:11434/v1".into()),
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn a_key_is_stored_sealed_and_never_listed() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);

    let stored = usecase
        .put_provider(anthropic(admin.clone()))
        .await
        .unwrap();
    let listed = usecase.list_providers(admin).await.unwrap();

    assert_eq!(stored.preview, "…a1b2");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].kind, ProviderKind::Anthropic);
    assert_eq!(listed[0].keys[0].preview, "…a1b2");
    assert!(!format!("{listed:?}").contains("supersecret"));
    let ciphertext: Vec<u8> = sqlx::query_scalar(
        "SELECT ciphertext FROM provider_credentials WHERE organization_id = $1",
    )
    .bind(organization_id.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        !ciphertext
            .windows(SECRET.len())
            .any(|window| window == SECRET.as_bytes())
    );
    let access = usecase
        .provider_access(organization_id, ProviderKind::Anthropic)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(access.secret.expose(), SECRET);
}

#[tokio::test]
async fn a_member_who_is_not_admin_is_refused_and_the_denial_is_audited() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let member = subject(organization_id, false);

    let put = usecase.put_provider(anthropic(member.clone())).await;
    let delete = usecase
        .delete_provider_key(member.clone(), KeyOwner::Organization, ProviderKeyId::new())
        .await;
    let listed = usecase.list_providers(member).await.unwrap();

    assert!(matches!(put, Err(CoreError::Forbidden { .. })));
    assert!(matches!(delete, Err(CoreError::Forbidden { .. })));
    assert!(listed.is_empty());
    let denials: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM authorization_decisions WHERE organization_id = $1 AND action = 'provider.manage' AND NOT allowed",
    )
    .bind(organization_id.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(denials, 2);
}

#[tokio::test]
async fn replacing_and_deleting_a_provider() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);

    usecase
        .put_provider(anthropic(admin.clone()))
        .await
        .unwrap();
    let stored = usecase
        .put_provider(PutProvider {
            secret: SecretToken::new("sk-ant-other-key-9z9z"),
            ..anthropic(admin.clone())
        })
        .await
        .unwrap();
    let access = usecase
        .provider_access(organization_id, ProviderKind::Anthropic)
        .await
        .unwrap()
        .unwrap();
    usecase
        .delete_provider_key(admin.clone(), KeyOwner::Organization, stored.id)
        .await
        .unwrap();
    let again = usecase
        .delete_provider_key(admin, KeyOwner::Organization, stored.id)
        .await;

    assert_eq!(access.secret.expose(), "sk-ant-other-key-9z9z");
    assert!(matches!(again, Err(CoreError::NotFound)));
    assert!(
        usecase
            .provider_access(organization_id, ProviderKind::Anthropic)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn invalid_providers_are_refused() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);

    let no_key = usecase
        .put_provider(PutProvider {
            secret: SecretToken::new(""),
            ..anthropic(admin.clone())
        })
        .await;
    let no_url = usecase
        .put_provider(PutProvider {
            kind: ProviderKind::OpenAiCompatible,
            base_url: None,
            ..anthropic(admin)
        })
        .await;

    assert!(matches!(no_key, Err(CoreError::Invalid(_))));
    assert!(matches!(no_url, Err(CoreError::Invalid(_))));
}

#[tokio::test]
async fn without_a_secrets_key_nothing_can_be_stored() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = MatosUseCase::with_test_policies(pool.clone());

    let put = usecase
        .put_provider(anthropic(subject(organization_id, true)))
        .await;
    let access = usecase
        .provider_access(organization_id, ProviderKind::Anthropic)
        .await
        .unwrap();

    assert!(matches!(put, Err(CoreError::Internal(_))));
    assert!(access.is_none());
}

#[tokio::test]
async fn the_catalog_lists_configured_providers_and_reports_the_ones_that_fail() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);
    let anthropic_key = usecase
        .put_provider(anthropic(admin.clone()))
        .await
        .unwrap();
    usecase
        .put_provider(PutProvider {
            kind: ProviderKind::Mistral,
            ..anthropic(admin.clone())
        })
        .await
        .unwrap();

    let listing = usecase
        .list_models(subject(organization_id, false), &FakeCatalog)
        .await
        .unwrap();
    let tested = usecase
        .test_provider_key(
            admin.clone(),
            KeyOwner::Organization,
            anthropic_key.id,
            &FakeCatalog,
        )
        .await
        .unwrap()
        .unwrap();
    let refused = usecase
        .test_provider_key(
            subject(organization_id, false),
            KeyOwner::Organization,
            anthropic_key.id,
            &FakeCatalog,
        )
        .await;

    assert_eq!(listing.models.len(), 1);
    assert_eq!(listing.models[0].id, "claude-haiku-5-5");
    assert_eq!(listing.failures.len(), 1);
    assert_eq!(listing.failures[0].provider, ProviderKind::Mistral);
    assert_eq!(tested.len(), 1);
    assert!(matches!(refused, Err(CoreError::Forbidden { .. })));
}

#[tokio::test]
async fn assignments_are_validated_against_providers_and_the_catalog() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);
    let haiku = assignments(model_ref(ProviderKind::Anthropic, "claude-haiku-5-5"));

    assert!(
        usecase
            .get_model_assignments(admin.clone())
            .await
            .unwrap()
            .is_none()
    );
    let unconfigured = usecase
        .put_model_assignments(admin.clone(), haiku.clone(), &FakeCatalog)
        .await;
    usecase
        .put_provider(anthropic(admin.clone()))
        .await
        .unwrap();
    configure_local_endpoint(&usecase, organization_id).await;
    let unknown_model = usecase
        .put_model_assignments(
            admin.clone(),
            assignments(model_ref(ProviderKind::Anthropic, "claude-nope")),
            &FakeCatalog,
        )
        .await;
    let chat_as_embeddings = usecase
        .put_model_assignments(
            admin.clone(),
            ModelAssignments {
                embeddings: model_ref(ProviderKind::OpenAiCompatible, "qwen2.5:7b-instruct"),
                ..haiku.clone()
            },
            &FakeCatalog,
        )
        .await;
    let non_admin = usecase
        .put_model_assignments(subject(organization_id, false), haiku.clone(), &FakeCatalog)
        .await;
    let stored = usecase
        .put_model_assignments(admin.clone(), haiku.clone(), &FakeCatalog)
        .await
        .unwrap();
    let read_by_member = usecase
        .get_model_assignments(subject(organization_id, false))
        .await
        .unwrap();

    assert!(matches!(unconfigured, Err(CoreError::Invalid(_))));
    assert!(matches!(unknown_model, Err(CoreError::Invalid(_))));
    assert!(matches!(chat_as_embeddings, Err(CoreError::Invalid(_))));
    assert!(matches!(non_admin, Err(CoreError::Forbidden { .. })));
    assert_eq!(stored, haiku);
    assert_eq!(read_by_member, Some(haiku.clone()));
    assert_eq!(
        usecase
            .model_assignments_for(organization_id)
            .await
            .unwrap(),
        Some(haiku)
    );
}

#[tokio::test]
async fn the_transcriber_is_optional_never_anthropic_and_needs_a_transcription_model() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);
    usecase
        .put_provider(anthropic(admin.clone()))
        .await
        .unwrap();
    configure_local_endpoint(&usecase, organization_id).await;
    let haiku = assignments(model_ref(ProviderKind::Anthropic, "claude-haiku-5-5"));
    let with = |transcriber: ModelRef| ModelAssignments {
        transcriber: Some(transcriber),
        ..haiku.clone()
    };

    let on_anthropic = usecase
        .put_model_assignments(
            admin.clone(),
            with(model_ref(ProviderKind::Anthropic, "claude-haiku-5-5")),
            &FakeCatalog,
        )
        .await;
    let not_a_transcriber = usecase
        .put_model_assignments(
            admin.clone(),
            with(model_ref(
                ProviderKind::OpenAiCompatible,
                "qwen2.5:7b-instruct",
            )),
            &FakeCatalog,
        )
        .await;
    let stored = usecase
        .put_model_assignments(
            admin.clone(),
            with(model_ref(
                ProviderKind::OpenAiCompatible,
                "whisper-large-v3",
            )),
            &FakeCatalog,
        )
        .await
        .unwrap();
    let cleared = usecase
        .put_model_assignments(admin.clone(), haiku.clone(), &FakeCatalog)
        .await
        .unwrap();

    assert!(matches!(on_anthropic, Err(CoreError::Invalid(_))));
    assert!(matches!(not_a_transcriber, Err(CoreError::Invalid(_))));
    assert_eq!(
        stored.transcriber,
        Some(model_ref(
            ProviderKind::OpenAiCompatible,
            "whisper-large-v3"
        ))
    );
    assert_eq!(cleared.transcriber, None);
    assert_eq!(
        usecase
            .model_assignments_for(organization_id)
            .await
            .unwrap()
            .and_then(|stored| stored.transcriber),
        None
    );
}

#[tokio::test]
async fn a_reader_outside_mistral_is_refused_and_the_stored_reader_is_optional() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);
    usecase
        .put_provider(anthropic(admin.clone()))
        .await
        .unwrap();
    configure_local_endpoint(&usecase, organization_id).await;
    let haiku = assignments(model_ref(ProviderKind::Anthropic, "claude-haiku-5-5"));

    for reader in [
        model_ref(ProviderKind::Anthropic, "claude-haiku-5-5"),
        model_ref(ProviderKind::OpenAiCompatible, "qwen2.5:7b-instruct"),
    ] {
        let refused = usecase
            .put_model_assignments(
                admin.clone(),
                ModelAssignments {
                    reader: Some(reader),
                    ..haiku.clone()
                },
                &FakeCatalog,
            )
            .await;
        assert!(
            matches!(refused, Err(CoreError::Invalid(ref message)) if message.contains("only mistral")),
            "{refused:?}"
        );
    }
    let stored = usecase
        .put_model_assignments(admin, haiku, &FakeCatalog)
        .await
        .unwrap();
    assert_eq!(stored.reader, None);
}

#[tokio::test]
async fn assignments_stored_before_the_transcriber_existed_still_load() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let haiku = assignments(model_ref(ProviderKind::Anthropic, "claude-haiku-5-5"));
    let mut old = serde_json::to_value(&haiku).unwrap();
    old.as_object_mut().unwrap().remove("transcriber");
    sqlx::query(
        "INSERT INTO model_assignments (organization_id, assignments, updated_by) VALUES ($1, $2, 'old')",
    )
    .bind(organization_id.0)
    .bind(old)
    .execute(&pool)
    .await
    .unwrap();

    let loaded = usecase
        .model_assignments_for(organization_id)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(loaded, haiku);
}

#[tokio::test]
async fn a_submitted_run_freezes_the_models_in_force() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);
    let submit = |title: &str| SubmitTranscript {
        subject: subject(organization_id, false),
        title: title.into(),
        body: "Alice : je relance le fournisseur.".into(),
        metadata: Default::default(),
        choice: Default::default(),
    };
    let models_of = |run_id: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Option<serde_json::Value>>(
                "SELECT models FROM runs WHERE id = $1",
            )
            .bind(run_id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };

    let before = usecase.submit_transcript(submit("avant")).await.unwrap();
    usecase
        .put_provider(anthropic(admin.clone()))
        .await
        .unwrap();
    configure_local_endpoint(&usecase, organization_id).await;
    let haiku = assignments(model_ref(ProviderKind::Anthropic, "claude-haiku-5-5"));
    usecase
        .put_model_assignments(admin.clone(), haiku.clone(), &FakeCatalog)
        .await
        .unwrap();
    let during = usecase.submit_transcript(submit("pendant")).await.unwrap();
    let local = assignments(model_ref(
        ProviderKind::OpenAiCompatible,
        "qwen2.5:7b-instruct",
    ));
    usecase
        .put_model_assignments(admin, local.clone(), &FakeCatalog)
        .await
        .unwrap();

    assert_eq!(models_of(before.run_id.0).await, None);
    assert_eq!(
        models_of(during.run_id.0).await,
        Some(serde_json::to_value(&haiku).unwrap())
    );
    let after = usecase.submit_transcript(submit("après")).await.unwrap();
    assert_eq!(
        models_of(after.run_id.0).await,
        Some(serde_json::to_value(&local).unwrap())
    );
}

fn add(subject: &Subject, kind: ProviderKind, label: &str, priority: i64, secret: &str) -> AddKey {
    AddKey {
        subject: subject.clone(),
        owner: KeyOwner::Organization,
        kind,
        label: label.into(),
        secret: SecretToken::new(secret),
        base_url: None,
        priority: KeyPriority::try_from(priority).unwrap(),
    }
}

fn claude() -> ModelRef {
    model_ref(ProviderKind::Anthropic, "claude-haiku-5-5")
}

#[tokio::test]
async fn two_keys_of_a_provider_are_listed_sealed_and_each_decrypts_to_its_own_secret() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);

    let first = usecase
        .add_provider_key(add(
            &admin,
            ProviderKind::Anthropic,
            "main",
            0,
            "sk-ant-first-aaaa",
        ))
        .await
        .unwrap();
    let second = usecase
        .add_provider_key(add(
            &admin,
            ProviderKind::Anthropic,
            "spare",
            10,
            "sk-ant-second-bbbb",
        ))
        .await
        .unwrap();
    let listed = usecase.list_providers(admin.clone()).await.unwrap();

    assert_eq!(listed.len(), 1);
    assert_eq!(
        listed[0].keys.iter().map(|key| key.id).collect::<Vec<_>>(),
        vec![first.id, second.id]
    );
    assert_eq!(listed[0].keys[1].preview, "…bbbb");
    assert_eq!(listed[0].strategy, RoutingStrategy::Priority);
    assert!(!format!("{listed:?}").contains("sk-ant-first"));
    let target = usecase
        .model_target(organization_id, None, claude())
        .await
        .unwrap();
    let access = target.access.unwrap();
    assert_eq!(access.key, Some(first.id));
    assert_eq!(access.secret.expose(), "sk-ant-first-aaaa");
    assert_eq!(target.fallbacks.len(), 1);
    assert_eq!(target.fallbacks[0].key, Some(second.id));
    assert_eq!(target.fallbacks[0].secret.expose(), "sk-ant-second-bbbb");
}

#[tokio::test]
async fn a_member_key_comes_before_the_organizations_and_nobody_else_sees_it() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);
    let alice = Subject {
        id: "alice".into(),
        ..subject(organization_id, false)
    };
    let org_key = usecase
        .add_provider_key(add(
            &admin,
            ProviderKind::Anthropic,
            "org",
            0,
            "sk-ant-org-0000",
        ))
        .await
        .unwrap();
    let mine = usecase
        .add_provider_key(AddKey {
            owner: KeyOwner::Member,
            ..add(
                &alice,
                ProviderKind::Anthropic,
                "mine",
                50,
                "sk-ant-mine-1111",
            )
        })
        .await
        .unwrap();

    let for_alice = usecase
        .executor_keys(organization_id, Some("alice"), &[], ProviderKind::Anthropic)
        .await
        .unwrap();
    let for_bob = usecase
        .executor_keys(organization_id, Some("bob"), &[], ProviderKind::Anthropic)
        .await
        .unwrap();
    let none = usecase
        .executor_keys(organization_id, None, &[], ProviderKind::Anthropic)
        .await
        .unwrap();

    assert_eq!(
        for_alice
            .iter()
            .map(|access| access.key)
            .collect::<Vec<_>>(),
        vec![Some(mine.id), Some(org_key.id)]
    );
    assert_eq!(for_bob.len(), 1);
    assert_eq!(none.len(), 1);
    assert_eq!(
        usecase
            .user_credentials_of(organization_id, "alice")
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(
        usecase
            .user_credentials_of(organization_id, "bob")
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn chosen_keys_are_the_only_ones_and_a_personal_one_stays_with_its_owner() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);
    let alice = Subject {
        id: "alice".into(),
        ..subject(organization_id, false)
    };
    let anthropic = ProviderKind::Anthropic;
    usecase
        .add_provider_key(add(&admin, anthropic, "main", 0, "sk-ant-main-0000"))
        .await
        .unwrap();
    let spare = usecase
        .add_provider_key(add(&admin, anthropic, "spare", 10, "sk-ant-spare-1111"))
        .await
        .unwrap();
    let mine = usecase
        .add_provider_key(AddKey {
            owner: KeyOwner::Member,
            ..add(&alice, anthropic, "mine", 0, "sk-ant-oat01-mine-2222")
        })
        .await
        .unwrap();
    let keys = async |initiator: &str, chosen: &[ProviderKeyId], kind: ProviderKind| {
        usecase
            .executor_keys(organization_id, Some(initiator), chosen, kind)
            .await
            .unwrap()
            .into_iter()
            .filter_map(|access| access.key)
            .collect::<Vec<_>>()
    };

    assert_eq!(mine.auth, KeyAuth::Subscription);
    assert_eq!(keys("alice", &[mine.id], anthropic).await, [mine.id]);
    assert_eq!(
        keys("alice", &[mine.id, spare.id], anthropic).await,
        [mine.id, spare.id]
    );
    assert_eq!(keys("bob", &[mine.id], anthropic).await, []);
    assert_eq!(keys("bob", &[spare.id], ProviderKind::Mistral).await, []);

    usecase
        .cool_down_key(organization_id, mine.id, Utc::now() + Duration::minutes(5))
        .await
        .unwrap();
    assert_eq!(
        keys("alice", &[mine.id, spare.id], anthropic).await,
        [spare.id, mine.id]
    );
}

#[tokio::test]
async fn a_paused_or_disabled_key_is_skipped_unless_every_key_is_paused() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);
    let a = usecase
        .add_provider_key(add(
            &admin,
            ProviderKind::Anthropic,
            "a",
            0,
            "sk-ant-a-aaaa",
        ))
        .await
        .unwrap();
    let b = usecase
        .add_provider_key(add(
            &admin,
            ProviderKind::Anthropic,
            "b",
            1,
            "sk-ant-b-bbbb",
        ))
        .await
        .unwrap();
    let c = usecase
        .add_provider_key(add(
            &admin,
            ProviderKind::Anthropic,
            "c",
            2,
            "sk-ant-c-cccc",
        ))
        .await
        .unwrap();
    let now = Utc::now();
    let keys_of = |usecase: &MatosUseCase| {
        let usecase = usecase.clone();
        async move {
            usecase
                .executor_keys(organization_id, None, &[], ProviderKind::Anthropic)
                .await
                .unwrap()
                .into_iter()
                .filter_map(|access| access.key)
                .collect::<Vec<_>>()
        }
    };

    usecase
        .cool_down_key(organization_id, a.id, now + Duration::seconds(300))
        .await
        .unwrap();
    assert_eq!(keys_of(&usecase).await, vec![b.id, c.id]);

    usecase
        .update_provider_key(ChangeKey {
            subject: admin.clone(),
            owner: KeyOwner::Organization,
            id: b.id,
            label: None,
            priority: None,
            enabled: Some(false),
        })
        .await
        .unwrap();
    assert_eq!(keys_of(&usecase).await, vec![c.id]);

    usecase
        .cool_down_key(organization_id, c.id, now + Duration::seconds(900))
        .await
        .unwrap();
    assert_eq!(keys_of(&usecase).await, vec![a.id]);
    let listed = usecase.list_providers(admin).await.unwrap();
    assert!(listed[0].keys[0].cooldown_until.is_some());
}

#[tokio::test]
async fn round_robin_rotates_with_the_last_use() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);
    let a = usecase
        .add_provider_key(add(
            &admin,
            ProviderKind::Anthropic,
            "a",
            0,
            "sk-ant-a-aaaa",
        ))
        .await
        .unwrap();
    let b = usecase
        .add_provider_key(add(
            &admin,
            ProviderKind::Anthropic,
            "b",
            0,
            "sk-ant-b-bbbb",
        ))
        .await
        .unwrap();
    usecase
        .set_provider_routing(
            admin.clone(),
            KeyOwner::Organization,
            ProviderKind::Anthropic,
            RoutingStrategy::RoundRobin,
        )
        .await
        .unwrap();
    let first = |usecase: &MatosUseCase| {
        let usecase = usecase.clone();
        async move {
            usecase
                .model_target(organization_id, None, claude())
                .await
                .unwrap()
                .access
                .and_then(|access| access.key)
        }
    };

    assert_eq!(first(&usecase).await, Some(a.id));
    usecase
        .mark_key_used(organization_id, a.id, Utc::now())
        .await
        .unwrap();
    assert_eq!(first(&usecase).await, Some(b.id));
    usecase
        .mark_key_used(organization_id, b.id, Utc::now() + Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(first(&usecase).await, Some(a.id));
    let listed = usecase.list_providers(admin).await.unwrap();
    assert_eq!(listed[0].strategy, RoutingStrategy::RoundRobin);
}

#[tokio::test]
async fn sticky_keeps_the_last_used_key_and_most_remaining_spreads_the_use() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);
    let mut ids = Vec::new();
    for (label, secret) in [("a", "sk-ant-a-aaaa"), ("b", "sk-ant-b-bbbb")] {
        let key = usecase
            .add_provider_key(add(&admin, ProviderKind::Anthropic, label, 0, secret))
            .await
            .unwrap();
        ids.push(key.id);
    }
    let first = |usecase: &MatosUseCase| {
        let usecase = usecase.clone();
        async move {
            usecase
                .model_target(organization_id, None, claude())
                .await
                .unwrap()
                .access
                .and_then(|access| access.key)
        }
    };
    let (a, b) = (ids[0], ids[1]);
    usecase
        .mark_key_used(organization_id, b, Utc::now())
        .await
        .unwrap();
    usecase
        .mark_key_used(organization_id, a, Utc::now() - Duration::seconds(60))
        .await
        .unwrap();

    for (strategy, expected) in [
        (RoutingStrategy::Sticky, b),
        (RoutingStrategy::MostRemaining, a),
    ] {
        usecase
            .set_provider_routing(
                admin.clone(),
                KeyOwner::Organization,
                ProviderKind::Anthropic,
                strategy,
            )
            .await
            .unwrap();
        assert_eq!(first(&usecase).await, Some(expected), "{strategy:?}");
        let listed = usecase.list_providers(admin.clone()).await.unwrap();
        assert_eq!(listed[0].strategy, strategy);
    }
    usecase
        .cool_down_key(organization_id, b, Utc::now() + Duration::minutes(5))
        .await
        .unwrap();
    usecase
        .set_provider_routing(
            admin,
            KeyOwner::Organization,
            ProviderKind::Anthropic,
            RoutingStrategy::Sticky,
        )
        .await
        .unwrap();
    assert_eq!(first(&usecase).await, Some(a));
}

#[tokio::test]
async fn a_key_id_of_another_organization_is_not_found() {
    let Some(pool) = pool().await else { return };
    let acme = organization(&pool).await;
    let other = organization(&pool).await;
    let usecase = usecase(&pool);
    let key = usecase
        .add_provider_key(add(
            &subject(acme, true),
            ProviderKind::Anthropic,
            "a",
            0,
            "sk-ant-a-aaaa",
        ))
        .await
        .unwrap();

    let deleted = usecase
        .delete_provider_key(subject(other, true), KeyOwner::Organization, key.id)
        .await;
    let cooled = usecase.cool_down_key(other, key.id, Utc::now()).await;

    assert!(matches!(deleted, Err(CoreError::NotFound)));
    assert!(matches!(cooled, Err(CoreError::NotFound)));
}

#[tokio::test]
async fn the_secret_is_sealed_with_the_scope_and_kind_only_so_a_key_id_never_changes_it() {
    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let admin = subject(organization_id, true);
    let key = usecase
        .add_provider_key(add(
            &admin,
            ProviderKind::Anthropic,
            "a",
            0,
            "sk-ant-a-aaaa",
        ))
        .await
        .unwrap();
    let (nonce, ciphertext): (Vec<u8>, Vec<u8>) =
        sqlx::query_as("SELECT nonce, ciphertext FROM provider_credentials WHERE id = $1")
            .bind(key.id.0)
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::query("UPDATE provider_credentials SET id = $2 WHERE id = $1")
        .bind(key.id.0)
        .bind(Uuid::now_v7())
        .execute(&pool)
        .await
        .unwrap();

    let access = usecase
        .provider_access(organization_id, ProviderKind::Anthropic)
        .await
        .unwrap()
        .unwrap();
    let cipher = SecretCipher::new(&[7u8; 32]).unwrap();
    let plain = cipher
        .open(
            &matos_core::infrastructure::crypto::Sealed { nonce, ciphertext },
            format!("{organization_id}/anthropic").as_bytes(),
        )
        .unwrap();

    assert_eq!(access.secret.expose(), "sk-ant-a-aaaa");
    assert_eq!(plain, b"sk-ant-a-aaaa");
}

#[tokio::test]
async fn spec_117_a_stored_price_replaces_the_built_in_one_in_the_next_estimate() {
    use matos_core::domain::budget::{estimate, prices::PriceBook};

    let Some(pool) = pool().await else { return };
    let organization_id = organization(&pool).await;
    let usecase = usecase(&pool);
    let built_in = matos_core::domain::run::step::Pricing {
        input_per_million_micros: 1_000_000,
        output_per_million_micros: 5_000_000,
    };
    let book = PriceBook::new(vec![(
        ProviderKind::Anthropic,
        "claude-haiku-5-5".into(),
        built_in,
    )]);
    let before = estimate(
        &book
            .price_of(ProviderKind::Anthropic, "claude-haiku-5-5")
            .pricing,
        4_000,
        1_000,
    );

    let refused = usecase
        .set_model_price(
            subject(organization_id, false),
            ProviderKind::Anthropic,
            "claude-haiku-5-5".into(),
            3_000_000,
            9_000_000,
        )
        .await;
    assert!(matches!(refused, Err(CoreError::Forbidden { .. })));
    assert!(
        usecase
            .stored_model_prices(organization_id)
            .await
            .unwrap()
            .is_empty()
    );
    usecase
        .set_model_price(
            subject(organization_id, true),
            ProviderKind::Anthropic,
            "claude-haiku-5-5".into(),
            3_000_000,
            9_000_000,
        )
        .await
        .unwrap();
    usecase
        .set_model_price(
            subject(organization_id, true),
            ProviderKind::Anthropic,
            "claude-haiku-5-5".into(),
            2_000_000,
            8_000_000,
        )
        .await
        .unwrap();
    let stored = usecase.stored_model_prices(organization_id).await.unwrap();
    let book = book.with_overrides(stored);
    let after = estimate(
        &book
            .price_of(ProviderKind::Anthropic, "claude-haiku-5-5")
            .pricing,
        4_000,
        1_000,
    );

    assert_eq!(before, 1_000 + 5_000);
    assert_eq!(after, 2_000 + 8_000);
    let listed = usecase
        .model_prices(subject(organization_id, false))
        .await
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].output_per_mtok_micros, 8_000_000);
    let elsewhere = organization(&pool).await;
    assert!(
        usecase
            .stored_model_prices(elsewhere)
            .await
            .unwrap()
            .is_empty()
    );
}
