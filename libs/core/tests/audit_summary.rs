#![allow(clippy::unwrap_used)]

use chrono::{DateTime, Duration, Utc};
use matos_common::{CoreError, OrganizationId};
use matos_core::{
    MatosUseCase,
    domain::{authorization::Subject, cost::Period},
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
        id: "admin-1".into(),
        organization_id,
        actor: None,
        is_admin,
    }
}

fn window() -> (DateTime<Utc>, DateTime<Utc>) {
    let to = Utc::now();
    (to - Duration::days(14), to)
}

fn period() -> Period {
    let (from, to) = window();
    Period::new(Some(from), Some(to), to).unwrap()
}

async fn event(
    pool: &PgPool,
    org: OrganizationId,
    kind: &str,
    payload: serde_json::Value,
    at: DateTime<Utc>,
) {
    sqlx::query(
        "INSERT INTO outbox_events (id, organization_id, topic, kind, partition_key, envelope, created_at, published_at)
         VALUES ($1, $2, 'approvals', $3, $4, $5, $6, $6)",
    )
    .bind(Uuid::now_v7())
    .bind(org.0)
    .bind(kind)
    .bind(Uuid::now_v7())
    .bind(full_envelope(org.0, "approvals", kind, payload, at))
    .bind(at)
    .execute(pool)
    .await
    .unwrap();
}

async fn decided(pool: &PgPool, org: OrganizationId, status: &str, at: DateTime<Utc>) {
    event(
        pool,
        org,
        "approval.decided",
        serde_json::json!({ "status": status }),
        at,
    )
    .await;
}

async fn requested(pool: &PgPool, org: OrganizationId, at: DateTime<Utc>) {
    event(pool, org, "approval.requested", serde_json::json!({}), at).await;
}

async fn run(pool: &PgPool, org: OrganizationId, allow_writes: Option<bool>, at: DateTime<Utc>) {
    let card = Uuid::now_v7();
    sqlx::query(
        r#"INSERT INTO cards (id, organization_id, title, description, "column", created_by_subject,
                              version, created_at, updated_at)
           VALUES ($1, $2, 'c', '', 'todo', 'test', 1, now(), now())"#,
    )
    .bind(card)
    .bind(org.0)
    .execute(pool)
    .await
    .unwrap();
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO runs (id, organization_id, card_id, initiated_by, status, pipeline, created_at)
         VALUES ($1, $2, $3, 'u', 'succeeded', '{}', $4)",
    )
    .bind(id)
    .bind(org.0)
    .bind(card)
    .bind(at)
    .execute(pool)
    .await
    .unwrap();
    let Some(allow_writes) = allow_writes else {
        return;
    };
    let agent = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO agents (id, organization_id, slug, name, archived, created_by, created_at, updated_at)
         VALUES ($1, $2, $3, 'A', false, 'test', now(), now())",
    )
    .bind(agent)
    .bind(org.0)
    .bind(format!("a-{}", agent.simple()))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO agent_tasks (run_id, organization_id, card_id, agent_id, allow_writes, created_by, created_at)
         VALUES ($1, $2, $3, $4, $5, 'u', $6)",
    )
    .bind(id)
    .bind(org.0)
    .bind(card)
    .bind(agent)
    .bind(allow_writes)
    .bind(at)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn the_summary_counts_the_events_and_runs_of_the_window() {
    let Some(pool) = pool().await else { return };
    let org = organization(&pool).await;
    let (from, to) = window();
    let inside = to - Duration::days(3);
    let before = from - Duration::seconds(1);
    let after = to + Duration::seconds(1);

    decided(&pool, org, "approved", inside).await;
    decided(&pool, org, "approved", from).await;
    decided(&pool, org, "rejected", inside).await;
    decided(&pool, org, "expired", inside).await;
    decided(&pool, org, "rejected", before).await;
    decided(&pool, org, "approved", after).await;
    decided(&pool, org, "approved", to).await;
    requested(&pool, org, inside).await;
    requested(&pool, org, inside).await;
    requested(&pool, org, before).await;
    run(&pool, org, Some(false), inside).await;
    run(&pool, org, Some(false), from).await;
    run(&pool, org, Some(true), inside).await;
    run(&pool, org, None, inside).await;
    run(&pool, org, Some(false), before).await;
    run(&pool, org, Some(false), to).await;

    let summary = MatosUseCase::with_test_policies(pool.clone())
        .audit_summary(subject(org, true), period())
        .await
        .unwrap();

    assert_eq!(summary.approvals_decided, 3);
    assert_eq!(summary.approvals_rejected, 1);
    assert_eq!(summary.approvals_pending_created, 2);
    assert_eq!(summary.runs_total, 3);
    assert_eq!(summary.runs_read_only, 2);
}

#[tokio::test]
async fn another_organization_is_not_counted() {
    let Some(pool) = pool().await else { return };
    let (mine, other) = (organization(&pool).await, organization(&pool).await);
    let inside = Utc::now() - Duration::days(2);
    decided(&pool, other, "rejected", inside).await;
    requested(&pool, other, inside).await;
    run(&pool, other, Some(false), inside).await;
    let case = MatosUseCase::with_test_policies(pool.clone());

    let summary = case
        .audit_summary(subject(mine, true), period())
        .await
        .unwrap();
    assert_eq!(summary.approvals_decided, 0);
    assert_eq!(summary.approvals_rejected, 0);
    assert_eq!(summary.approvals_pending_created, 0);
    assert_eq!(summary.runs_total, 0);
    assert_eq!(summary.runs_read_only, 0);

    let theirs = case
        .audit_summary(subject(other, true), period())
        .await
        .unwrap();
    assert_eq!(theirs.approvals_rejected, 1);
    assert_eq!(theirs.runs_read_only, 1);
}

#[tokio::test]
async fn an_agent_reads_no_summary() {
    let Some(pool) = pool().await else { return };
    let org = organization(&pool).await;
    let agent = Subject {
        actor: Some("agent:iris".into()),
        ..subject(org, true)
    };
    let result = MatosUseCase::with_test_policies(pool.clone())
        .audit_summary(agent, period())
        .await;
    assert!(matches!(result, Err(CoreError::Forbidden { .. })));
}

fn full_envelope(
    organization: Uuid,
    topic: &str,
    kind: &str,
    payload: serde_json::Value,
    at: chrono::DateTime<chrono::Utc>,
) -> serde_json::Value {
    let mut payload = payload;
    if let Some(fields) = payload.as_object_mut() {
        let defaults = [
            ("organization_id", serde_json::json!(organization)),
            ("approval_id", serde_json::json!(Uuid::now_v7())),
            ("card_id", serde_json::Value::Null),
            ("run_id", serde_json::Value::Null),
            ("version", serde_json::json!(1)),
            ("decided_by", serde_json::json!("u")),
            ("kind", serde_json::json!("tool_call")),
            ("requested_by_agent_id", serde_json::Value::Null),
            ("author", serde_json::json!({"subject": "u", "actor": null})),
            ("title", serde_json::json!("t")),
            ("transcript_id", serde_json::Value::Null),
        ];
        for (key, value) in defaults {
            fields.entry(key).or_insert(value);
        }
    }
    serde_json::json!({
        "id": Uuid::now_v7(),
        "kind": kind,
        "topic": topic,
        "organization_id": organization,
        "partition_key": Uuid::now_v7(),
        "occurred_at": at,
        "traceparent": null,
        "payload": payload,
    })
}
