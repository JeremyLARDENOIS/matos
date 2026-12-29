#![allow(clippy::unwrap_used)]

use matos_common::{CoreError, OrganizationId};
use matos_core::{
    DelegateSubtask, MatosUseCase,
    domain::{
        agent_task::{actor_of, subtask::SubtaskRefusal},
        authorization::Subject,
        card::{
            Card, Column,
            service::{CreateTask, MoveCard},
        },
        crew::{
            CrewAgent,
            service::{CreateAgent, UpdateAgent},
        },
    },
    infrastructure::postgres,
};
use serde_json::json;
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

type Decision = (String, Option<String>, String, Option<Uuid>, bool);

struct World {
    usecase: MatosUseCase,
    organization: OrganizationId,
    pool: PgPool,
}

async fn world() -> Option<World> {
    let pool: PgPool = postgres::connect(&database_url()?, 3).await.unwrap();
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(id)
    .bind(format!("test-{}", id.simple()))
    .bind(format!("http://idp.test/realms/{id}"))
    .execute(&pool)
    .await
    .unwrap();
    Some(World {
        usecase: MatosUseCase::with_test_policies(pool.clone()),
        organization: OrganizationId(id),
        pool,
    })
}

impl World {
    fn person(&self) -> Subject {
        Subject {
            id: "user-1".into(),
            organization_id: self.organization,
            actor: None,
            is_admin: false,
        }
    }

    fn delegating(&self, agent: &CrewAgent) -> Subject {
        Subject {
            actor: Some(actor_of(agent.slug.as_str())),
            ..self.person()
        }
    }

    async fn agent(
        &self,
        slug: &str,
        grants: &[&str],
        reports_to: Option<&CrewAgent>,
    ) -> CrewAgent {
        self.usecase
            .create_crew_agent(
                Subject {
                    is_admin: true,
                    ..self.person()
                },
                CreateAgent {
                    slug: slug.into(),
                    name: slug.into(),
                    role: String::new(),
                    description: String::new(),
                    model: String::new(),
                    hue: 0,
                    reports_to: reports_to.map(|agent| agent.id),
                    instructions: String::new(),
                    connector_grants: vec![],
                    repository_grants: grants.iter().map(|g| (*g).to_owned()).collect(),
                },
            )
            .await
            .unwrap()
    }

