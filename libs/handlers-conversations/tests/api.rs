#![allow(clippy::unwrap_used)]

use std::{
    collections::VecDeque,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

use axum::{Extension, Router};
use matos_auth::Identity;
use matos_common::{CoreError, OrganizationId, ProviderKeyId};
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug,
    domain::{
        agent::SecretToken,
        attachment::Upload,
        authorization::Subject,
        budget::{BudgetSettings, Limit, prices::PriceBook},
        card::service::CreateCard,
        conversation::{
            ProposedCard, ToolRecord,
            turn::{
                CaptainRuntime, LocalTools, TurnEnd, TurnEvent, TurnRequest, TurnSink, TurnState,
            },
        },
        delegation::{DelegatedToken, ports::TokenExchanger},
        document::{
            DocumentText, PdfDocument,
            ports::{DocumentReader, DocumentReaderFactory},
        },
        execution::{
            DraftPullRequest, PullRequestUrl, RepositoryIssue, RepositoryListing, RepositoryRef,
            ports::CodeHost,
        },
        integration::intervention::ToolAnswer,
        provider::{
            ModelAssignments, ModelRef, ProviderAccess, ProviderKind,
            ports::{CatalogModel, ModelCatalog},
            service::PutProvider,
        },
        transcription::{
            AudioClip, SpeakerTurn, TranscriptionText,
            ports::{Transcriber, TranscriberFactory},
        },
    },
    infrastructure::{
        attachment::{AttachmentStorage, MemoryAttachmentStore},
        crypto::SecretCipher,
        postgres,
    },
};
use matos_handlers::Caller;
use matos_handlers_conversations::{ConversationsState, router};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::{net::TcpListener, sync::Notify};
use uuid::Uuid;

const MEMBER_TOKEN: &str = "the-members-own-token-9f3a";

