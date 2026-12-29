#![allow(clippy::unwrap_used)]

use axum::{Extension, Router};
use matos_auth::{Actor, Identity};
use matos_common::{CoreError, OrganizationId};
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug,
    domain::{
        agent::SecretToken,
        provider::{
            ProviderAccess, ProviderKind,
            ports::{CatalogModel, ModelCatalog},
        },
    },
    infrastructure::{crypto::SecretCipher, postgres},
};
use matos_handlers::Caller;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

const SECRET: &str = "sk-ant-api03-topsecretvalue-wxyz";
const GEMINI: &str = "https://generativelanguage.googleapis.com/v1beta/openai";

struct FakeCatalog;

impl ModelCatalog for FakeCatalog {
    async fn list_models(&self, access: &ProviderAccess) -> Result<Vec<CatalogModel>, CoreError> {
        match access.kind {
            ProviderKind::Anthropic => Ok(Vec::new()),
            ProviderKind::Mistral => Err(CoreError::Internal(format!(
                "401 unauthorized for key {}",
                access.secret.expose()
            ))),
            ProviderKind::OpenAi => Ok(vec![CatalogModel {
                provider: ProviderKind::OpenAi,
                id: "gpt-6-sol".into(),
                display_name: "GPT-6 Sol".into(),
                chat: true,
                embeddings: false,
                transcription: false,
                ocr: false,
                image_input: false,
                pdf_input: false,
                context_window: None,
                input_price_per_mtok_micros: None,
                output_price_per_mtok_micros: None,
            }]),
            ProviderKind::Google | ProviderKind::OpenAiCompatible => Ok(Vec::new()),
        }
    }
}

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

async fn organization(pool: &PgPool) -> Organization {
    let id = Uuid::now_v7();
    let slug = format!("test-{}", id.simple());
    let issuer_url = format!("http://idp.test/realms/{id}");
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(id)
    .bind(&slug)
    .bind(&issuer_url)
    .execute(pool)
    .await
    .unwrap();
    Organization {
        id: OrganizationId(id),
        slug: OrganizationSlug::try_from(slug).unwrap(),
        name: "Test".into(),
        issuer_url,
        created_at: chrono::Utc::now(),
    }
}

fn caller(organization: &Organization, subject: &str, actor: Option<&str>) -> Caller {
    Caller {
        identity: Identity {
            subject: subject.into(),
            issuer: organization.issuer_url.clone(),
            client_id: "matos-console".into(),
            username: None,
            email: None,
            display_name: None,
            actor: actor.map(|client_id| Actor {
                sub: "agent-sub".into(),
                client_id: Some(client_id.to_owned()),
                act: None,
            }),
            roles: Vec::new(),
            scopes: vec![],
            expires_at: None,
        },
        organization: organization.clone(),
        token: SecretToken::new("token"),
    }
}

async fn serve(pool: &PgPool, caller: Caller) -> String {
    let usecase = MatosUseCase::with_test_policies(pool.clone())
        .with_secrets_cipher(SecretCipher::new(&[9u8; 32]).unwrap());
    let app: Router =
        matos_handlers_providers::router::<(), _>(usecase, FakeCatalog).layer(Extension(caller));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
}

async fn add_key(base: &str, kind: &str, body: Value) -> (u16, Value) {
    let response = reqwest::Client::new()
        .post(format!("{base}/api/v1/me/providers/{kind}/keys"))
        .json(&body)
        .send()
        .await
        .unwrap();
    (
        response.status().as_u16(),
        response.json().await.unwrap_or(Value::Null),
    )
}

async fn preferences(base: &str, kind: &str, body: Value) -> (u16, Value) {
    let response = reqwest::Client::new()
        .put(format!("{base}/api/v1/me/providers/{kind}/preferences"))
        .json(&body)
        .send()
        .await
        .unwrap();
    (
        response.status().as_u16(),
        response.json().await.unwrap_or(Value::Null),
    )
}

