#![allow(clippy::unwrap_used)]

use std::{str::FromStr, time::Duration};

use matos_common::OrganizationId;
use matos_core::{MatosUseCase, domain::authorization::Subject};
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use tokio::task::JoinSet;
use uuid::Uuid;

async fn pool(max_connections: u32) -> Option<PgPool> {
    let url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => {
            eprintln!("skipped: DATABASE_URL is unset");
            return None;
        }
    };
    let options = PgConnectOptions::from_str(&url).unwrap();
    Some(
        PgPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(options)
            .await
            .unwrap(),
    )
}

async fn member(pool: &PgPool) -> Subject {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(id)
    .bind(format!("authz-pool-{}", id.simple()))
    .bind(format!("http://idp.test/realms/{id}"))
    .execute(pool)
    .await
    .unwrap();
    Subject {
        id: "user-1".into(),
        organization_id: OrganizationId(id),
        actor: None,
        is_admin: false,
    }
}

async fn decisions(pool: &PgPool, subject: &Subject) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM authorization_decisions WHERE organization_id = $1")
        .bind(subject.organization_id.0)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_decision_is_audited_while_its_transaction_holds_the_last_connection() {
    let Some(pool) = pool(1).await else { return };
    let subject = member(&pool).await;
    let usecase = MatosUseCase::with_test_policies(pool.clone());

    usecase.list_approvals(subject.clone(), None).await.unwrap();

    assert_eq!(decisions(&pool, &subject).await, 1);
}

#[tokio::test]
async fn a_burst_larger_than_the_pool_is_served() {
    const BURST: usize = 40;
    let Some(pool) = pool(2).await else { return };
    let subject = member(&pool).await;
    let usecase = MatosUseCase::with_test_policies(pool.clone());

    let mut calls = JoinSet::new();
    for _ in 0..BURST {
        let (usecase, subject) = (usecase.clone(), subject.clone());
        calls.spawn(async move { usecase.list_approvals(subject, None).await });
    }
    while let Some(call) = calls.join_next().await {
        call.unwrap().unwrap();
    }

    assert_eq!(decisions(&pool, &subject).await, BURST as i64);
}