enum Act {
    Event(TurnEvent),
    Usage(u64, u64),
    Cost(i64),
    Wait,
    Fail(&'static str),
    Panic,
    Local(&'static str),
    ReadDocument(usize),
    UserMessageIsStored,
}

#[derive(Clone, Default)]
struct FakeRuntime {
    scripts: Arc<Mutex<VecDeque<Vec<Act>>>>,
    requests: Arc<Mutex<Vec<TurnRequest>>>,
    locals: Arc<Mutex<Vec<ToolAnswer>>>,
    stored_before_model: Arc<Mutex<Vec<bool>>>,
    entered: Arc<Notify>,
    gate: Arc<Notify>,
    pool: Option<PgPool>,
}

impl FakeRuntime {
    fn scripted(pool: &PgPool, scripts: Vec<Vec<Act>>) -> Self {
        Self {
            scripts: Arc::new(Mutex::new(scripts.into())),
            pool: Some(pool.clone()),
            ..Self::default()
        }
    }

    fn requests(&self) -> Vec<TurnRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl CaptainRuntime for FakeRuntime {
    async fn run_turn<L: LocalTools, S: TurnSink>(
        &self,
        request: &TurnRequest,
        local: &L,
        sink: &S,
        state: &mut TurnState,
    ) -> Result<TurnEnd, CoreError> {
        self.requests.lock().unwrap().push(request.clone());
        let script = self.scripts.lock().unwrap().pop_front().unwrap_or_default();
        let mut alive = true;
        for act in script {
            match act {
                Act::Event(event) => {
                    match &event {
                        TurnEvent::Delta(text) => state.text.push_str(text),
                        TurnEvent::ToolFinished {
                            name,
                            succeeded,
                            latency_ms,
                            summary,
                            ..
                        } => state.tool_calls.push(ToolRecord {
                            name: name.clone(),
                            arguments: "{}".into(),
                            succeeded: *succeeded,
                            latency_ms: *latency_ms,
                            summary: summary.clone(),
                        }),
                        TurnEvent::Card(card) => state.cards.push(card.clone()),
                        TurnEvent::ToolStarted { .. } => {}
                    }
                    alive = sink.emit(event).await && alive;
                }
                Act::Usage(input, output) => {
                    state.usage.input_tokens += input;
                    state.usage.output_tokens += output;
                }
                Act::Cost(micros) => state.cost_micros += micros,
                Act::Wait => {
                    self.entered.notify_one();
                    self.gate.notified().await;
                }
                Act::Fail(message) => return Err(CoreError::Internal(message.into())),
                Act::Panic => panic!("the runtime crashed"),
                Act::Local(name) => {
                    let result = local.call(name, &json!({})).await;
                    self.locals.lock().unwrap().push(result);
                }
                Act::ReadDocument(document) => {
                    let arguments = json!({ "document": document });
                    let answer = local.call("read_document", &arguments).await;
                    self.locals.lock().unwrap().push(answer);
                }
                Act::UserMessageIsStored => {
                    let pool = self.pool.as_ref().unwrap();
                    let last = request.history.last().unwrap().text.clone();
                    let stored: i64 = sqlx::query_scalar(
                        "SELECT count(*) FROM conversation_messages WHERE role = 'user' AND content->>'text' = $1",
                    )
                    .bind(last)
                    .fetch_one(pool)
                    .await
                    .unwrap();
                    self.stored_before_model.lock().unwrap().push(stored == 1);
                }
            }
        }
        Ok(if alive {
            TurnEnd::Completed
        } else {
            TurnEnd::Interrupted
        })
    }
}

#[derive(Clone, Default)]
struct FakeExchanger {
    seen: Arc<Mutex<Vec<(String, String)>>>,
    refuse: bool,
}

impl TokenExchanger for FakeExchanger {
    async fn for_agent(
        &self,
        _: &str,
        user_token: &SecretToken,
        agent_client_id: &str,
    ) -> Result<DelegatedToken, CoreError> {
        self.seen.lock().unwrap().push((
            "for_agent".into(),
            format!("{}|{agent_client_id}", user_token.expose()),
        ));
        if self.refuse {
            return Err(CoreError::Forbidden {
                reason: Some("access_denied".into()),
            });
        }
        Ok(DelegatedToken {
            token: SecretToken::new("hop-one"),
            expires_at: chrono_now(),
        })
    }

    async fn for_mcp(
        &self,
        _: &str,
        agent_token: &SecretToken,
        agent_client_id: &str,
    ) -> Result<DelegatedToken, CoreError> {
        self.seen.lock().unwrap().push((
            "for_mcp".into(),
            format!("{}|{agent_client_id}", agent_token.expose()),
        ));
        Ok(DelegatedToken {
            token: SecretToken::new("delegated-to-mcp"),
            expires_at: chrono_now(),
        })
    }
}

fn chrono_now() -> chrono::DateTime<chrono::Utc> {
    std::time::SystemTime::now().into()
}

struct FakeHost;

impl CodeHost for FakeHost {
    async fn repositories(
        &self,
        _: OrganizationId,
        installation_id: i64,
    ) -> Result<Vec<RepositoryRef>, CoreError> {
        assert!(installation_id > 0);
        Ok(vec![
            "acme/site".parse().unwrap(),
            "acme/api".parse().unwrap(),
        ])
    }

    async fn repository_listing(
        &self,
        _: OrganizationId,
        _: i64,
    ) -> Result<Vec<RepositoryListing>, CoreError> {
        Ok(Vec::new())
    }

    async fn open_issues(
        &self,
        _: OrganizationId,
        _: i64,
        _: &RepositoryRef,
    ) -> Result<Vec<RepositoryIssue>, CoreError> {
        Ok(Vec::new())
    }

    async fn branch_head(
        &self,
        _: OrganizationId,
        _: i64,
        _: &RepositoryRef,
        _: &str,
    ) -> Result<Option<String>, CoreError> {
        Err(CoreError::Internal("unused".into()))
    }

    async fn file_at(
        &self,
        _: OrganizationId,
        _: i64,
        _: &RepositoryRef,
        _: &str,
        _: &str,
    ) -> Result<Option<String>, CoreError> {
        Err(CoreError::Internal("unused".into()))
    }

    async fn open_draft_pr(
        &self,
        _: OrganizationId,
        _: i64,
        _: DraftPullRequest,
    ) -> Result<PullRequestUrl, CoreError> {
        Err(CoreError::Internal("unused".into()))
    }
}

#[derive(Clone, Default)]
struct FakeReaders {
    reads: Arc<Mutex<Vec<String>>>,
}

impl DocumentReaderFactory for FakeReaders {
    type Bound = Self;

    fn bind(&self, _: &ProviderAccess) -> Self {
        self.clone()
    }
}

impl DocumentReader for FakeReaders {
    async fn read(&self, _: &ModelRef, document: PdfDocument) -> Result<DocumentText, CoreError> {
        self.reads.lock().unwrap().push(document.file_name);
        Ok(DocumentText {
            text: "Total : 4 200 euros".into(),
            pages: 2,
        })
    }
}

impl TranscriberFactory for FakeReaders {
    type Bound = Self;

    fn bind(&self, _: &ProviderAccess) -> Self {
        self.clone()
    }
}

impl Transcriber for FakeReaders {
    async fn transcribe(
        &self,
        _: &ModelRef,
        audio: AudioClip,
    ) -> Result<TranscriptionText, CoreError> {
        self.reads.lock().unwrap().push(audio.file_name);
        Ok(TranscriptionText {
            text: "Bonjour. Salut.".into(),
            turns: [("a", "Bonjour."), ("b", "Salut.")]
                .map(|(speaker, text)| SpeakerTurn {
                    speaker: speaker.into(),
                    text: text.into(),
                })
                .into(),
        })
    }
}

static FILES: LazyLock<MemoryAttachmentStore> = LazyLock::new(MemoryAttachmentStore::default);

struct FakeCatalog;

impl ModelCatalog for FakeCatalog {
    async fn list_models(&self, access: &ProviderAccess) -> Result<Vec<CatalogModel>, CoreError> {
        Ok(vec![CatalogModel {
            provider: access.kind,
            id: "mistral-small".into(),
            display_name: "mistral-small".into(),
            chat: true,
            embeddings: true,
            transcription: false,
            ocr: false,
            image_input: false,
            pdf_input: false,
            context_window: None,
            input_price_per_mtok_micros: None,
            output_price_per_mtok_micros: None,
        }])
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
    Some(postgres::connect(&url, 6).await.unwrap())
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
        created_at: std::time::SystemTime::now().into(),
    }
}

fn caller_as(organization: &Organization, subject: &str, actor: Option<&str>) -> Caller {
    Caller {
        identity: Identity {
            subject: subject.into(),
            issuer: organization.issuer_url.clone(),
            client_id: "matos-console".into(),
            username: None,
            email: None,
            display_name: None,
            actor: actor.map(|client_id| matos_auth::Actor {
                sub: "agent".into(),
                client_id: Some(client_id.to_owned()),
                act: None,
            }),
            roles: vec!["matos-admin".into()],
            scopes: vec![],
            expires_at: None,
        },
        organization: organization.clone(),
        token: SecretToken::new(MEMBER_TOKEN),
    }
}

fn caller(organization: &Organization) -> Caller {
    caller_as(organization, "user-1", None)
}

fn usecase(pool: &PgPool) -> MatosUseCase {
    MatosUseCase::with_test_policies(pool.clone())
        .with_secrets_cipher(SecretCipher::new(&[9u8; 32]).unwrap())
        .with_attachments(AttachmentStorage::Memory(FILES.clone()), 1024 * 1024)
}

async fn configure_captain(pool: &PgPool, organization: &Organization) {
    let usecase = usecase(pool);
    let subject = caller(organization).subject();
    usecase
        .put_provider(PutProvider {
            subject: subject.clone(),
            kind: ProviderKind::Mistral,
            secret: SecretToken::new("mistral-secret-key"),
            base_url: None,
        })
        .await
        .unwrap();
    let mut assignments = ModelAssignments::defaults("mistral-small", "mistral-small");
    let chat = ModelRef {
        provider: ProviderKind::Mistral,
        model: "mistral-small".into(),
        key: None,
    };
    assignments.extractor = chat.clone();
    assignments.judge = chat.clone();
    assignments.writer = chat;
    assignments.embeddings.provider = ProviderKind::Mistral;
    usecase
        .put_model_assignments(subject, assignments, &FakeCatalog)
        .await
        .unwrap();
}

struct Server {
    base: String,
    runtime: FakeRuntime,
    exchanger: FakeExchanger,
    readers: FakeReaders,
}

async fn serve(
    pool: &PgPool,
    caller: Caller,
    runtime: FakeRuntime,
    exchanger: Option<FakeExchanger>,
) -> Server {
    serve_with_deadline(pool, caller, runtime, exchanger, Duration::from_secs(60)).await
}

async fn serve_with_deadline(
    pool: &PgPool,
    caller: Caller,
    runtime: FakeRuntime,
    exchanger: Option<FakeExchanger>,
    deadline: Duration,
) -> Server {
    let seen = exchanger.clone().unwrap_or_default();
    let readers = FakeReaders::default();
    let state = ConversationsState::new(
        usecase(pool),
        runtime.clone(),
        Arc::new(FakeHost),
        exchanger,
        PriceBook::default(),
        (readers.clone(), readers.clone()),
    )
    .with_deadline(deadline);
    let app: Router = router::<(), _, _, _, _>(state).layer(Extension(caller));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    Server {
        base: format!("http://{address}/api/v1/conversations"),
        runtime,
        exchanger: seen,
        readers,
    }
}

impl Server {
    async fn create(&self, message: &str) -> String {
        let response = reqwest::Client::new()
            .post(&self.base)
            .json(&json!({ "message": message }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 201);
        let body: Value = response.json().await.unwrap();
        body["id"].as_str().unwrap().to_owned()
    }

    async fn turn(&self, id: &str, body: Value) -> reqwest::Response {
        reqwest::Client::new()
            .post(format!("{}/{id}/messages", self.base))
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    async fn get(&self, id: &str) -> (u16, Value) {
        let response = reqwest::get(format!("{}/{id}", self.base)).await.unwrap();
        (
            response.status().as_u16(),
            response.json().await.unwrap_or(Value::Null),
        )
    }
}

fn events_of(body: &str) -> Vec<(String, Value)> {
    body.split("\n\n")
        .filter_map(|block| {
            let mut name = None;
            let mut data = None;
            for line in block.lines() {
                if let Some(value) = line.strip_prefix("event:") {
                    name = Some(value.trim().to_owned());
                } else if let Some(value) = line.strip_prefix("data:") {
                    data = serde_json::from_str::<Value>(value.trim()).ok();
                }
            }
            Some((name?, data?))
        })
        .collect()
}

async fn wait_for<F: AsyncFn() -> bool>(what: &str, check: F) {
    for _ in 0..100 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}");
}

fn delta(text: &str) -> Act {
    Act::Event(TurnEvent::Delta(text.into()))
}

#[tokio::test]
async fn a_turn_streams_delta_tool_card_then_done_in_order_and_is_stored() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let card = ProposedCard {
        card_id: Uuid::from_u128(5),
        title: "Ajouter un README".into(),
    };
    let runtime = FakeRuntime::scripted(
        &pool,
        vec![vec![
            Act::UserMessageIsStored,
            delta("Je regarde."),
            Act::Event(TurnEvent::ToolStarted {
                id: "t1".into(),
                name: "search_cards".into(),
                arguments: "{}".into(),
            }),
            Act::Event(TurnEvent::ToolFinished {
                id: "t1".into(),
                name: "search_cards".into(),
                succeeded: true,
                latency_ms: 12,
                summary: "aucune carte".into(),
            }),
            Act::Event(TurnEvent::Card(card.clone())),
            delta(" Voilà."),
            Act::Usage(120, 30),
        ]],
    );
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server
        .create(&format!("Ajoute un README pour Acme {}", Uuid::now_v7()))
        .await;

    let response = server.turn(&id, json!({})).await;

    assert_eq!(response.status(), 200);
    assert!(
        response.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let events = events_of(&response.text().await.unwrap());
    let names: Vec<_> = events.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["delta", "tool", "tool", "card", "delta", "done"]);
    assert_eq!(events[0].1["text"], "Je regarde.");
    assert_eq!(events[1].1["phase"], "start");
    assert_eq!(events[2].1["phase"], "end");
    assert_eq!(events[2].1["summary"], "aucune carte");
    assert_eq!(events[3].1["card_id"], card.card_id.to_string());
    assert_eq!(events[5].1["status"], "complete");
    assert_eq!(events[5].1["usage"]["input_tokens"], 120);
    assert_eq!(*server.runtime.stored_before_model.lock().unwrap(), [true]);

    let (status, stored) = server.get(&id).await;
    assert_eq!(status, 200);
    let messages = stored["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[1]["role"], "assistant");
    assert_eq!(messages[1]["status"], "complete");
    assert_eq!(messages[1]["text"], "Je regarde. Voilà.");
    assert_eq!(messages[1]["tool_calls"][0]["summary"], "aucune carte");
    assert_eq!(messages[1]["cards"][0]["title"], "Ajouter un README");
    assert_eq!(stored["conversation"]["input_tokens"], 120);
    assert_eq!(stored["conversation"]["model"], "mistral-small");
}

#[tokio::test]
async fn the_members_token_is_exchanged_and_never_reaches_the_runtime_or_the_database() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let runtime = FakeRuntime::scripted(&pool, vec![vec![delta("Ok.")]]);
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    server.turn(&id, json!({})).await.text().await.unwrap();

    assert_eq!(
        *server.exchanger.seen.lock().unwrap(),
        [
            (
                "for_agent".to_owned(),
                format!("{MEMBER_TOKEN}|matos-agent-captain")
            ),
            (
                "for_mcp".to_owned(),
                "hop-one|matos-agent-captain".to_owned()
            ),
        ]
    );
    let requests = server.runtime.requests();
    assert_eq!(requests[0].mcp_token.expose(), "delegated-to-mcp");
    assert_eq!(requests[0].limits.max_tool_calls, 20);
    assert_eq!(requests[0].limits.max_output_tokens, 16_000);
    assert!(!format!("{:?}", requests[0]).contains(MEMBER_TOKEN));
    let leaked: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM conversation_messages m JOIN conversations c ON c.id = m.conversation_id
                 WHERE c.organization_id = $1 AND (m.content::text LIKE '%' || $2 || '%' OR m.content::text LIKE '%delegated-to-mcp%'))
              + (SELECT count(*) FROM conversations WHERE organization_id = $1 AND (title LIKE '%' || $2 || '%' OR model::text LIKE '%' || $2 || '%'))",
    )
    .bind(organization.id.0)
    .bind(MEMBER_TOKEN)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(leaked, 0);
}

#[tokio::test]
async fn another_member_or_organization_gets_a_404_everywhere() {
    let Some(pool) = pool().await else { return };
    let organization_a = organization(&pool).await;
    let organization_b = organization(&pool).await;
    configure_captain(&pool, &organization_a).await;
    let owner = serve(
        &pool,
        caller(&organization_a),
        FakeRuntime::default(),
        Some(FakeExchanger::default()),
    )
    .await;
    let id = owner.create("Secret").await;

    for stranger in [
        caller_as(&organization_a, "user-2", None),
        caller_as(&organization_b, "user-1", None),
    ] {
        let server = serve(
            &pool,
            stranger,
            FakeRuntime::default(),
            Some(FakeExchanger::default()),
        )
        .await;
        assert_eq!(server.get(&id).await.0, 404);
        let patch = reqwest::Client::new()
            .patch(format!("{}/{id}", server.base))
            .json(&json!({ "title": "pris" }))
            .send()
            .await
            .unwrap();
        assert_eq!(patch.status(), 404);
        assert_eq!(
            server
                .turn(&id, json!({ "message": "salut" }))
                .await
                .status(),
            404
        );
        let listed: Value = reqwest::get(&server.base)
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(listed["conversations"].as_array().unwrap().is_empty());
        assert!(server.runtime.requests().is_empty());
    }
}

#[tokio::test]
async fn a_second_turn_while_the_first_runs_is_a_409_and_the_slot_frees_afterwards() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let runtime = FakeRuntime::scripted(
        &pool,
        vec![
            vec![delta("Début"), Act::Wait, delta(" fin")],
            vec![delta("Autre")],
        ],
    );
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    let first = server.turn(&id, json!({})).await;
    server.runtime.entered.notified().await;
    let second = server.turn(&id, json!({ "message": "Encore" })).await;