async fn list(base: &str) -> Value {
    reqwest::Client::new()
        .get(format!("{base}/api/v1/me/providers"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

fn providers(listed: &Value) -> &Vec<Value> {
    listed["providers"].as_array().unwrap()
}

fn id_of(key: &Value) -> String {
    key["id"].as_str().unwrap().to_owned()
}

fn defaults(listed: &Value) -> Vec<Value> {
    providers(listed)
        .iter()
        .filter(|entry| entry["is_default"] == true)
        .map(|entry| entry["kind"].clone())
        .collect()
}

#[tokio::test]
async fn a_member_adds_two_keys_and_no_response_shows_a_secret() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let base = serve(&pool, caller(&organization, "user-1", None)).await;

    let (status, first) = add_key(
        &base,
        "anthropic",
        json!({"label": "perso", "api_key": SECRET}),
    )
    .await;
    let (_, second) = add_key(
        &base,
        "anthropic",
        json!({"label": "pro", "api_key": "sk-ant-api03-other-secret-4321", "priority": 3}),
    )
    .await;
    let listed = list(&base).await;

    assert_eq!(status, 201);
    assert!(!first.to_string().contains("topsecret"), "{first}");
    assert_eq!(first["preview"], "…wxyz");
    assert_eq!(first["label"], "perso");
    assert_eq!(first["priority"], 0);
    assert_eq!(first["enabled"], true);
    assert_eq!(first["base_url"], Value::Null);
    assert_eq!(second["preview"], "…4321");
    assert!(!listed.to_string().contains("topsecret"), "{listed}");
    assert!(!listed.to_string().contains("other-secret"), "{listed}");
    assert_eq!(providers(&listed).len(), 1);
    assert_eq!(listed["providers"][0]["kind"], "anthropic");
    assert_eq!(listed["providers"][0]["strategy"], "priority");
    assert_eq!(listed["providers"][0]["default_model"], Value::Null);
    let keys = listed["providers"][0]["keys"].as_array().unwrap();
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0]["id"], first["id"]);
    assert_eq!(keys[1]["id"], second["id"]);
}

#[tokio::test]
async fn the_preferences_and_the_default_follow_the_keys() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let base = serve(&pool, caller(&organization, "user-1", None)).await;
    add_key(&base, "anthropic", json!({"api_key": SECRET})).await;
    let (status, first) = preferences(
        &base,
        "anthropic",
        json!({"default_model": "claude-sonnet-5-5"}),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(first["is_default"], true);
    let (_, local) = add_key(&base, "openai_compatible", json!({"base_url": GEMINI})).await;
    assert_eq!(local["preview"], "");
    assert_eq!(local["base_url"], GEMINI);
    let (_, second) = preferences(
        &base,
        "openai_compatible",
        json!({"default_model": "gemini-3-flash", "is_default": true}),
    )
    .await;
    assert_eq!(second["is_default"], true);

    let listed = list(&base).await;
    assert_eq!(defaults(&listed), [json!("openai_compatible")]);
    assert_eq!(listed["providers"][1]["default_model"], "gemini-3-flash");

    let deleted = reqwest::Client::new()
        .delete(format!("{base}/api/v1/me/providers/keys/{}", id_of(&local)))
        .send()
        .await
        .unwrap();
    assert_eq!(deleted.status(), 204);
    let listed = list(&base).await;
    assert_eq!(providers(&listed).len(), 1);
    assert_eq!(listed["providers"][0]["kind"], "anthropic");
    assert_eq!(listed["providers"][0]["is_default"], true);

    let again = reqwest::Client::new()
        .delete(format!("{base}/api/v1/me/providers/keys/{}", id_of(&local)))
        .send()
        .await
        .unwrap();
    assert_eq!(again.status(), 404);
}

#[tokio::test]
async fn a_key_is_patched_disabled_and_routed_by_its_owner() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let base = serve(&pool, caller(&organization, "user-1", None)).await;
    let (_, key) = add_key(
        &base,
        "mistral",
        json!({"api_key": "sk-mistral-secret-9999"}),
    )
    .await;
    let client = reqwest::Client::new();

    let patched: Value = client
        .patch(format!("{base}/api/v1/me/providers/keys/{}", id_of(&key)))
        .json(&json!({"label": "work", "priority": 12, "enabled": false}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let too_high = client
        .patch(format!("{base}/api/v1/me/providers/keys/{}", id_of(&key)))
        .json(&json!({"priority": 101}))
        .send()
        .await
        .unwrap();
    let routed = client
        .put(format!("{base}/api/v1/me/providers/mistral/routing"))
        .json(&json!({"strategy": "round_robin"}))
        .send()
        .await
        .unwrap();
    let listed = list(&base).await;

    assert_eq!(patched["label"], "work");
    assert_eq!(patched["priority"], 12);
    assert_eq!(patched["enabled"], false);
    assert_eq!(patched["preview"], "…9999");
    assert_eq!(too_high.status(), 422);
    assert_eq!(routed.status(), 204);
    assert_eq!(listed["providers"][0]["strategy"], "round_robin");
    assert_eq!(listed["providers"][0]["keys"][0]["enabled"], false);
}

#[tokio::test]
async fn preferences_need_a_key_of_that_provider_and_a_model_id() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let base = serve(&pool, caller(&organization, "user-1", None)).await;

    let (missing, _) = preferences(
        &base,
        "anthropic",
        json!({"default_model": "claude-haiku-5-5"}),
    )
    .await;
    add_key(&base, "anthropic", json!({"api_key": SECRET})).await;
    let (invalid, _) = preferences(
        &base,
        "anthropic",
        json!({"default_model": "Claude Sonnet"}),
    )
    .await;
    let (empty, _) = preferences(&base, "anthropic", json!({"default_model": ""})).await;

    assert_eq!(missing, 404);
    assert_eq!(invalid, 422);
    assert_eq!(empty, 422);
}

