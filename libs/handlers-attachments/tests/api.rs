#![allow(clippy::unwrap_used)]

use axum::{Extension, Router};
use chrono::Utc;
use matos_auth::{AcceptedClients, FerrisKeyVerifier, Identity};
use matos_common::OrganizationId;
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug,
    domain::agent::SecretToken,
    infrastructure::{
        attachment::{AttachmentStorage, MemoryAttachmentStore},
        postgres,
    },
};
use matos_handlers::{AppState, Caller};
use reqwest::{StatusCode, multipart};
use serde_json::Value;
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

const HARD_MAX: u64 = 100 * 1024 * 1024;
const PDF: &[u8] = b"%PDF-1.7\nbody";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0000";
const GIF: &[u8] = b"GIF89a\x01\x00\x01\x00";

struct Fixture {
    pool: PgPool,
    organization: Organization,
    state: AppState,
    store: MemoryAttachmentStore,
}

async fn fixture() -> Option<Fixture> {
    let url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => return None,
    };
    let pool = postgres::connect(&url, 3).await.unwrap();
    let organization = organization(&pool).await;
    let store = MemoryAttachmentStore::default();
    let usecase = MatosUseCase::with_test_policies(pool.clone())
        .with_attachments(AttachmentStorage::Memory(store.clone()), HARD_MAX);
    let state = AppState {
        usecase,
        verifier: FerrisKeyVerifier::new(AcceptedClients::new(["matos-console"])),
        delegation: None,
    };
    Some(Fixture {
        pool,
        organization,
        state,
        store,
    })
}

async fn organization(pool: &PgPool) -> Organization {
    let id = Uuid::now_v7();
    let slug = format!("test-{}", id.simple());
    let issuer_url = format!("http://idp.test/realms/{slug}");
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
        created_at: Utc::now(),
    }
}

async fn serve(state: &AppState, organization: &Organization, subject: &str) -> String {
    let caller = Caller {
        identity: Identity {
            subject: subject.into(),
            issuer: organization.issuer_url.clone(),
            client_id: "matos-console".into(),
            username: None,
            email: None,
            display_name: None,
            actor: None,
            roles: vec![],
            scopes: vec![],
            expires_at: None,
        },
        organization: organization.clone(),
        token: SecretToken::new("token"),
    };
    let app: Router = matos_handlers_attachments::router(HARD_MAX)
        .layer(Extension(caller))
        .with_state(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
}

async fn send(base: &str, name: &str, bytes: &'static [u8]) -> reqwest::Response {
    let part = multipart::Part::bytes(bytes).file_name(name.to_owned());
    reqwest::Client::new()
        .post(format!("{base}/api/v1/attachments"))
        .multipart(multipart::Form::new().part("file", part))
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn a_pdf_and_a_png_are_stored_and_described() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let base = serve(&fixture.state, &fixture.organization, "ann").await;

    let pdf = send(&base, "spec.pdf", PDF).await;
    assert_eq!(pdf.status(), StatusCode::CREATED);
    let pdf: Value = pdf.json().await.unwrap();
    let png: Value = send(&base, "shot.png", PNG).await.json().await.unwrap();

    assert_eq!(pdf["media_type"], "application/pdf");
    assert_eq!(pdf["name"], "spec.pdf");
    assert_eq!(pdf["size_bytes"], PDF.len());
    assert_eq!(png["media_type"], "image/png");
    assert_eq!(fixture.store.keys().len(), 2);
}

#[tokio::test]
async fn a_file_over_the_organization_limit_is_refused_and_nothing_is_stored() {
    let Some(fixture) = fixture().await else {
        return;
    };
    sqlx::query("UPDATE organizations SET attachment_max_bytes = 8 WHERE id = $1")
        .bind(fixture.organization.id.0)
        .execute(&fixture.pool)
        .await
        .unwrap();
    let base = serve(&fixture.state, &fixture.organization, "ann").await;

    let response = send(&base, "spec.pdf", PDF).await;

    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], "attachment_too_large");
    assert!(fixture.store.keys().is_empty());
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM card_attachments WHERE organization_id = $1")
            .bind(fixture.organization.id.0)
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(rows, 0);
}

#[tokio::test]
async fn a_content_that_is_not_an_allowed_type_is_refused_whatever_its_name() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let base = serve(&fixture.state, &fixture.organization, "ann").await;

    for (name, bytes) in [
        ("anim.gif", GIF),
        ("tool.png", &b"MZ\x90\x00\x03\x00\x00\x00"[..]),
        ("empty.pdf", &b""[..]),
    ] {
        let response = send(&base, name, bytes_static(bytes)).await;
        assert_eq!(
            response.status(),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "{name}"
        );
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["code"], "attachment_type_unsupported");
    }
    assert!(fixture.store.keys().is_empty());
}

fn bytes_static(bytes: &[u8]) -> &'static [u8] {
    Box::leak(bytes.to_vec().into_boxed_slice())
}

#[tokio::test]
async fn only_the_author_reads_a_free_attachment_and_nobody_outside_the_organization() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let ann = serve(&fixture.state, &fixture.organization, "ann").await;
    let bob = serve(&fixture.state, &fixture.organization, "bob").await;
    let other_org = organization(&fixture.pool).await;
    let outsider = serve(&fixture.state, &other_org, "ann").await;
    let created: Value = send(&ann, "spec.pdf", PDF).await.json().await.unwrap();
    let path = format!(
        "/api/v1/attachments/{}/content",
        created["id"].as_str().unwrap()
    );

    let own = reqwest::get(format!("{ann}{path}")).await.unwrap();
    assert_eq!(own.status(), StatusCode::OK);
    assert_eq!(own.headers()["content-type"], "application/pdf");
    assert_eq!(own.headers()["content-disposition"], "inline");
    assert_eq!(own.bytes().await.unwrap().as_ref(), PDF);

    for base in [&bob, &outsider] {
        let denied = reqwest::get(format!("{base}{path}")).await.unwrap();
        assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    }
}

#[tokio::test]
async fn a_free_attachment_can_be_withdrawn_by_its_author() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let ann = serve(&fixture.state, &fixture.organization, "ann").await;
    let created: Value = send(&ann, "spec.pdf", PDF).await.json().await.unwrap();
    let url = format!(
        "{ann}/api/v1/attachments/{}",
        created["id"].as_str().unwrap()
    );

    let deleted = reqwest::Client::new().delete(&url).send().await.unwrap();

    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    assert!(fixture.store.keys().is_empty());
    let again = reqwest::Client::new().delete(&url).send().await.unwrap();
    assert_eq!(again.status(), StatusCode::NOT_FOUND);
}