    async fn lead(&self, grants: &[&str], config: serde_json::Value) -> CrewAgent {
        let lead = self.agent("lead", grants, None).await;
        self.usecase
            .update_crew_agent(
                Subject {
                    is_admin: true,
                    ..self.person()
                },
                lead.id,
                UpdateAgent {
                    config: Some(config),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
    }

    async fn task(&self, agent: &CrewAgent, repositories: &[&str]) -> Card {
        self.usecase
            .create_task(
                self.person(),
                CreateTask {
                    title: "Audit".into(),
                    description: String::new(),
                    priority: Default::default(),
                    client: None,
                    project: None,
                    assignee_agent: Some(agent.id),
                    parent: None,
                    repositories: repositories.iter().map(|r| (*r).to_owned()).collect(),
                    model: None,
                    attachment_ids: vec![],
                },
            )
            .await
            .unwrap()
    }

    async fn delegate(
        &self,
        lead: &CrewAgent,
        parent: &Card,
        slug: &str,
        repositories: &[&str],
    ) -> Result<Card, SubtaskRefusal> {
        self.usecase
            .delegate_subtask(
                self.delegating(lead),
                lead.id,
                parent.id,
                DelegateSubtask {
                    title: "Fix the thing".into(),
                    description: "Details".into(),
                    agent_slug: slug.into(),
                    repositories: repositories.iter().map(|r| (*r).to_owned()).collect(),
                },
            )
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_delegating_agent_creates_a_todo_subtask_for_its_report_with_the_repositories_it_names() {
    let Some(world) = world().await else {
        return;
    };
    let lead = world
        .lead(&["acme/web", "acme/api"], json!({"canDeleg": true}))
        .await;
    world.agent("worker", &[], Some(&lead)).await;
    let parent = world.task(&lead, &["acme/web", "acme/api"]).await;

    let subtask = world
        .delegate(&lead, &parent, "worker", &["acme/web"])
        .await
        .unwrap();

    assert_eq!(subtask.column, Column::Todo);
    assert_eq!(subtask.attributes.parent_id, Some(parent.id));
    assert_eq!(subtask.attributes.repositories.as_slice(), ["acme/web"]);
    assert!(subtask.attributes.assignee_agent_id.is_some());
}

#[tokio::test]
async fn a_repository_the_task_does_not_list_creates_nothing() {
    let Some(world) = world().await else {
        return;
    };
    let lead = world
        .lead(&["acme/web", "acme/api"], json!({"canDeleg": true}))
        .await;
    world.agent("worker", &[], Some(&lead)).await;
    let parent = world.task(&lead, &["acme/web"]).await;

    for name in ["acme/api", "acme/other"] {
        let refusal = world
            .delegate(&lead, &parent, "worker", &[name])
            .await
            .unwrap_err();
        assert_eq!(refusal, SubtaskRefusal::RepositoryNotHandable(name.into()));
    }
    let open = world
        .delegate(&lead, &parent, "worker", &["acme/web"])
        .await;
    assert!(open.is_ok());
}

#[tokio::test]
async fn a_repository_the_member_chose_goes_down_to_a_subtask_without_a_grant() {
    let Some(world) = world().await else {
        return;
    };
    let lead = world.lead(&[], json!({"canDeleg": true})).await;
    world.agent("worker", &[], Some(&lead)).await;
    let parent = world.task(&lead, &["acme/api"]).await;

    let subtask = world
        .delegate(&lead, &parent, "worker", &["acme/api"])
        .await
        .unwrap();

    assert_eq!(subtask.attributes.repositories.as_slice(), ["acme/api"]);
}

#[tokio::test]
async fn parallelism_counts_open_subtasks_and_a_done_one_frees_a_slot() {
    let Some(world) = world().await else {
        return;
    };
    let lead = world
        .lead(&[], json!({"canDeleg": true, "dPar": "2"}))
        .await;
    world.agent("worker", &[], Some(&lead)).await;
    let parent = world.task(&lead, &[]).await;

    let first = world.delegate(&lead, &parent, "worker", &[]).await.unwrap();
    world.delegate(&lead, &parent, "worker", &[]).await.unwrap();
    assert_eq!(
        world
            .delegate(&lead, &parent, "worker", &[])
            .await
            .unwrap_err(),
        SubtaskRefusal::TooManyOpen(2)
    );

    world
        .usecase
        .move_card(
            world.person(),
            first.id,
            MoveCard {
                to: Column::Done,
                expected_version: first.version,
                run_id: None,
            },
        )
        .await
        .unwrap();
    assert!(world.delegate(&lead, &parent, "worker", &[]).await.is_ok());
}

#[tokio::test]
async fn an_agent_that_may_not_delegate_or_a_stranger_creates_nothing() {
    let Some(world) = world().await else {
        return;
    };
    let silent = world.lead(&[], json!({"canDeleg": false})).await;
    world.agent("worker", &[], Some(&silent)).await;
    let parent = world.task(&silent, &[]).await;
    assert_eq!(
        world
            .delegate(&silent, &parent, "worker", &[])
            .await
            .unwrap_err(),
        SubtaskRefusal::MayNotDelegate
    );
    assert_eq!(
        world
            .delegate(&silent, &parent, "nobody", &[])
            .await
            .unwrap_err(),
        SubtaskRefusal::MayNotDelegate
    );
}

#[tokio::test]
async fn a_person_acting_without_the_agent_cannot_delegate() {
    let Some(world) = world().await else {
        return;
    };
    let lead = world.lead(&[], json!({"canDeleg": true})).await;
    world.agent("worker", &[], Some(&lead)).await;
    let parent = world.task(&lead, &[]).await;

    let result = world
        .usecase
        .delegate_subtask(
            world.person(),
            lead.id,
            parent.id,
            DelegateSubtask {
                title: "x".into(),
                description: String::new(),
                agent_slug: "worker".into(),
                repositories: vec![],
            },
        )
        .await;

    assert!(matches!(result, Err(CoreError::Forbidden { .. })));
}

#[tokio::test]
async fn the_decision_names_the_delegating_agent_and_no_human_move_is_recorded() {
    let Some(world) = world().await else {
        return;
    };
    let lead = world.lead(&[], json!({"canDeleg": true})).await;
    world.agent("worker", &[], Some(&lead)).await;
    let parent = world.task(&lead, &[]).await;

    let subtask = world.delegate(&lead, &parent, "worker", &[]).await.unwrap();

    let decisions: Vec<Decision> = sqlx::query_as(
        "SELECT subject, actor, action, resource_id, allowed FROM authorization_decisions \
         WHERE organization_id = $1 AND (action = 'card.delegate' OR resource_id = $2)",
    )
    .bind(world.organization.0)
    .bind(subtask.id.0)
    .fetch_all(&world.pool)
    .await
    .unwrap();

    assert_eq!(
        decisions,
        vec![(
            "user-1".to_owned(),
            Some("agent:lead".to_owned()),
            "card.delegate".to_owned(),
            Some(parent.id.0),
            true,
        )]
    );
    assert_eq!(subtask.created_by.actor.as_deref(), Some("agent:lead"));
}