#[tokio::test]
async fn invalid_input_is_a_422() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let base = serve(&pool, caller(&organization, "user-1", None)).await;
    for (kind, body) in [
        ("anthropic", json!({})),
        ("anthropic", json!({"api_key": ""})),
        ("mistral", json!({"api_key": "  "})),
        ("anthropic", json!({"api_key": SECRET, "priority": 101})),
        ("anthropic", json!({"api_key": SECRET, "priority": -1})),
        (
            "anthropic",
            json!({"api_key": SECRET, "label": "x".repeat(101)}),
        ),
        ("openai_compatible", json!({})),
        (
            "openai_compatible",
            json!({"base_url": "http://localhost:11434/v1"}),
        ),
        (
            "openai_compatible",
            json!({"base_url": "https://169.254.169.254/v1"}),
        ),
    ] {
        let (status, _) = add_key(&base, kind, body.clone()).await;
        assert_eq!(status, 422, "{kind} {body}");
    }
    assert_eq!(list(&base).await, json!({"providers": []}));
}

#[tokio::test]
async fn users_and_organizations_never_see_each_others_keys() {
    let Some(pool) = pool().await else { return };
    let acme = organization(&pool).await;
    let other = organization(&pool).await;
    let alice = serve(&pool, caller(&acme, "alice", None)).await;
    let bob = serve(&pool, caller(&acme, "bob", None)).await;
    let outsider = serve(&pool, caller(&other, "alice", None)).await;
    let (_, key) = add_key(&alice, "anthropic", json!({"api_key": SECRET})).await;
    add_key(
        &alice,
        "anthropic",
        json!({"api_key": "sk-ant-api03-second-0000"}),
    )
    .await;

    assert_eq!(list(&bob).await, json!({"providers": []}));
    assert_eq!(list(&outsider).await, json!({"providers": []}));
    let client = reqwest::Client::new();
    for base in [&bob, &outsider] {
        let tested = client
            .post(format!(
                "{base}/api/v1/me/providers/keys/{}/test",
                id_of(&key)
            ))
            .send()
            .await
            .unwrap();
        assert_eq!(tested.status(), 404);
        let patched = client
            .patch(format!("{base}/api/v1/me/providers/keys/{}", id_of(&key)))
            .json(&json!({"enabled": false}))
            .send()
            .await
            .unwrap();
        assert_eq!(patched.status(), 404);
        let deleted = client
            .delete(format!("{base}/api/v1/me/providers/keys/{}", id_of(&key)))
            .send()
            .await
            .unwrap();
        assert_eq!(deleted.status(), 404);
    }
    let listed = list(&alice).await;
    assert_eq!(listed["providers"][0]["keys"].as_array().unwrap().len(), 2);
    assert_eq!(listed["providers"][0]["keys"][0]["enabled"], true);
}