    assert_eq!(second.status(), 409);
    let refused: Value = second.json().await.unwrap();
    assert_eq!(refused["code"], "turn_in_progress");
    server.runtime.gate.notify_one();
    let events = events_of(&first.text().await.unwrap());
    assert_eq!(events.last().unwrap().0, "done");
    let third = server.turn(&id, json!({ "message": "Encore" })).await;
    assert_eq!(third.status(), 200);
    third.text().await.unwrap();
    let (_, stored) = server.get(&id).await;
    let roles: Vec<_> = stored["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["role"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(roles, ["user", "assistant", "user", "assistant"]);
}

#[tokio::test]
async fn a_client_that_leaves_mid_turn_leaves_an_interrupted_answer_and_frees_the_slot() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let runtime = FakeRuntime::scripted(
        &pool,
        vec![vec![
            delta("Je cher"),
            Act::Usage(50, 4),
            Act::Wait,
            delta("che la suite"),
        ]],
    );
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    let mut response = server.turn(&id, json!({})).await;
    let first = response.chunk().await.unwrap().unwrap();
    assert!(String::from_utf8_lossy(&first).contains("Je cher"));
    server.runtime.entered.notified().await;
    drop(response);
    tokio::time::sleep(Duration::from_millis(200)).await;
    server.runtime.gate.notify_one();

