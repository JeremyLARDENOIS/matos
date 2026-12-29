#![allow(clippy::unwrap_used)]

use chrono::{SubsecRound, Utc};
use matos_common::{OrganizationId, RoutineId};
use matos_core::domain::execution::ports::MockCodeHost;
use matos_core::{
    MatosUseCase,
    domain::{
        agent::SecretToken,
        agent_identity::{AgentIdentity, ProvisionedClient, ports::AgentIdentityRepository},
        authorization::Subject,
        card::attributes::Priority,
        crew::{CrewAgent, service::CreateAgent},
        provider::ProviderKind,
        routine::{
            IfMissed, IfOpen,
            github::GithubTriggerSpec,
            service::{AddTrigger, CreateRoutine},
        },
        user_provider::service::PutUserProvider,
    },
    infrastructure::{
        agent_identity::postgres::PgAgentIdentityRepository, crypto::SecretCipher, postgres,
    },
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::{Arc, Mutex as StdMutex};
use tokio::sync::Mutex;
use uuid::Uuid;

const BATCH: i64 = 1_000;

/// A tick claims every organization's deliveries and replies: the tests
/// take turns, start to end.
static SERIAL: Mutex<()> = Mutex::const_new(());

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

struct Fixture {
    pool: PgPool,
    usecase: MatosUseCase,
    organization_id: OrganizationId,
    installation_id: i64,
}

#[derive(Debug, sqlx::FromRow)]
struct Passage {
    status: String,
    origin: String,
    subject: Option<String>,
    card_id: Option<Uuid>,
    reason: Option<String>,
}

async fn fixture() -> Option<Fixture> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 5).await.unwrap();
    let id = Uuid::now_v7();
    let slug = format!("test-{}", id.simple());
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(id)
    .bind(&slug)
    .bind(format!("http://idp.test/realms/{slug}"))
    .execute(&pool)
    .await
    .unwrap();
    let installation_id = (Uuid::now_v7().as_u128() & 0x3FFF_FFFF_FFFF_FFFF) as i64;
    sqlx::query(
        "INSERT INTO github_installations (organization_id, installation_id, account_login, created_by, created_at)
         VALUES ($1, $2, 'acme', 'user-1', now())",
    )
    .bind(id)
    .bind(installation_id)
    .execute(&pool)
    .await
    .unwrap();
    let usecase = MatosUseCase::with_test_policies(pool.clone())
        .with_cipher(SecretCipher::new(&[1u8; 32]).unwrap())
        .with_secrets_cipher(SecretCipher::new(&[2u8; 32]).unwrap());
    Some(Fixture {
        pool,
        usecase,
        organization_id: OrganizationId(id),
        installation_id,
    })
}

impl Fixture {
    fn subject(&self) -> Subject {
        Subject {
            id: "user-1".into(),
            organization_id: self.organization_id,
            actor: None,
            is_admin: false,
        }
    }

    async fn agent(&self, repositories: &[&str]) -> CrewAgent {
        let agent = self
            .usecase
            .create_crew_agent(
                Subject {
                    is_admin: true,
                    ..self.subject()
                },
                CreateAgent {
                    slug: "relecteur".into(),
                    name: "Relecteur".into(),
                    role: String::new(),
                    description: String::new(),
                    model: String::new(),
                    hue: 0,
                    reports_to: None,
                    instructions: "Tu relis.".into(),
                    connector_grants: vec![],
                    repository_grants: repositories.iter().map(|r| (*r).to_owned()).collect(),
                },
            )
            .await
            .unwrap();
        activate_identity(&self.pool, &SecretCipher::new(&[2u8; 32]).unwrap(), &agent).await;
        agent
    }

    async fn routine(
        &self,
        agent: &CrewAgent,
        if_open: IfOpen,
        github: GithubTriggerSpec,
    ) -> RoutineId {
        self.named("Review", agent, if_open, github).await
    }

