#![allow(clippy::unwrap_used)]

use chrono::{Duration, DurationRound, Utc};
use matos_common::{AgentId, CoreError, OrganizationId, RunId};
use matos_core::{
    MatosUseCase,
    domain::{
        agent_memory::{AgentMemory, AgentMemoryRecord, Remembered, ports::AgentMemoryRepository},
        authorization::Subject,
    },
    infrastructure::{agent_memory::postgres::PgAgentMemoryRepository, postgres},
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

async fn agent(pool: &PgPool, organization_id: OrganizationId) -> AgentId {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO agents (id, organization_id, slug, name, archived, created_by, created_at, updated_at)
         VALUES ($1, $2, $3, 'Bernard', false, 'test', now(), now())",
    )
    .bind(id)
    .bind(organization_id.0)
    .bind(format!("a-{}", id.simple()))
    .execute(pool)
    .await
    .unwrap();
    AgentId(id)
}

fn record(organization_id: OrganizationId, agent_id: AgentId, content: &str) -> AgentMemoryRecord {
    AgentMemoryRecord {
        agent_id,
        organization_id,
        content: AgentMemory::try_from(content.to_owned()).unwrap(),
        updated_by: "user-1".into(),
        updated_at: Utc::now()
            .duration_trunc(Duration::microseconds(1))
            .unwrap(),
    }
}

async fn store(pool: &PgPool, memory: &AgentMemoryRecord) -> Result<(), CoreError> {
    postgres::with_tx(pool, async |tx| {
        PgAgentMemoryRepository::new(&tx).upsert(memory).await
    })
    .await
}

async fn find(
    pool: &PgPool,
    organization_id: OrganizationId,
    agent_id: AgentId,
) -> Option<AgentMemoryRecord> {
    postgres::with_tx(pool, async |tx| {
        PgAgentMemoryRepository::new(&tx)
            .find(organization_id, agent_id)
            .await
    })
    .await
    .unwrap()
}

fn member(organization_id: OrganizationId, actor: Option<&str>) -> Subject {
    Subject {
        id: "user-1".into(),
        organization_id,
        actor: actor.map(str::to_owned),
        is_admin: true,
    }
}

#[tokio::test]
async fn a_memory_is_stored_replaced_and_kept_to_its_organization() {
    let Some(pool) = pool().await else {
        return;
    };
    let organization_id = organization(&pool).await;
    let other = organization(&pool).await;
    let agent_id = agent(&pool, organization_id).await;

    assert_eq!(find(&pool, organization_id, agent_id).await, None);
    let first = record(organization_id, agent_id, "# Notes\n- a");
    store(&pool, &first).await.unwrap();
    assert_eq!(find(&pool, organization_id, agent_id).await, Some(first));

    let second = record(organization_id, agent_id, "- b");
    store(&pool, &second).await.unwrap();
    assert_eq!(find(&pool, organization_id, agent_id).await, Some(second));
    assert_eq!(find(&pool, other, agent_id).await, None);
}

#[tokio::test]
async fn the_memory_goes_with_its_agent() {
    let Some(pool) = pool().await else {
        return;
    };
    let organization_id = organization(&pool).await;
    let agent_id = agent(&pool, organization_id).await;
    store(&pool, &record(organization_id, agent_id, "- a"))
        .await
        .unwrap();

    sqlx::query("DELETE FROM agents WHERE id = $1")
        .bind(agent_id.0)
        .execute(&pool)
        .await
        .unwrap();

    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM agent_memories WHERE agent_id = $1")
        .bind(agent_id.0)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn a_run_adds_its_facts_after_the_member_notes() {
    let Some(pool) = pool().await else {
        return;
    };
    let organization_id = organization(&pool).await;
    let agent_id = agent(&pool, organization_id).await;
    let usecase = MatosUseCase::with_test_policies(pool.clone());
    usecase
        .replace_agent_memory(member(organization_id, None), agent_id, "Notes".into())
        .await
        .unwrap();
    let run_id = RunId::new();

    let remembered = usecase
        .remember_agent_facts(
            organization_id,
            agent_id,
            run_id,
            &["Tests : `make test`", "jeton ghp_abc"],
        )
        .await
        .unwrap();

    assert_eq!(
        remembered,
        Remembered {
            added: 1,
            dropped: 1
        }
    );
    let stored = usecase
        .agent_memory(member(organization_id, None), agent_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        stored.content.as_str(),
        "Notes\n\n## Appris automatiquement\n- Tests : `make test`"
    );
    assert_eq!(stored.updated_by, format!("agent:{run_id}"));
}

#[tokio::test]
async fn agents_may_not_edit_a_memory_and_secrets_are_refused() {
    let Some(pool) = pool().await else {
        return;
    };
    let organization_id = organization(&pool).await;
    let agent_id = agent(&pool, organization_id).await;
    let usecase = MatosUseCase::with_test_policies(pool.clone());

    let as_agent = usecase
        .replace_agent_memory(
            member(organization_id, Some("agent-bernard")),
            agent_id,
            "- a".into(),
        )
        .await;
    let with_secret = usecase
        .replace_agent_memory(
            member(organization_id, None),
            agent_id,
            "- password = x".into(),
        )
        .await;

    assert!(matches!(as_agent, Err(CoreError::Forbidden { .. })));
    assert!(matches!(with_secret, Err(CoreError::Invalid(_))));
    assert_eq!(find(&pool, organization_id, agent_id).await, None);
}