    let probe = id.clone();
    let base = server.base.clone();
    wait_for("the interrupted answer", async || {
        let stored: Value = reqwest::get(format!("{base}/{probe}"))
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        stored["messages"].as_array().is_some_and(|messages| {
            messages.iter().any(|m| {
                m["role"] == "assistant"
                    && m["status"] == "interrupted"
                    && m["text"] == "Je cherche la suite"
            })
        })
    })
    .await;
    let (_, stored) = server.get(&id).await;
    assert_eq!(stored["conversation"]["input_tokens"], 50);
    let again = server.turn(&id, json!({ "message": "Reprends" })).await;
    assert_eq!(again.status(), 200);
}

#[tokio::test]
async fn a_provider_failure_ends_with_an_error_event_and_a_failed_message_keeping_the_text() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let runtime = FakeRuntime::scripted(
        &pool,
        vec![vec![delta("Début"), Act::Fail("quota exceeded")]],
    );
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    let events = events_of(&server.turn(&id, json!({})).await.text().await.unwrap());

    let last = events.last().unwrap();
    assert_eq!(last.0, "error");
    assert_eq!(last.1["code"], "provider_error");
    assert!(
        last.1["message"]
            .as_str()
            .unwrap()
            .contains("quota exceeded")
    );
    let (_, stored) = server.get(&id).await;
    let answer = &stored["messages"][1];
    assert_eq!(
        (answer["status"].as_str(), answer["text"].as_str()),
        (Some("failed"), Some("Début"))
    );
}

#[tokio::test]
async fn an_agent_is_refused_and_the_denial_is_audited() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let server = serve(
        &pool,
        caller_as(&organization, "user-1", Some("matos-agent-captain")),
        FakeRuntime::default(),
        Some(FakeExchanger::default()),
    )
    .await;

    let created = reqwest::Client::new()
        .post(&server.base)
        .json(&json!({ "message": "Bonjour" }))
        .send()
        .await
        .unwrap();
    let turn = server
        .turn(&Uuid::now_v7().to_string(), json!({ "message": "x" }))
        .await;
    let listed = reqwest::get(&server.base).await.unwrap();

    assert_eq!(created.status(), 403);
    assert_eq!(turn.status(), 403);
    assert_eq!(listed.status(), 403);
    assert!(server.runtime.requests().is_empty());
    let denials: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM authorization_decisions WHERE organization_id = $1 AND actor = 'matos-agent-captain' AND NOT allowed AND action LIKE 'conversation.%'",
    )
    .bind(organization.id.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(denials >= 2, "{denials}");
}