    async fn named(
        &self,
        name: &str,
        agent: &CrewAgent,
        if_open: IfOpen,
        github: GithubTriggerSpec,
    ) -> RoutineId {
        let routine = self
            .usecase
            .create_routine(
                self.subject(),
                CreateRoutine {
                    slug: None,
                    name: name.into(),
                    prompt: "Relis la pull request.".into(),
                    agent_id: agent.id,
                    project_id: None,
                    priority: Priority::Normal,
                    title_template: None,
                    timezone: None,
                    enabled: true,
                    if_open,
                    if_missed: IfMissed::Skip,
                    allow_writes: false,
                    schedule: None,
                },
            )
            .await
            .unwrap()
            .routine
            .id;
        self.usecase
            .add_routine_trigger(
                self.subject(),
                routine,
                AddTrigger {
                    kind: "github".into(),
                    enabled: true,
                    schedule: None,
                    github: Some(github),
                },
            )
            .await
            .unwrap();
        routine
    }

    /// Stands in for the webhook: queues a delivery.
    async fn deliver(&self, event: &str, mut payload: Value) -> String {
        payload["installation"] = json!({"id": self.installation_id});
        let delivery = Uuid::now_v7().to_string();
        sqlx::query(
            "INSERT INTO github_routine_events (delivery_id, event, installation_id, payload, status, received_at)
             VALUES ($1, $2, $3, $4, 'pending', now())",
        )
        .bind(&delivery)
        .bind(event)
        .bind(self.installation_id)
        .bind(payload)
        .execute(&self.pool)
        .await
        .unwrap();
        self.usecase
            .tick_github_events(Utc::now().trunc_subsecs(6), BATCH)
            .await
            .unwrap();
        delivery
    }

