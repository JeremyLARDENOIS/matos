#![allow(clippy::unwrap_used)]

use chrono::{DateTime, Duration, TimeZone, Utc};
use matos_common::OrganizationId;
use matos_core::{
    MatosUseCase,
    domain::receipt::{
        Claim, IdempotencyKey, RECEIPT_TTL, ReceiptScope, RequestFingerprint, StoredResponse,
    },
    infrastructure::postgres,
};
use sqlx::PgPool;
use uuid::Uuid;

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

async fn setup() -> Option<(PgPool, MatosUseCase)> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 2).await.unwrap();
    let usecase = MatosUseCase::with_test_policies(pool.clone());
    Some((pool, usecase))
}

async fn scope(pool: &PgPool, subject: &str) -> ReceiptScope {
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
    ReceiptScope {
        organization_id: OrganizationId(id),
        subject: subject.to_owned(),
    }
}

fn key(value: &str) -> IdempotencyKey {
    IdempotencyKey::try_from(value).unwrap()
}

fn fingerprint(body: &[u8]) -> RequestFingerprint {
    RequestFingerprint::of("POST", "/api/v1/things", body)
}

fn response(status: u16) -> StoredResponse {
    StoredResponse {
        status,
        content_type: Some("application/json".to_owned()),
        body: b"{\"ok\":true}".to_vec(),
    }
}

async fn receipts(pool: &PgPool, scope: &ReceiptScope) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE organization_id = $1")
        .bind(scope.organization_id.0)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn at(year: i32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(year, 1, 1, 0, 0, 0).unwrap()
}

#[tokio::test]
async fn a_key_is_claimed_once_then_in_progress_then_replayed() {
    let Some((pool, usecase)) = setup().await else {
        return;
    };
    let scope = scope(&pool, "user-1").await;
    let (key, same) = (key("k1"), fingerprint(b"a"));
    let now = Utc::now();

    let first = usecase.claim_receipt(&scope, &key, &same, now).await;
    assert_eq!(first.unwrap(), Claim::Started);
    let second = usecase.claim_receipt(&scope, &key, &same, now).await;
    assert_eq!(second.unwrap(), Claim::InProgress);

    usecase
        .complete_receipt(&scope, &key, &response(201), now)
        .await
        .unwrap();
    let third = usecase.claim_receipt(&scope, &key, &same, now).await;
    assert_eq!(third.unwrap(), Claim::Replay(response(201)));
}

#[tokio::test]
async fn another_fingerprint_under_the_same_key_is_reused() {
    let Some((pool, usecase)) = setup().await else {
        return;
    };
    let scope = scope(&pool, "user-1").await;
    let key = key("k1");
    let now = Utc::now();
    usecase
        .claim_receipt(&scope, &key, &fingerprint(b"a"), now)
        .await
        .unwrap();

    let other = usecase
        .claim_receipt(&scope, &key, &fingerprint(b"b"), now)
        .await;

    assert_eq!(other.unwrap(), Claim::Reused);
}

#[tokio::test]
async fn a_release_frees_the_key_and_keeps_a_completed_receipt() {
    let Some((pool, usecase)) = setup().await else {
        return;
    };
    let scope = scope(&pool, "user-1").await;
    let (pending, done, same) = (key("pending"), key("done"), fingerprint(b"a"));
    let now = Utc::now();
    usecase
        .claim_receipt(&scope, &pending, &same, now)
        .await
        .unwrap();
    usecase
        .claim_receipt(&scope, &done, &same, now)
        .await
        .unwrap();
    usecase
        .complete_receipt(&scope, &done, &response(200), now)
        .await
        .unwrap();

    usecase.release_receipt(&scope, &pending).await.unwrap();
    usecase.release_receipt(&scope, &done).await.unwrap();

    let again = usecase.claim_receipt(&scope, &pending, &same, now).await;
    assert_eq!(again.unwrap(), Claim::Started);
    let kept = usecase.claim_receipt(&scope, &done, &same, now).await;
    assert_eq!(kept.unwrap(), Claim::Replay(response(200)));
}

#[tokio::test]
async fn two_subjects_and_two_organizations_never_share_a_key() {
    let Some((pool, usecase)) = setup().await else {
        return;
    };
    let first = scope(&pool, "user-1").await;
    let second = ReceiptScope {
        organization_id: first.organization_id,
        subject: "user-2".to_owned(),
    };
    let third = scope(&pool, "user-1").await;
    let (key, same) = (key("shared"), fingerprint(b"a"));
    let now = Utc::now();

    for scope in [&first, &second, &third] {
        let claim = usecase.claim_receipt(scope, &key, &same, now).await;
        assert_eq!(claim.unwrap(), Claim::Started);
    }
}

#[tokio::test]
async fn a_receipt_past_the_ttl_is_restarted_with_the_new_fingerprint() {
    let Some((pool, usecase)) = setup().await else {
        return;
    };
    let scope = scope(&pool, "user-1").await;
    let key = key("k1");
    let old = Utc::now() - RECEIPT_TTL - Duration::hours(1);
    usecase
        .claim_receipt(&scope, &key, &fingerprint(b"a"), old)
        .await
        .unwrap();
    usecase
        .complete_receipt(&scope, &key, &response(201), old)
        .await
        .unwrap();
    let now = Utc::now();

    let restarted = usecase
        .claim_receipt(&scope, &key, &fingerprint(b"b"), now)
        .await;
    assert_eq!(restarted.unwrap(), Claim::Started);

    let pending = usecase
        .claim_receipt(&scope, &key, &fingerprint(b"b"), now)
        .await;
    assert_eq!(pending.unwrap(), Claim::InProgress);
}

#[tokio::test]
async fn a_purge_deletes_the_receipts_created_before_the_cutoff_and_only_them() {
    let Some((pool, usecase)) = setup().await else {
        return;
    };
    let scope = scope(&pool, "user-1").await;
    let same = fingerprint(b"a");
    for (name, year) in [("older", 2001), ("newer", 2003)] {
        usecase
            .claim_receipt(&scope, &key(name), &same, at(year))
            .await
            .unwrap();
    }

    let purged = usecase.purge_receipts(at(2002)).await.unwrap();

    assert!(purged >= 1);
    assert_eq!(receipts(&pool, &scope).await, 1);
    let kept = usecase
        .claim_receipt(&scope, &key("newer"), &same, at(2003))
        .await;
    assert_eq!(kept.unwrap(), Claim::InProgress);
}