#[tokio::test]
async fn without_a_captain_model_the_turn_is_a_409_and_the_message_is_not_stored() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let server = serve(
        &pool,
        caller(&organization),
        FakeRuntime::default(),
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    let response = server.turn(&id, json!({ "message": "Encore" })).await;

    assert_eq!(response.status(), 409);
    assert_eq!(
        response.json::<Value>().await.unwrap()["code"],
        "captain_not_configured"
    );
    let (_, stored) = server.get(&id).await;
    assert_eq!(stored["messages"].as_array().unwrap().len(), 1);
}

async fn captain_refusal(pool: &PgPool, secret: &str, key: Option<ProviderKeyId>) -> String {
    let organization = organization(pool).await;
    let subject = caller(&organization).subject();
    usecase(pool)
        .put_provider(PutProvider {
            subject,
            kind: ProviderKind::Anthropic,
            secret: SecretToken::new(secret),
            base_url: None,
        })
        .await
        .unwrap();
    let mut assignments = ModelAssignments::defaults("chat", "embed");
    assignments.captain = Some(ModelRef {
        provider: ProviderKind::Anthropic,
        model: "claude-sonnet-5-6".into(),
        key,
    });
    sqlx::query(
        "INSERT INTO model_assignments (organization_id, assignments, updated_by) VALUES ($1, $2, 'admin')",
    )
    .bind(organization.id.0)
    .bind(serde_json::to_value(&assignments).unwrap())
    .execute(pool)
    .await
    .unwrap();
    let server = serve(
        pool,
        caller(&organization),
        FakeRuntime::default(),
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    let response = server.turn(&id, json!({ "message": "Encore" })).await;

    assert_eq!(response.status(), 409);
    let body: Value = response.json().await.unwrap();
    body["code"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_captain_served_by_a_claude_code_token_only_is_a_409_that_asks_for_a_key() {
    let Some(pool) = pool().await else { return };

    let code = captain_refusal(&pool, "sk-ant-oat01-token-0000", None).await;

    assert_eq!(code, "captain_needs_api_key");
}

#[tokio::test]
async fn a_captain_whose_account_was_removed_is_a_409_even_with_another_account() {
    let Some(pool) = pool().await else { return };
    let removed = ProviderKeyId(Uuid::now_v7());

    let code = captain_refusal(&pool, "sk-ant-api03-other-0000", Some(removed)).await;

    assert_eq!(code, "captain_account_unusable");
}

#[tokio::test]
async fn without_exchange_credentials_the_captain_is_unavailable() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let server = serve(&pool, caller(&organization), FakeRuntime::default(), None).await;
    let id = server.create("Bonjour").await;

    let response = server.turn(&id, json!({})).await;

    assert_eq!(response.status(), 409);
    assert_eq!(
        response.json::<Value>().await.unwrap()["code"],
        "captain_unavailable"
    );
}

#[tokio::test]
async fn a_refused_exchange_frees_the_slot_and_nothing_is_streamed() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let refusing = FakeExchanger {
        refuse: true,
        ..FakeExchanger::default()
    };
    let server = serve(
        &pool,
        caller(&organization),
        FakeRuntime::default(),
        Some(refusing),
    )
    .await;
    let id = server.create("Bonjour").await;

    let first = server.turn(&id, json!({})).await;
    let second = server.turn(&id, json!({})).await;

    assert_eq!(first.status(), 409);
    assert_eq!(second.status(), 409);
    assert_eq!(
        second.json::<Value>().await.unwrap()["code"],
        "captain_unavailable"
    );
}

#[tokio::test]
async fn a_conversation_over_its_token_limit_asks_for_a_new_one() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let server = serve(
        &pool,
        caller(&organization),
        FakeRuntime::default(),
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;
    sqlx::query(
        "UPDATE conversations SET input_tokens = 399000, output_tokens = 1000 WHERE id = $1",
    )
    .bind(Uuid::parse_str(&id).unwrap())
    .execute(&pool)
    .await
    .unwrap();

    let response = server.turn(&id, json!({ "message": "Encore" })).await;

    assert_eq!(response.status(), 409);
    assert_eq!(
        response.json::<Value>().await.unwrap()["code"],
        "conversation_full"
    );
    assert_eq!(server.get(&id).await.1["conversation"]["full"], true);
}

#[tokio::test]
async fn the_repository_tool_reads_the_installation_as_the_captain_and_is_audited() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let runtime = FakeRuntime::scripted(
        &pool,
        vec![
            vec![Act::Local("list_repositories"), Act::Local("nope")],
            vec![Act::Local("list_repositories")],
        ],
    );
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    server.turn(&id, json!({})).await.text().await.unwrap();
    usecase(&pool)
        .connect_github(
            caller(&organization).subject(),
            i64::from(Uuid::now_v7().as_u128() as u32) + 1,
            "acme".into(),
        )
        .await
        .unwrap();
    server
        .turn(&id, json!({ "message": "Encore" }))
        .await
        .text()
        .await
        .unwrap();

    let locals = server.runtime.locals.lock().unwrap().clone();
    assert!(!locals[0].succeeded && locals[0].text.contains("github_not_connected"));
    assert!(!locals[1].succeeded && locals[1].text.contains("unknown tool"));
    assert!(locals[2].succeeded);
    assert_eq!(locals[2].text, "acme/site\nacme/api");
    let decisions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM authorization_decisions WHERE organization_id = $1 AND actor = 'matos-agent-captain' AND action = 'github.read' AND allowed",
    )
    .bind(organization.id.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(decisions, 2);
}

#[tokio::test]
async fn conversations_are_listed_renamed_and_archived() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let server = serve(
        &pool,
        caller(&organization),
        FakeRuntime::default(),
        Some(FakeExchanger::default()),
    )
    .await;
    let first = server.create("Premier fil").await;
    let second = server.create("Second fil").await;

    let listed: Value = reqwest::get(&server.base)
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let titles: Vec<_> = listed["conversations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["title"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(titles, ["Second fil", "Premier fil"]);

    let patch = |id: &str, body: Value| {
        let url = format!("{}/{id}", server.base);
        async move {
            reqwest::Client::new()
                .patch(url)
                .json(&body)
                .send()
                .await
                .unwrap()
        }
    };
    let renamed = patch(&first, json!({ "title": "README Acme" })).await;
    assert_eq!(renamed.status(), 200);
    assert_eq!(
        renamed.json::<Value>().await.unwrap()["title"],
        "README Acme"
    );
    assert_eq!(patch(&first, json!({ "title": " " })).await.status(), 422);
    assert_eq!(
        patch(&second, json!({ "archived": true })).await.status(),
        200
    );

    let listed: Value = reqwest::get(&server.base)
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(listed["conversations"].as_array().unwrap().len(), 1);
    let empty = reqwest::Client::new()
        .post(&server.base)
        .json(&json!({ "message": "  " }))
        .send()
        .await
        .unwrap();
    assert_eq!(empty.status(), 422);
}