    async fn settled(&self, delivery: &str) -> (String, Option<String>, bool) {
        sqlx::query_as(
            "SELECT status, reason, payload IS NULL FROM github_routine_events WHERE delivery_id = $1",
        )
        .bind(delivery)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn passages(&self, routine: RoutineId) -> Vec<Passage> {
        sqlx::query_as(
            "SELECT status, origin, subject, card_id, reason FROM routine_runs
             WHERE routine_id = $1 ORDER BY started_at, id",
        )
        .bind(routine.0)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn card(&self, card: Uuid) -> (String, String, Vec<String>) {
        sqlx::query_as("SELECT title, description, repositories FROM cards WHERE id = $1")
            .bind(card)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

fn trigger(event: &str) -> GithubTriggerSpec {
    GithubTriggerSpec {
        event: event.into(),
        label: None,
        command: None,
        repositories: Vec::new(),
        base_branch: None,
        skip_drafts: true,
        reply: true,
    }
}

fn pull_request(repository: &str, number: i64, action: &str, association: &str) -> Value {
    json!({
        "action": action,
        "repository": {"full_name": repository},
        "sender": {"login": "alice", "type": "User"},
        "pull_request": {
            "number": number,
            "title": "Ajoute la migration",
            "body": "Corps de la PR",
            "html_url": format!("https://github.com/{repository}/pull/{number}"),
            "user": {"login": "alice", "type": "User"},
            "author_association": association,
            "labels": [],
            "draft": false,
            "head": {"ref": "feat/x"},
            "base": {"ref": "main"},
        },
    })
}

#[tokio::test]
async fn an_opened_pull_request_starts_the_review_routine_on_its_repository() {
    let _serial = SERIAL.lock().await;
    let Some(fixture) = fixture().await else {
        return;
    };
    let agent = fixture.agent(&["acme/api"]).await;
    let routine = fixture
        .routine(&agent, IfOpen::Skip, trigger("pull_request_opened"))
        .await;

    let delivery = fixture
        .deliver(
            "pull_request",
            pull_request("acme/api", 12, "opened", "MEMBER"),
        )
        .await;

    let passages = fixture.passages(routine).await;
    assert_eq!(passages.len(), 1, "{passages:?}");
    assert_eq!(passages[0].status, "created", "{passages:?}");
    assert_eq!(passages[0].origin, "github");
    assert_eq!(passages[0].subject.as_deref(), Some("acme/api#12"));
    let (title, description, repositories) = fixture.card(passages[0].card_id.unwrap()).await;
    assert!(
        title.starts_with("Review · ") && title.ends_with(" · acme/api#12"),
        "{title}"
    );
    assert!(description.starts_with("Relis la pull request.\n\n---\nÉvénement GitHub."));
    assert!(
        description.contains("<<<\nCorps de la PR\n>>>"),
        "{description}"
    );
    assert_eq!(repositories, vec!["acme/api".to_owned()]);
    let (status, _, dropped) = fixture.settled(&delivery).await;
    assert_eq!(status, "handled");
    assert!(dropped, "the payload of a settled delivery is dropped");
}

#[tokio::test]
async fn a_bot_or_an_outside_contributor_starts_nothing() {
    let _serial = SERIAL.lock().await;
    let Some(fixture) = fixture().await else {
        return;
    };
    let agent = fixture.agent(&["acme/api"]).await;
    let routine = fixture
        .routine(&agent, IfOpen::Always, trigger("mention"))
        .await;
    let comment = |body: &str, association: &str, kind: &str| {
        json!({
            "action": "created",
            "repository": {"full_name": "acme/api"},
            "sender": {"login": "matos-acme[bot]", "type": kind},
            "issue": {
                "number": 3,
                "title": "Bug",
                "html_url": "https://github.com/acme/api/issues/3",
                "user": {"login": "dave", "type": "User"},
            },
            "comment": {"body": body, "html_url": "", "author_association": association},
        })
    };

    let by_bot = fixture
        .deliver("issue_comment", comment("/matos regarde", "NONE", "Bot"))
        .await;
    let outsider = fixture
        .deliver(
            "issue_comment",
            comment("/matos regarde", "CONTRIBUTOR", "User"),
        )
        .await;

    assert!(fixture.passages(routine).await.is_empty());
    assert_eq!(
        fixture.settled(&by_bot).await.1.as_deref(),
        Some("émis par un bot")
    );
    assert_eq!(fixture.settled(&outsider).await.0, "ignored");
}

#[tokio::test]
async fn if_open_holds_per_pull_request_not_per_routine() {
    let _serial = SERIAL.lock().await;
    let Some(fixture) = fixture().await else {
        return;
    };
    let agent = fixture.agent(&["acme/api"]).await;
    let routine = fixture
        .routine(&agent, IfOpen::Queue, trigger("pull_request_opened"))
        .await;

    for (number, action) in [(12, "opened"), (13, "opened"), (12, "reopened")] {
        fixture
            .deliver(
                "pull_request",
                pull_request("acme/api", number, action, "OWNER"),
            )
            .await;
    }

    let passages = fixture.passages(routine).await;
    let statuses: Vec<(&str, Option<&str>)> = passages
        .iter()
        .map(|passage| (passage.status.as_str(), passage.subject.as_deref()))
        .collect();
    assert_eq!(
        statuses,
        vec![
            ("created", Some("acme/api#12")),
            ("created", Some("acme/api#13")),
            ("skipped", Some("acme/api#12")),
        ]
    );
    assert_eq!(
        passages[2].reason.as_deref(),
        Some("la tâche de cette issue ou pull request est encore ouverte")
    );
}

#[tokio::test]
async fn a_repository_the_agent_may_not_use_skips_the_passage() {
    let _serial = SERIAL.lock().await;
    let Some(fixture) = fixture().await else {
        return;
    };
    let agent = fixture.agent(&["acme/api"]).await;
    let routine = fixture
        .routine(&agent, IfOpen::Always, trigger("pull_request_opened"))
        .await;

    fixture
        .deliver(
            "pull_request",
            pull_request("acme/web", 4, "opened", "MEMBER"),
        )
        .await;

    let passages = fixture.passages(routine).await;
    assert_eq!(passages.len(), 1);
    assert_eq!(passages[0].status, "skipped");
    assert_eq!(
        passages[0].reason.as_deref(),
        Some("dépôt non autorisé pour l'agent")
    );
    assert!(passages[0].card_id.is_none());
}

#[tokio::test]
async fn a_disabled_trigger_or_another_event_matches_nothing() {
    let _serial = SERIAL.lock().await;
    let Some(fixture) = fixture().await else {
        return;
    };
    let agent = fixture.agent(&["acme/api"]).await;
    let routine = fixture
        .routine(&agent, IfOpen::Always, trigger("issue_opened"))
        .await;

    let delivery = fixture
        .deliver(
            "pull_request",
            pull_request("acme/api", 5, "opened", "MEMBER"),
        )
        .await;

    assert!(fixture.passages(routine).await.is_empty());
    assert_eq!(
        fixture.settled(&delivery).await.1.as_deref(),
        Some("aucune routine ne correspond")
    );
}

type Posted = Arc<StdMutex<Vec<(i64, String, u64, String)>>>;

fn recording_host() -> (MockCodeHost, Posted) {
    let posted: Posted = Arc::default();
    let mut host = MockCodeHost::new();
    let sink = Arc::clone(&posted);
    host.expect_comment_issue()
        .returning(move |_, installation, repository, number, body| {
            sink.lock().unwrap().push((
                installation,
                repository.to_string(),
                number,
                body.to_owned(),
            ));
            Box::pin(async { Ok(()) })
        });
    (host, posted)
}

impl Fixture {
    async fn provider(&self) {
        self.usecase
            .put_user_provider(PutUserProvider {
                subject: self.subject(),
                kind: ProviderKind::Anthropic,
                secret: Some(SecretToken::new("sk-ant-api03-abcdefgh1234")),
                base_url: None,
                default_model: "claude-sonnet-5-5".into(),
                is_default: None,
            })
            .await
            .unwrap();
    }

    async fn reply(&self, host: &MockCodeHost) -> usize {
        self.usecase
            .reply_github_passages(host, Some("https://matos.example/"), Utc::now(), BATCH)
            .await
            .unwrap()
    }

    /// Ends the passage's run with a last answer, or leaves a refused one alone.
    async fn finish(&self, routine: RoutineId) -> Option<Uuid> {
        let run_id: Option<Uuid> =
            sqlx::query_scalar("SELECT run_id FROM routine_runs WHERE routine_id = $1")
                .bind(routine.0)
                .fetch_one(&self.pool)
                .await
                .unwrap();
        let run_id = run_id?;
        sqlx::query("UPDATE runs SET status = 'succeeded', finished_at = now() WHERE id = $1")
            .bind(run_id)
            .execute(&self.pool)
            .await
            .unwrap();
        for (seq, text, parent) in [
            (1, "Je regarde.", None),
            (2, "Réponse finale : RAS @alice.", None),
            (3, "texte d'un sous-agent", Some("call-1")),
        ] {
            let mut payload = json!({"text": text, "truncated": false});
            if let Some(parent) = parent {
                payload["parent"] = json!(parent);
            }
            sqlx::query(
                "INSERT INTO run_events (run_id, organization_id, seq, kind, payload)
                 VALUES ($1, $2, $3, 'assistant_text', $4)",
            )
            .bind(run_id)
            .bind(self.organization_id.0)
            .bind(seq as i64)
            .bind(payload)
            .execute(&self.pool)
            .await
            .unwrap();
        }
        Some(run_id)
    }
}

#[tokio::test]
async fn the_issue_or_pull_request_gets_one_comment_when_the_run_ends() {
    let _serial = SERIAL.lock().await;
    let Some(fixture) = fixture().await else {
        return;
    };
    let agent = fixture.agent(&["acme/api"]).await;
    fixture.provider().await;
    let routine = fixture
        .routine(&agent, IfOpen::Always, trigger("pull_request_opened"))
        .await;
    fixture
        .deliver(
            "pull_request",
            pull_request("acme/api", 12, "opened", "MEMBER"),
        )
        .await;
    let card = fixture.passages(routine).await[0].card_id.unwrap();
    assert!(
        fixture.finish(routine).await.is_some(),
        "the agent run started"
    );
    let (host, posted) = recording_host();

    fixture.reply(&host).await;
    fixture.reply(&host).await;

    let posted: Vec<_> = posted
        .lock()
        .unwrap()
        .iter()
        .filter(|(installation, ..)| *installation == fixture.installation_id)
        .cloned()
        .collect();
    assert_eq!(posted.len(), 1, "{posted:?}");
    let (installation, repository, number, body) = &posted[0];
    assert_eq!(*installation, fixture.installation_id);
    assert_eq!((repository.as_str(), *number), ("acme/api", 12));
    assert!(
        body.starts_with("**Review** · terminé\n\nRéponse finale : RAS @\u{200B}alice.\n\n"),
        "{body}"
    );
    assert!(body.ends_with(&format!(
        "[Voir la tâche dans Matos](https://matos.example/tasks/{card})"
    )));
    let replied: bool =
        sqlx::query_scalar("SELECT replied_at IS NOT NULL FROM routine_runs WHERE routine_id = $1")
            .bind(routine.0)
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert!(replied);
}

#[tokio::test]
async fn a_failed_comment_is_tried_three_times_and_a_silent_trigger_never_comments() {
    let _serial = SERIAL.lock().await;
    let Some(fixture) = fixture().await else {
        return;
    };
    let agent = fixture.agent(&["acme/api"]).await;
    let loud = fixture
        .routine(&agent, IfOpen::Always, trigger("issue_opened"))
        .await;
    let quiet = fixture
        .named(
            "Review muette",
            &agent,
            IfOpen::Always,
            GithubTriggerSpec {
                reply: false,
                ..trigger("pull_request_opened")
            },
        )
        .await;
    let issue = json!({
        "action": "opened",
        "repository": {"full_name": "acme/api"},
        "sender": {"login": "alice", "type": "User"},
        "issue": {
            "number": 7,
            "title": "Bug",
            "html_url": "https://github.com/acme/api/issues/7",
            "user": {"login": "alice", "type": "User"},
            "author_association": "MEMBER",
        },
    });
    fixture.deliver("issues", issue).await;
    fixture
        .deliver(
            "pull_request",
            pull_request("acme/api", 8, "opened", "MEMBER"),
        )
        .await;
    fixture.finish(loud).await;
    fixture.finish(quiet).await;
    let attempts = Arc::new(StdMutex::new(Vec::new()));
    let mut failing = MockCodeHost::new();
    let sink = Arc::clone(&attempts);
    failing
        .expect_comment_issue()
        .returning(move |_, installation, repository, number, _| {
            sink.lock()
                .unwrap()
                .push((installation, format!("{repository}#{number}")));
            Box::pin(async { Err(matos_common::CoreError::Invalid("github_down".into())) })
        });

    for _ in 0..5 {
        fixture.reply(&failing).await;
    }

    let mine: Vec<String> = attempts
        .lock()
        .unwrap()
        .iter()
        .filter(|(installation, _)| *installation == fixture.installation_id)
        .map(|(_, subject)| subject.clone())
        .collect();
    assert_eq!(mine, vec!["acme/api#7"; 3]);
    let (tries, error): (i16, Option<String>) = sqlx::query_as(
        "SELECT reply_attempts, reply_error FROM routine_runs WHERE routine_id = $1",
    )
    .bind(loud.0)
    .fetch_one(&fixture.pool)
    .await
    .unwrap();
    assert_eq!(tries, 3);
    assert!(error.unwrap().contains("github_down"));
}

/// Stands in for the worker's sweep: an agent runs only once FerrisKey holds
/// its client.
async fn activate_identity(pool: &PgPool, secrets: &SecretCipher, agent: &CrewAgent) {
    let now = chrono::Utc::now();
    let identity = AgentIdentity::pending(agent.organization_id, agent.id, now).activated(
        ProvisionedClient {
            client_uuid: "fk-test".into(),
            secret: SecretToken::new("agent-secret"),
        },
        now,
    );
    postgres::with_tx(pool, async |tx| {
        PgAgentIdentityRepository::new(&tx, Some(secrets))
            .upsert(&identity)
            .await
    })
    .await
    .unwrap();
}