async fn model_ids(base: &str) -> Vec<Value> {
    let listed: Value = reqwest::get(format!("{base}/api/v1/models"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    listed["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|model| model["id"].clone())
        .collect()
}

#[tokio::test]
async fn the_models_of_a_personal_provider_are_listed_for_its_owner_only() {
    let Some(pool) = pool().await else { return };
    let acme = organization(&pool).await;
    let alice = serve(&pool, caller(&acme, "alice", None)).await;
    let bob = serve(&pool, caller(&acme, "bob", None)).await;
    assert_eq!(model_ids(&alice).await, Vec::<Value>::new());

    let (_, key) = add_key(&alice, "openai", json!({"api_key": "sk-openai-0000"})).await;
    assert_eq!(model_ids(&alice).await, ["gpt-6-sol"]);
    assert_eq!(model_ids(&bob).await, Vec::<Value>::new());

    reqwest::Client::new()
        .delete(format!("{alice}/api/v1/me/providers/keys/{}", id_of(&key)))
        .send()
        .await
        .unwrap();
    assert_eq!(model_ids(&alice).await, Vec::<Value>::new());
}

#[tokio::test]
async fn the_organization_routes_never_reach_a_members_key() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let alice = serve(&pool, caller(&organization, "alice", None)).await;
    let (_, key) = add_key(&alice, "anthropic", json!({"api_key": SECRET})).await;
    let mut admin_caller = caller(&organization, "root", None);
    admin_caller.identity.roles = vec!["matos-admin".into()];
    let admin = serve(&pool, admin_caller).await;
    let client = reqwest::Client::new();

    let patched = client
        .patch(format!("{admin}/api/v1/providers/keys/{}", id_of(&key)))
        .json(&json!({"enabled": false}))
        .send()
        .await
        .unwrap();
    let listed: Value = client
        .get(format!("{admin}/api/v1/providers"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    assert_eq!(patched.status(), 404);
    assert_eq!(listed, json!({"providers": []}));
}

#[tokio::test]
async fn an_agent_is_refused_on_every_route_and_the_denial_is_audited() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let agent = serve(
        &pool,
        caller(&organization, "user-1", Some("agent:darnold")),
    )
    .await;
    let client = reqwest::Client::new();
    let id = Uuid::now_v7();

    let (add_status, _) = add_key(&agent, "anthropic", json!({"api_key": SECRET})).await;
    let (prefs_status, _) = preferences(
        &agent,
        "anthropic",
        json!({"default_model": "claude-haiku-5-5"}),
    )
    .await;
    let listed = client
        .get(format!("{agent}/api/v1/me/providers"))
        .send()
        .await
        .unwrap();
    let patched = client
        .patch(format!("{agent}/api/v1/me/providers/keys/{id}"))
        .json(&json!({"enabled": false}))
        .send()
        .await
        .unwrap();
    let deleted = client
        .delete(format!("{agent}/api/v1/me/providers/keys/{id}"))
        .send()
        .await
        .unwrap();
    let tested = client
        .post(format!("{agent}/api/v1/me/providers/keys/{id}/test"))
        .send()
        .await
        .unwrap();
    let routed = client
        .put(format!("{agent}/api/v1/me/providers/anthropic/routing"))
        .json(&json!({"strategy": "priority"}))
        .send()
        .await
        .unwrap();

    assert_eq!(add_status, 403);
    assert_eq!(prefs_status, 403);
    for response in [listed, patched, deleted, tested, routed] {
        assert_eq!(response.status(), 403);
    }
    let denied: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM authorization_decisions WHERE organization_id = $1 AND action = 'user_provider.manage' AND NOT allowed",
    )
    .bind(organization.id.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(denied, 7);
    let stored: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_provider_credentials WHERE organization_id = $1",
    )
    .bind(organization.id.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored, 0);
}

#[tokio::test]
async fn the_test_reports_ok_or_an_error_without_the_key() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let base = serve(&pool, caller(&organization, "user-1", None)).await;
    let (_, anthropic) = add_key(&base, "anthropic", json!({"api_key": SECRET})).await;
    let (_, mistral) = add_key(
        &base,
        "mistral",
        json!({"api_key": "sk-mistral-secret-9999"}),
    )
    .await;
    let client = reqwest::Client::new();

    let ok: Value = client
        .post(format!(
            "{base}/api/v1/me/providers/keys/{}/test",
            id_of(&anthropic)
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let failed = client
        .post(format!(
            "{base}/api/v1/me/providers/keys/{}/test",
            id_of(&mistral)
        ))
        .send()
        .await
        .unwrap();
    let failed_status = failed.status();
    let failed_text = failed.text().await.unwrap();
    let missing = client
        .post(format!(
            "{base}/api/v1/me/providers/keys/{}/test",
            Uuid::now_v7()
        ))
        .send()
        .await
        .unwrap();

    assert_eq!(ok, json!({"ok": true, "error": null, "models": []}));
    assert_eq!(failed_status, 200);
    assert!(
        !failed_text.contains("sk-mistral-secret-9999"),
        "{failed_text}"
    );
    let failed: Value = serde_json::from_str(&failed_text).unwrap();
    assert_eq!(failed["ok"], false);
    assert!(failed["error"].as_str().unwrap().contains("***"));
    assert_eq!(missing.status(), 404);
}