#[tokio::test]
async fn a_runtime_that_panics_leaves_a_failed_message_and_frees_the_slot() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let runtime = FakeRuntime::scripted(&pool, vec![vec![Act::Panic], vec![delta("Ça marche.")]]);
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    let events = events_of(&server.turn(&id, json!({})).await.text().await.unwrap());

    assert_eq!(events.last().unwrap().0, "error");
    assert_eq!(events.last().unwrap().1["code"], "provider_error");
    let (_, stored) = server.get(&id).await;
    assert_eq!(stored["messages"][1]["status"], "failed");
    let again = server.turn(&id, json!({ "message": "Encore" })).await;
    assert_eq!(again.status(), 200);
    let events = events_of(&again.text().await.unwrap());
    assert_eq!(events.last().unwrap().0, "done");
}

#[tokio::test]
async fn a_turn_past_its_deadline_is_failed_with_its_partial_text_and_frees_the_slot() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let runtime = FakeRuntime::scripted(&pool, vec![vec![delta("Début"), Act::Wait]]);
    let server = serve_with_deadline(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
        Duration::from_millis(300),
    )
    .await;
    let id = server.create("Bonjour").await;

    let events = events_of(&server.turn(&id, json!({})).await.text().await.unwrap());

    assert_eq!(events.last().unwrap().0, "error");
    assert_eq!(events.last().unwrap().1["code"], "turn_timeout");
    let (_, stored) = server.get(&id).await;
    assert_eq!(stored["messages"][1]["status"], "failed");
    assert_eq!(stored["messages"][1]["text"], "Début");
    let slot: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT turn_started_at FROM conversations WHERE id = $1")
            .bind(Uuid::parse_str(&id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(slot, None);
}

#[tokio::test]
async fn a_tool_call_in_flight_at_disconnect_is_still_stored_with_its_card() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let card = ProposedCard {
        card_id: Uuid::from_u128(11),
        title: "Ajouter un README".into(),
    };
    let runtime = FakeRuntime::scripted(
        &pool,
        vec![vec![
            delta("Je propose."),
            Act::Wait,
            Act::Event(TurnEvent::ToolFinished {
                id: "t1".into(),
                name: "propose_card".into(),
                succeeded: true,
                latency_ms: 3,
                summary: "Ajouter un README".into(),
            }),
            Act::Event(TurnEvent::Card(card)),
        ]],
    );
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;
    let mut response = server.turn(&id, json!({})).await;
    response.chunk().await.unwrap();
    server.runtime.entered.notified().await;
    drop(response);
    tokio::time::sleep(Duration::from_millis(200)).await;
    server.runtime.gate.notify_one();

    let probe = id.clone();
    let base = server.base.clone();
    wait_for("the interrupted answer with its card", async || {
        let stored: Value = reqwest::get(format!("{base}/{probe}"))
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        stored["messages"][1]["cards"][0]["title"] == "Ajouter un README"
            && stored["messages"][1]["status"] == "interrupted"
    })
    .await;
}

async fn spend_the_organization_budget(pool: &PgPool, organization: &Organization) {
    usecase(pool)
        .save_budgets(
            Subject {
                id: "admin-1".into(),
                organization_id: organization.id,
                actor: None,
                is_admin: true,
            },
            BudgetSettings::new(Some(Limit::new(100, None).unwrap()), vec![]).unwrap(),
        )
        .await
        .unwrap();
    let transcript = Uuid::now_v7();
    let run = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO transcripts (id, organization_id, submitted_by, title, body, created_at) VALUES ($1, $2, 'user-1', 'Rétro', 'body', now())",
    )
    .bind(transcript)
    .bind(organization.id.0)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO runs (id, organization_id, transcript_id, initiated_by, status, pipeline, created_at, started_at) VALUES ($1, $2, $3, 'user-1', 'running', '{extract}', now(), now())",
    )
    .bind(run)
    .bind(organization.id.0)
    .bind(transcript)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO run_steps (id, run_id, organization_id, seq, kind, status, attempt, cost_micros, started_at) VALUES ($1, $2, $3, 1, 'extract', 'succeeded', 1, 2000000, now())",
    )
    .bind(Uuid::now_v7())
    .bind(run)
    .bind(organization.id.0)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn a_turn_over_the_organization_budget_ends_with_budget_spent_without_calling_the_model() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    spend_the_organization_budget(&pool, &organization).await;
    let runtime = FakeRuntime::scripted(&pool, vec![vec![delta("Bonjour")]]);
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    let events = events_of(&server.turn(&id, json!({})).await.text().await.unwrap());

    assert!(server.runtime.requests().is_empty());
    assert_eq!(events.len(), 1);
    let last = events.last().unwrap();
    assert_eq!(last.0, "error");
    assert_eq!(last.1["code"], "budget_spent");
    assert_eq!(
        last.1["message"],
        "the monthly budget of the organization is spent"
    );
    let (_, stored) = server.get(&id).await;
    let answer = &stored["messages"][1];
    assert_eq!(answer["status"], "failed");
    assert_eq!(stored["messages"][0]["role"], "user");
    let refused: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM budget_reservations WHERE conversation_id = $1::uuid AND status = 'refused'",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(refused, 1);
    let costs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM conversation_costs WHERE conversation_id = $1::uuid",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(costs, 0);
}

