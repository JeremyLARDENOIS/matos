#![allow(clippy::unwrap_used)]

use matos_common::OrganizationId;
use matos_core::{MatosUseCase, infrastructure::postgres};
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
    Some(postgres::connect(&url, 8).await.unwrap())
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

async fn generalists(pool: &PgPool, organization_id: OrganizationId) -> Vec<(Uuid, String)> {
    sqlx::query_as("SELECT id, slug FROM agents WHERE organization_id = $1 AND generalist")
        .bind(organization_id.0)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn an_organization_created_after_the_migration_has_one_generalist_and_only_one() {
    let Some(pool) = pool().await else {
        return;
    };
    let usecase = MatosUseCase::with_test_policies(pool.clone());
    let organization_id = organization(&pool).await;

    let racing: Vec<_> = (0..6)
        .map(|_| {
            let usecase = usecase.clone();
            tokio::spawn(async move { usecase.ensure_generalist(organization_id).await })
        })
        .collect();
    let mut ids = Vec::new();
    for ensured in racing {
        ids.push(ensured.await.unwrap().unwrap().id);
    }

    let found = generalists(&pool, organization_id).await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(ids.iter().all(|id| id.0 == found[0].0));
    let (revisions, identity): (i64, String) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM agent_revisions WHERE agent_id = $1),
                (SELECT status FROM agent_identities WHERE agent_id = $1)",
    )
    .bind(found[0].0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(revisions, 1);
    assert_eq!(identity, "pending");
}

#[tokio::test]
async fn the_local_organization_is_created_with_its_generalist() {
    let Some(pool) = pool().await else {
        return;
    };
    let usecase = MatosUseCase::with_test_policies(pool.clone());

    let first = usecase.ensure_local_organization().await.unwrap();
    let again = usecase.ensure_local_organization().await.unwrap();

    assert_eq!(first.id, again.id);
    assert_eq!(generalists(&pool, first.id).await.len(), 1);
}

#[tokio::test]
async fn the_generalist_takes_another_slug_when_generaliste_is_taken() {
    let Some(pool) = pool().await else {
        return;
    };
    let usecase = MatosUseCase::with_test_policies(pool.clone());
    let organization_id = organization(&pool).await;
    sqlx::query(
        "INSERT INTO agents (id, organization_id, slug, name, created_by, created_at, updated_at)
         VALUES ($1, $2, 'generaliste', 'Ancien', 'test', now(), now())",
    )
    .bind(Uuid::now_v7())
    .bind(organization_id.0)
    .execute(&pool)
    .await
    .unwrap();

    let generalist = usecase.ensure_generalist(organization_id).await.unwrap();

    assert_eq!(generalist.slug.as_str(), "generaliste-2");
    assert_eq!(generalist.name, "Généraliste");
}

#[tokio::test]
async fn the_database_refuses_a_second_generalist() {
    let Some(pool) = pool().await else {
        return;
    };
    let usecase = MatosUseCase::with_test_policies(pool.clone());
    let organization_id = organization(&pool).await;
    usecase.ensure_generalist(organization_id).await.unwrap();

    let second = sqlx::query(
        "INSERT INTO agents (id, organization_id, slug, name, created_by, created_at, updated_at, generalist)
         VALUES ($1, $2, 'autre', 'Autre', 'test', now(), now(), true)",
    )
    .bind(Uuid::now_v7())
    .bind(organization_id.0)
    .execute(&pool)
    .await
    .unwrap_err();

    let violated = second
        .as_database_error()
        .and_then(|error| error.constraint())
        .map(str::to_owned);
    assert_eq!(violated.as_deref(), Some("agents_one_generalist"));
    assert_eq!(generalists(&pool, organization_id).await.len(), 1);
}
