#![allow(clippy::unwrap_used)]

use axum::{Extension, Router};
use matos_auth::Identity;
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

struct FakeCatalog;

impl ModelCatalog for FakeCatalog {
    async fn list_models(&self, access: &ProviderAccess) -> Result<Vec<CatalogModel>, CoreError> {
        match access.kind {
            ProviderKind::Anthropic => Ok(vec![CatalogModel {
                provider: ProviderKind::Anthropic,
                id: "claude-haiku-5-5".into(),
                display_name: "Claude Haiku 5.5".into(),
                chat: true,
                embeddings: false,
                transcription: false,
                ocr: false,
                image_input: false,
                pdf_input: false,
                context_window: Some(200_000),
                input_price_per_mtok_micros: Some(1_000_000),
                output_price_per_mtok_micros: Some(5_000_000),
            }]),
            ProviderKind::Mistral => Ok(vec![CatalogModel {
                provider: ProviderKind::Mistral,
                id: "mistral-embed".into(),
                display_name: "Mistral Embed".into(),
                chat: false,
                embeddings: true,
                transcription: false,
                ocr: false,
                image_input: false,
                pdf_input: false,
                context_window: None,
                input_price_per_mtok_micros: None,
                output_price_per_mtok_micros: None,
            }]),
            _ => Err(CoreError::Internal("unreachable".into())),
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

fn caller(organization: &Organization, roles: &[&str]) -> Caller {
    Caller {
        identity: Identity {
            subject: "user-1".into(),
            issuer: organization.issuer_url.clone(),
            client_id: "matos-console".into(),
            username: None,
            email: None,
            display_name: None,
            actor: None,
            roles: roles.iter().map(|role| (*role).to_owned()).collect(),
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

#[tokio::test]
async fn a_non_admin_cannot_put_a_provider_and_the_denial_is_audited() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let base = serve(&pool, caller(&organization, &[])).await;

    let response = reqwest::Client::new()
        .post(format!("{base}/api/v1/providers/anthropic/keys"))
        .json(&json!({ "api_key": SECRET }))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 403);
    let denied: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM authorization_decisions WHERE organization_id = $1 AND action = 'provider.manage' AND NOT allowed",
    )
    .bind(organization.id.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(denied, 1);
    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM provider_credentials WHERE organization_id = $1")
            .bind(organization.id.0)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, 0);
}

#[tokio::test]
async fn an_admin_stores_a_key_and_no_response_ever_shows_it() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let admin = serve(&pool, caller(&organization, &["matos-admin"])).await;
    let member = serve(&pool, caller(&organization, &[])).await;
    let client = reqwest::Client::new();

    let put = client
        .post(format!("{admin}/api/v1/providers/anthropic/keys"))
        .json(&json!({ "api_key": SECRET }))
        .send()
        .await
        .unwrap();
    let put_status = put.status();
    let put_body = put.text().await.unwrap();
    let listed = client
        .get(format!("{member}/api/v1/providers"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();

    assert_eq!(put_status, 201);
    for body in [&put_body, &listed] {
        assert!(!body.contains("topsecret"), "{body}");
        assert!(body.contains("…wxyz"), "{body}");
    }
    let listed: Value = serde_json::from_str(&listed).unwrap();
    assert_eq!(listed["providers"][0]["kind"], "anthropic");
    assert_eq!(listed["providers"][0]["strategy"], "priority");
    assert_eq!(listed["providers"][0]["keys"][0]["created_by"], "user-1");
    assert_eq!(listed["providers"][0]["keys"][0]["priority"], 0);
    assert_eq!(listed["providers"][0]["keys"][0]["enabled"], true);
}

#[tokio::test]
async fn models_assignments_and_test_follow_the_providers() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let admin = serve(&pool, caller(&organization, &["matos-admin"])).await;
    let member = serve(&pool, caller(&organization, &[])).await;
    let client = reqwest::Client::new();
    let anthropic_key: Value = client
        .post(format!("{admin}/api/v1/providers/anthropic/keys"))
        .json(&json!({ "api_key": SECRET }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let local_key: Value = client
        .post(format!("{admin}/api/v1/providers/openai_compatible/keys"))
        .json(&json!({ "base_url": "http://localhost:11434/v1" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let models: Value = client
        .get(format!("{member}/api/v1/models"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tested: Value = client
        .post(format!(
            "{admin}/api/v1/providers/keys/{}/test",
            anthropic_key["id"].as_str().unwrap()
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tested_down: Value = client
        .post(format!(
            "{admin}/api/v1/providers/keys/{}/test",
            local_key["id"].as_str().unwrap()
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let member_test = client
        .post(format!(
            "{member}/api/v1/providers/keys/{}/test",
            anthropic_key["id"].as_str().unwrap()
        ))
        .send()
        .await
        .unwrap();
    let before: Value = client
        .get(format!("{member}/api/v1/model-assignments"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let chat = json!({ "provider": "anthropic", "model": "claude-haiku-5-5" });
    let embeddings = json!({ "provider": "anthropic", "model": "claude-haiku-5-5" });
    let invalid = client
        .put(format!("{admin}/api/v1/model-assignments"))
        .json(
            &json!({ "extractor": chat, "judge": chat, "writer": chat, "embeddings": embeddings }),
        )
        .send()
        .await
        .unwrap();
    let foreign_executor = client
        .put(format!("{admin}/api/v1/model-assignments"))
        .json(&json!({
            "extractor": chat, "judge": chat, "writer": chat, "embeddings": embeddings,
            "executor": "gpt-4o",
        }))
        .send()
        .await
        .unwrap();
    let member_put = client
        .put(format!("{member}/api/v1/model-assignments"))
        .json(
            &json!({ "extractor": chat, "judge": chat, "writer": chat, "embeddings": embeddings }),
        )
        .send()
        .await
        .unwrap();

    assert_eq!(models["models"][0]["id"], "claude-haiku-5-5");
    assert_eq!(models["models"][0]["capabilities"]["chat"], true);
    assert_eq!(
        models["models"][0]["price"]["output_per_mtok_micros"],
        5_000_000
    );
    assert_eq!(models["models"][0]["key_ids"], json!([anthropic_key["id"]]));
    assert_eq!(models["errors"][0]["provider"], "openai_compatible");
    assert_eq!(models["errors"][0]["key_id"], local_key["id"]);
    assert_eq!(tested["ok"], true);
    assert_eq!(tested_down["ok"], false);
    assert_eq!(member_test.status(), 403);
    assert_eq!(before["assignments"], Value::Null);
    assert_eq!(invalid.status(), 422);
    assert_eq!(foreign_executor.status(), 422);
    assert_eq!(member_put.status(), 403);
}

#[tokio::test]
async fn an_anthropic_transcriber_is_a_422() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let admin = serve(&pool, caller(&organization, &["matos-admin"])).await;
    let client = reqwest::Client::new();
    client
        .post(format!("{admin}/api/v1/providers/anthropic/keys"))
        .json(&json!({ "api_key": SECRET }))
        .send()
        .await
        .unwrap();
    let chat = json!({ "provider": "anthropic", "model": "claude-haiku-5-5" });

    let response = client
        .put(format!("{admin}/api/v1/model-assignments"))
        .json(&json!({
            "extractor": chat, "judge": chat, "writer": chat,
            "embeddings": { "provider": "openai_compatible", "model": "bge-m3" },
            "transcriber": chat,
        }))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 422);
    let body: Value = response.json().await.unwrap();
    assert!(
        body["message"]
            .as_str()
            .unwrap()
            .contains("no transcription model")
    );
    let stored: Value = client
        .get(format!("{admin}/api/v1/model-assignments"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(stored["assignments"], Value::Null);
}

#[tokio::test]
async fn a_step_keeps_the_account_chosen_among_two_of_the_same_provider() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let admin = serve(&pool, caller(&organization, &["matos-admin"])).await;
    let client = reqwest::Client::new();
    let mut ids = Vec::new();
    for (kind, secret) in [
        ("anthropic", "sk-ant-api03-first-0001"),
        ("anthropic", "sk-ant-api03-second-0002"),
        ("mistral", "mistral-key-0003"),
    ] {
        let key: Value = client
            .post(format!("{admin}/api/v1/providers/{kind}/keys"))
            .json(&json!({ "api_key": secret }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        ids.push(key["id"].clone());
    }
    let chat = json!({ "provider": "anthropic", "model": "claude-haiku-5-5" });
    let put = |account: Value| {
        client
            .put(format!("{admin}/api/v1/model-assignments"))
            .json(&json!({
                "extractor": chat, "judge": chat, "writer": chat,
                "embeddings": { "provider": "mistral", "model": "mistral-embed" },
                "captain": {
                    "provider": "anthropic", "model": "claude-haiku-5-5", "key_id": account,
                },
            }))
            .send()
    };

    let models: Value = client
        .get(format!("{admin}/api/v1/models"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let saved = put(ids[1].clone()).await.unwrap();
    let unknown = put(json!(Uuid::now_v7())).await.unwrap();
    let foreign = put(ids[2].clone()).await.unwrap();
    let stored: Value = client
        .get(format!("{admin}/api/v1/model-assignments"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let served = models["models"][0]["key_ids"].as_array().unwrap();
    assert_eq!(models["models"].as_array().unwrap().len(), 2);
    assert_eq!(served.len(), 2);
    assert!(served.contains(&ids[0]) && served.contains(&ids[1]));
    assert!(saved.status().is_success(), "{}", saved.status());
    assert_eq!(unknown.status(), 422);
    assert_eq!(foreign.status(), 422);
    assert_eq!(stored["assignments"]["captain"]["key_id"], ids[1]);
    assert_eq!(stored["assignments"]["writer"].get("key_id"), None);
}

#[tokio::test]
async fn a_fallback_chain_on_an_unknown_or_non_chat_role_is_a_422() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let admin = serve(&pool, caller(&organization, &["matos-admin"])).await;
    let client = reqwest::Client::new();
    client
        .post(format!("{admin}/api/v1/providers/anthropic/keys"))
        .json(&json!({ "api_key": SECRET }))
        .send()
        .await
        .unwrap();
    let chat = json!({ "provider": "anthropic", "model": "claude-haiku-5-5" });
    let other = json!({ "provider": "mistral", "model": "mistral-small" });
    let embeddings = json!({ "provider": "openai_compatible", "model": "bge-m3" });

    let mut statuses = Vec::new();
    for role in ["pilot", "embeddings"] {
        let response = client
            .put(format!("{admin}/api/v1/model-assignments"))
            .json(&json!({
                "extractor": chat, "judge": chat, "writer": chat, "embeddings": embeddings,
                "fallbacks": { role: [other] },
            }))
            .send()
            .await
            .unwrap();
        statuses.push(response.status());
    }

    assert_eq!(statuses, [422, 422]);
}

#[tokio::test]
async fn a_reader_outside_mistral_is_a_422() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let admin = serve(&pool, caller(&organization, &["matos-admin"])).await;
    let client = reqwest::Client::new();
    client
        .post(format!("{admin}/api/v1/providers/anthropic/keys"))
        .json(&json!({ "api_key": SECRET }))
        .send()
        .await
        .unwrap();
    let chat = json!({ "provider": "anthropic", "model": "claude-haiku-5-5" });
    let put = |reader: Option<Value>| {
        let mut body = json!({
            "extractor": chat, "judge": chat, "writer": chat,
            "embeddings": { "provider": "openai_compatible", "model": "bge-m3" },
        });
        if let Some(reader) = reader {
            body["reader"] = reader;
        }
        client
            .put(format!("{admin}/api/v1/model-assignments"))
            .json(&body)
            .send()
    };

    let refused = put(Some(chat.clone())).await.unwrap();

    assert_eq!(refused.status(), 422);
    let body: Value = refused.json().await.unwrap();
    assert!(body["message"].as_str().unwrap().contains("only mistral"));
    let stored: Value = client
        .get(format!("{admin}/api/v1/model-assignments"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(stored["assignments"], Value::Null);
}

#[tokio::test]
async fn an_admin_adds_two_keys_and_the_list_shows_both_with_a_preview_and_never_the_secret() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let admin = serve(&pool, caller(&organization, &["matos-admin"])).await;
    let member = serve(&pool, caller(&organization, &[])).await;
    let client = reqwest::Client::new();
    let first = client
        .post(format!("{admin}/api/v1/providers/anthropic/keys"))
        .json(
            &json!({ "label": "main", "api_key": "sk-ant-api03-firstsecret-1111", "priority": 0 }),
        )
        .send()
        .await
        .unwrap();
    let second = client
        .post(format!("{admin}/api/v1/providers/anthropic/keys"))
        .json(&json!({ "label": "spare", "api_key": "sk-ant-api03-secondsecret-2222", "priority": 7 }))
        .send()
        .await
        .unwrap();
    let (first_status, first_body) = (first.status(), first.text().await.unwrap());
    let second: Value = second.json().await.unwrap();
    let listed = client
        .get(format!("{member}/api/v1/providers"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();

    assert_eq!(first_status, 201);
    for body in [&first_body, &listed] {
        assert!(!body.contains("firstsecret"), "{body}");
        assert!(!body.contains("secondsecret"), "{body}");
    }
    let listed: Value = serde_json::from_str(&listed).unwrap();
    let keys = listed["providers"][0]["keys"].as_array().unwrap();
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0]["label"], "main");
    assert_eq!(keys[0]["preview"], "…1111");
    assert_eq!(keys[1]["label"], "spare");
    assert_eq!(keys[1]["preview"], "…2222");
    assert_eq!(keys[1]["id"], second["id"]);
}

#[tokio::test]
async fn a_key_is_patched_routed_and_deleted_by_an_admin_only() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let admin = serve(&pool, caller(&organization, &["matos-admin"])).await;
    let member = serve(&pool, caller(&organization, &[])).await;
    let client = reqwest::Client::new();
    let key: Value = client
        .post(format!("{admin}/api/v1/providers/anthropic/keys"))
        .json(&json!({ "api_key": SECRET }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let url = format!("/api/v1/providers/keys/{}", key["id"].as_str().unwrap());

    let patched: Value = client
        .patch(format!("{admin}{url}"))
        .json(&json!({ "label": "backup", "priority": 40, "enabled": false }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let out_of_range = client
        .patch(format!("{admin}{url}"))
        .json(&json!({ "priority": 101 }))
        .send()
        .await
        .unwrap();
    let member_patch = client
        .patch(format!("{member}{url}"))
        .json(&json!({ "enabled": true }))
        .send()
        .await
        .unwrap();
    let first_routing = client
        .put(format!("{admin}/api/v1/providers/anthropic/routing"))
        .json(&json!({ "strategy": "round_robin" }))
        .send()
        .await
        .unwrap();
    let bad_routing = client
        .put(format!("{admin}/api/v1/providers/anthropic/routing"))
        .json(&json!({ "strategy": "random" }))
        .send()
        .await
        .unwrap();
    let mut accepted = Vec::new();
    for strategy in ["sticky", "most_remaining"] {
        accepted.push(
            client
                .put(format!("{admin}/api/v1/providers/anthropic/routing"))
                .json(&json!({ "strategy": strategy }))
                .send()
                .await
                .unwrap()
                .status(),
        );
    }
    let routing = client
        .put(format!("{admin}/api/v1/providers/anthropic/routing"))
        .json(&json!({ "strategy": "round_robin" }))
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
    let member_delete = client
        .delete(format!("{member}{url}"))
        .send()
        .await
        .unwrap();
    let deleted = client.delete(format!("{admin}{url}")).send().await.unwrap();
    let again = client.delete(format!("{admin}{url}")).send().await.unwrap();

    assert_eq!(patched["label"], "backup");
    assert_eq!(patched["priority"], 40);
    assert_eq!(patched["enabled"], false);
    assert_eq!(out_of_range.status(), 422);
    assert_eq!(member_patch.status(), 403);
    assert_eq!(first_routing.status(), 204);
    assert_eq!(routing.status(), 204);
    assert_eq!(accepted, [204, 204]);
    assert!(bad_routing.status().is_client_error());
    assert_eq!(listed["providers"][0]["strategy"], "round_robin");
    assert_eq!(listed["providers"][0]["keys"][0]["label"], "backup");
    assert_eq!(member_delete.status(), 403);
    assert_eq!(deleted.status(), 204);
    assert_eq!(again.status(), 404);
}

#[tokio::test]
async fn a_key_of_another_organization_is_a_404() {
    let Some(pool) = pool().await else { return };
    let acme = organization(&pool).await;
    let other = organization(&pool).await;
    let acme_admin = serve(&pool, caller(&acme, &["matos-admin"])).await;
    let other_admin = serve(&pool, caller(&other, &["matos-admin"])).await;
    let client = reqwest::Client::new();
    let key: Value = client
        .post(format!("{acme_admin}/api/v1/providers/anthropic/keys"))
        .json(&json!({ "api_key": SECRET }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = key["id"].as_str().unwrap();

    let patched = client
        .patch(format!("{other_admin}/api/v1/providers/keys/{id}"))
        .json(&json!({ "enabled": false }))
        .send()
        .await
        .unwrap();
    let tested = client
        .post(format!("{other_admin}/api/v1/providers/keys/{id}/test"))
        .send()
        .await
        .unwrap();

    assert_eq!(patched.status(), 404);
    assert_eq!(tested.status(), 404);
}

#[tokio::test]
async fn spec_117_an_admin_sets_a_model_price_and_the_listing_shows_it_as_custom() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let admin = serve(&pool, caller(&organization, &["matos-admin"])).await;
    let member = serve(&pool, caller(&organization, &[])).await;
    let client = reqwest::Client::new();
    client
        .post(format!("{admin}/api/v1/providers/anthropic/keys"))
        .json(&json!({ "api_key": SECRET }))
        .send()
        .await
        .unwrap();
    let change = json!({
        "provider": "anthropic",
        "model": "claude-haiku-5-5",
        "input_per_mtok_micros": 1_500_000,
        "output_per_mtok_micros": 7_000_000,
    });

    let denied = client
        .patch(format!("{member}/api/v1/models/price"))
        .json(&change)
        .send()
        .await
        .unwrap();
    let before: Value = client
        .get(format!("{member}/api/v1/models"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let set = client
        .patch(format!("{admin}/api/v1/models/price"))
        .json(&change)
        .send()
        .await
        .unwrap();
    let set_status = set.status();
    let set: Value = set.json().await.unwrap();
    let after: Value = client
        .get(format!("{member}/api/v1/models"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    assert_eq!(denied.status(), 403);
    assert_eq!(
        before["models"][0]["price"]["output_per_mtok_micros"],
        5_000_000
    );
    assert_eq!(before["models"][0]["price"]["custom"], false);
    assert_eq!(set_status, 200, "{set}");
    assert_eq!(set["price"]["custom"], true);
    assert_eq!(set["updated_by"], "user-1");
    assert_eq!(
        after["models"][0]["price"]["input_per_mtok_micros"],
        1_500_000
    );
    assert_eq!(
        after["models"][0]["price"]["output_per_mtok_micros"],
        7_000_000
    );
    assert_eq!(after["models"][0]["price"]["custom"], true);
    let stored: i64 = sqlx::query_scalar(
        "SELECT output_per_mtok_micros FROM model_prices WHERE organization_id = $1 AND model = 'claude-haiku-5-5'",
    )
    .bind(organization.id.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored, 7_000_000);
}

#[tokio::test]
async fn spec_117_a_model_price_out_of_bounds_is_a_422_and_prices_never_cross_organizations() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let other = self::organization(&pool).await;
    let admin = serve(&pool, caller(&organization, &["matos-admin"])).await;
    let other_member = serve(&pool, caller(&other, &[])).await;
    let client = reqwest::Client::new();
    client
        .post(format!("{other_member}/api/v1/providers/anthropic/keys"))
        .json(&json!({ "api_key": SECRET }))
        .send()
        .await
        .unwrap();
    let other_admin = serve(&pool, caller(&other, &["matos-admin"])).await;
    client
        .post(format!("{other_admin}/api/v1/providers/anthropic/keys"))
        .json(&json!({ "api_key": SECRET }))
        .send()
        .await
        .unwrap();

    let too_dear = client
        .patch(format!("{admin}/api/v1/models/price"))
        .json(&json!({
            "provider": "anthropic", "model": "claude-haiku-5-5",
            "input_per_mtok_micros": 1_000_000_000_001u64, "output_per_mtok_micros": 1,
        }))
        .send()
        .await
        .unwrap();
    let unnamed = client
        .patch(format!("{admin}/api/v1/models/price"))
        .json(&json!({
            "provider": "anthropic", "model": "  ",
            "input_per_mtok_micros": 1, "output_per_mtok_micros": 1,
        }))
        .send()
        .await
        .unwrap();
    client
        .patch(format!("{admin}/api/v1/models/price"))
        .json(&json!({
            "provider": "anthropic", "model": "claude-haiku-5-5",
            "input_per_mtok_micros": 9, "output_per_mtok_micros": 9,
        }))
        .send()
        .await
        .unwrap();
    let elsewhere: Value = client
        .get(format!("{other_admin}/api/v1/models"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    assert_eq!(too_dear.status(), 422);
    assert_eq!(unnamed.status(), 422);
    assert_eq!(
        elsewhere["models"][0]["price"]["output_per_mtok_micros"],
        5_000_000
    );
    assert_eq!(elsewhere["models"][0]["price"]["custom"], false);
}