async fn budget_of_cents(pool: &PgPool, organization: &Organization, cents: i64) {
    usecase(pool)
        .save_budgets(
            Subject {
                id: "admin-1".into(),
                organization_id: organization.id,
                actor: None,
                is_admin: true,
            },
            BudgetSettings::new(Some(Limit::new(cents, None).unwrap()), vec![]).unwrap(),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn a_turn_under_the_budget_releases_its_reservation_and_records_its_cost() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    budget_of_cents(&pool, &organization, 100_000).await;
    let runtime = FakeRuntime::scripted(
        &pool,
        vec![vec![
            delta("Bonjour"),
            Act::Usage(120, 30),
            Act::Cost(4_500),
        ]],
    );
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    let events = events_of(&server.turn(&id, json!({})).await.text().await.unwrap());

    assert_eq!(events.last().unwrap().0, "done");
    let held: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM budget_reservations WHERE conversation_id = $1::uuid",
    )
    .bind(&id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(held, ["released"]);
    let costs: Vec<(String, i64, i64, i64)> = sqlx::query_as(
        "SELECT model, input_tokens, output_tokens, cost_micros FROM conversation_costs WHERE conversation_id = $1::uuid",
    )
    .bind(&id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(costs.len(), 1);
    assert_eq!(costs[0].1, 120);
    assert_eq!(costs[0].2, 30);
    assert_eq!(costs[0].3, 4_500);
    assert!(!costs[0].0.is_empty());
}

#[tokio::test]
async fn a_turn_that_called_no_model_records_no_cost_and_still_releases_its_reservation() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    budget_of_cents(&pool, &organization, 100_000).await;
    let runtime = FakeRuntime::scripted(&pool, vec![vec![Act::Fail("provider down")]]);
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    server.turn(&id, json!({})).await.text().await.unwrap();

    let held: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM budget_reservations WHERE conversation_id = $1::uuid",
    )
    .bind(&id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(held, ["released"]);
    let costs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM conversation_costs WHERE conversation_id = $1::uuid",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(costs, 0);
}

#[tokio::test]
async fn the_turn_after_one_that_spent_the_rest_of_the_budget_is_refused() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    budget_of_cents(&pool, &organization, 1).await;
    let runtime = FakeRuntime::scripted(
        &pool,
        vec![
            vec![delta("Un"), Act::Usage(100, 10), Act::Cost(12_000)],
            vec![delta("Deux")],
        ],
    );
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    let first = events_of(&server.turn(&id, json!({})).await.text().await.unwrap());
    let second = events_of(
        &server
            .turn(&id, json!({ "message": "Encore" }))
            .await
            .text()
            .await
            .unwrap(),
    );

    assert_eq!(first.last().unwrap().0, "done");
    assert_eq!(second.last().unwrap().1["code"], "budget_spent");
    assert_eq!(server.runtime.requests().len(), 1);
}

#[tokio::test]
async fn a_turn_under_the_organization_budget_runs_as_before() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    usecase(&pool)
        .save_budgets(
            Subject {
                id: "admin-1".into(),
                organization_id: organization.id,
                actor: None,
                is_admin: true,
            },
            BudgetSettings::new(Some(Limit::new(100_000, None).unwrap()), vec![]).unwrap(),
        )
        .await
        .unwrap();
    let runtime = FakeRuntime::scripted(&pool, vec![vec![delta("Bonjour")]]);
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    let events = events_of(&server.turn(&id, json!({})).await.text().await.unwrap());

    assert_eq!(server.runtime.requests().len(), 1);
    assert_eq!(events.last().unwrap().0, "done");
}

#[tokio::test]
async fn a_proposed_card_gets_the_repositories_the_member_chose_for_the_conversation() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let usecase = usecase(&pool);
    let member = caller(&organization).subject();
    let captain = Subject {
        actor: Some("matos-agent-captain".into()),
        ..member.clone()
    };
    let mut proposed = Vec::new();
    for title in ["Première", "Seconde"] {
        proposed.push(
            usecase
                .create_card_linked(
                    captain.clone(),
                    CreateCard {
                        title: title.into(),
                        description: String::new(),
                        provenance: None,
                        run_id: None,
                        attributes: Default::default(),
                    },
                    None,
                    None,
                )
                .await
                .unwrap(),
        );
    }
    let card_event = |index: usize| {
        Act::Event(TurnEvent::Card(ProposedCard {
            card_id: proposed[index].id.0,
            title: proposed[index].title.as_str().to_owned(),
        }))
    };
    let runtime = FakeRuntime::scripted(&pool, vec![vec![card_event(0)], vec![card_event(1)]]);
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let http = reqwest::Client::new();
    let created: Value = http
        .post(&server.base)
        .json(&json!({"message": "Ajoute un README", "repositories": ["acme/web", "acme/api"]}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap();

    server.turn(id, json!({})).await.text().await.unwrap();
    let changed = http
        .patch(format!("{}/{id}", server.base))
        .json(&json!({"repositories": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(changed.status(), 200);
    server
        .turn(id, json!({"message": "Une autre"}))
        .await
        .text()
        .await
        .unwrap();

    let mut repositories = Vec::new();
    for card in &proposed {
        let detail = usecase.card_detail(member.clone(), card.id).await.unwrap();
        repositories.push(detail.card.attributes.repositories.as_slice().to_vec());
    }
    assert_eq!(repositories[0], ["acme/web", "acme/api"]);
    assert!(repositories[1].is_empty());
    let requests = server.runtime.requests();
    assert_eq!(requests[0].repositories, ["acme/web", "acme/api"]);
    assert!(requests[1].repositories.is_empty());
    let (_, stored) = server.get(id).await;
    assert_eq!(stored["conversation"]["repositories"], json!([]));
}

#[tokio::test]
async fn an_invalid_repository_opens_no_conversation() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    let server = serve(&pool, caller(&organization), FakeRuntime::default(), None).await;
    let response = reqwest::Client::new()
        .post(&server.base)
        .json(&json!({"message": "Bonjour", "repositories": ["pas un depot"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 422);
}

async fn upload(pool: &PgPool, organization: &Organization, name: &str, bytes: &[u8]) -> Uuid {
    usecase(pool)
        .upload_attachment(
            caller(organization).subject(),
            Upload {
                name: name.into(),
                bytes: bytes.to_vec().into(),
            },
        )
        .await
        .unwrap()
        .id
        .0
}

async fn assign_reader(pool: &PgPool, organization: &Organization) {
    sqlx::query(
        r#"UPDATE model_assignments
           SET assignments = assignments || '{"reader": {"provider": "mistral", "model": "mistral-ocr-latest"}, "transcriber": {"provider": "mistral", "model": "voxtral-mini-latest"}}'
           WHERE organization_id = $1"#,
    )
    .bind(organization.id.0)
    .execute(pool)
    .await
    .unwrap();
}

async fn post(server: &Server, body: Value) -> reqwest::Response {
    reqwest::Client::new()
        .post(&server.base)
        .json(&body)
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn a_document_is_read_only_when_the_captain_asks_and_once_for_all() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    assign_reader(&pool, &organization).await;
    let file = upload(&pool, &organization, "devis.pdf", b"%PDF-1.7 devis").await;
    let runtime = FakeRuntime::scripted(
        &pool,
        vec![
            vec![delta("Je le garde.")],
            vec![Act::ReadDocument(1)],
            vec![Act::ReadDocument(1), Act::ReadDocument(2)],
        ],
    );
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let created = post(
        &server,
        json!({"message": "Je te mets le devis", "attachment_ids": [file]}),
    )
    .await;
    assert_eq!(created.status(), 201);
    let created: Value = created.json().await.unwrap();
    let id = created["id"].as_str().unwrap();

    server.turn(id, json!({})).await.text().await.unwrap();
    assert!(server.readers.reads.lock().unwrap().is_empty());
    for message in ["Combien ?", "Tu es sûr ?"] {
        let turn = server.turn(id, json!({ "message": message })).await;
        turn.text().await.unwrap();
    }

    assert_eq!(*server.readers.reads.lock().unwrap(), ["devis.pdf"]);
    let locals = server.runtime.locals.lock().unwrap().clone();
    assert!(locals[0].succeeded && locals[1].succeeded && !locals[2].succeeded);
    assert!(locals[0].text.contains("4 200 euros"));
    assert_eq!(locals[0].text, locals[1].text);
    assert_eq!(
        locals[0].summary,
        "devis.pdf, 2 page(s), partie 1/1, lu par mistral-ocr-latest"
    );
    let requests = server.runtime.requests();
    assert!(requests[2].history[0].text.contains("n° 1 : devis.pdf"));
    assert!(
        requests
            .iter()
            .all(|request| !request.history[0].text.contains("4 200"))
    );
    let (_, stored) = server.get(id).await;
    assert_eq!(stored["messages"][0]["text"], "Je te mets le devis");
    assert_eq!(stored["messages"][0]["attachments"][0]["name"], "devis.pdf");
    assert_eq!(stored["messages"][1]["attachments"], json!([]));
}

#[tokio::test]
async fn without_a_reader_the_captain_is_told_which_role_is_missing() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let file = upload(&pool, &organization, "devis.pdf", b"%PDF-1.7 devis").await;
    let runtime = FakeRuntime::scripted(&pool, vec![vec![Act::ReadDocument(1)]]);
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    server
        .turn(
            &id,
            json!({"message": "Résume ce devis", "attachment_ids": [file]}),
        )
        .await
        .text()
        .await
        .unwrap();

    let locals = server.runtime.locals.lock().unwrap().clone();
    assert!(!locals[0].succeeded && locals[0].text.contains("« Lecteur »"));
    assert_eq!(locals[0].summary, "devis.pdf : aucun Lecteur choisi");
    assert!(server.readers.reads.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_recording_is_transcribed_with_its_voices_apart_and_once_for_all() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let file = upload(&pool, &organization, "point.mp3", b"ID3 un point").await;
    let runtime = FakeRuntime::scripted(
        &pool,
        vec![
            vec![Act::ReadDocument(1)],
            vec![Act::ReadDocument(1), Act::ReadDocument(1)],
        ],
    );
    let server = serve(
        &pool,
        caller(&organization),
        runtime,
        Some(FakeExchanger::default()),
    )
    .await;
    let created = post(
        &server,
        json!({"message": "Résume ce point", "attachment_ids": [file]}),
    )
    .await;
    assert_eq!(created.status(), 201);
    let created: Value = created.json().await.unwrap();
    let id = created["id"].as_str().unwrap();

    server.turn(id, json!({})).await.text().await.unwrap();
    assign_reader(&pool, &organization).await;
    let turn = server.turn(id, json!({"message": "Et là ?"})).await;
    turn.text().await.unwrap();

    let locals = server.runtime.locals.lock().unwrap().clone();
    assert!(!locals[0].succeeded && locals[0].text.contains("« Transcripteur »"));
    assert_eq!(locals[0].summary, "point.mp3 : aucun Transcripteur choisi");
    assert!(
        locals[1]
            .text
            .contains("Voix 1 : Bonjour.\nVoix 2 : Salut.")
    );
    assert_eq!(
        locals[1].summary,
        "point.mp3, 2 voix, partie 1/1, transcrit par voxtral-mini-latest"
    );
    assert_eq!(locals[1], locals[2]);
    assert_eq!(*server.readers.reads.lock().unwrap(), ["point.mp3"]);
}

#[tokio::test]
async fn files_need_a_message_and_must_be_readable() {
    let Some(pool) = pool().await else { return };
    let organization = organization(&pool).await;
    configure_captain(&pool, &organization).await;
    let pdf = upload(&pool, &organization, "devis.pdf", b"%PDF-1.7 devis").await;
    let image = upload(&pool, &organization, "a.png", b"\x89PNG\r\n\x1a\n0000").await;
    let server = serve(
        &pool,
        caller(&organization),
        FakeRuntime::default(),
        Some(FakeExchanger::default()),
    )
    .await;
    let id = server.create("Bonjour").await;

    let silent = server.turn(&id, json!({"attachment_ids": [pdf]})).await;
    let drawn = server
        .turn(&id, json!({"message": "Vois", "attachment_ids": [image]}))
        .await;
    let opened = post(
        &server,
        json!({"message": "Vois", "attachment_ids": [image]}),
    )
    .await;

    assert_eq!(silent.status(), 422);
    assert_eq!(drawn.status(), 422);
    assert_eq!(opened.status(), 422);
    let (_, stored) = server.get(&id).await;
    assert_eq!(stored["messages"].as_array().unwrap().len(), 1);
}
