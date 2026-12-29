#![allow(clippy::unwrap_used)]

use axum::{Extension, Router};
use chrono::Utc;
use matos_auth::{AcceptedClients, Actor, FerrisKeyVerifier, Identity};
use matos_common::OrganizationId;
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug, domain::agent::SecretToken,
    infrastructure::postgres,
};
use matos_handlers::{AppState, Caller};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpListener;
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

struct Fixture {
    pool: PgPool,
    organization: Organization,
    base: String,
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

async fn fixture(actor: Option<&str>) -> Option<Fixture> {
    fixture_with_roles(actor, &["matos-admin"]).await
}

async fn fixture_with_roles(actor: Option<&str>, roles: &[&str]) -> Option<Fixture> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 3).await.unwrap();
    let organization = organization(&pool).await;
    let usecase = MatosUseCase::with_test_policies(pool.clone());
    let state = AppState {
        usecase: usecase.clone(),
        verifier: FerrisKeyVerifier::new(AcceptedClients::new(["matos-console"])),
        delegation: None,
    };
    let caller = Caller {
        identity: Identity {
            subject: "user-1".into(),
            issuer: organization.issuer_url.clone(),
            client_id: "matos-console".into(),
            username: None,
            email: None,
            display_name: None,
            actor: actor.map(|client_id| Actor {
                sub: "service-account".into(),
                client_id: Some(client_id.to_owned()),
                act: None,
            }),
            roles: roles.iter().map(|role| (*role).to_owned()).collect(),
            scopes: vec![],
            expires_at: None,
        },
        organization: organization.clone(),
        token: SecretToken::new("user-token"),
    };
    let app: Router = matos_handlers_team::router()
        .layer(Extension(caller))
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    Some(Fixture {
        pool,
        organization,
        base: format!("http://{address}"),
    })
}

impl Fixture {
    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut request = reqwest::Client::new().request(method, format!("{}{path}", self.base));
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.unwrap();
        let status = response.status();
        let body = response.json().await.unwrap_or(Value::Null);
        (status, body)
    }

    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        self.call(Method::POST, path, Some(body)).await
    }

    async fn patch(&self, path: &str, body: Value) -> (StatusCode, Value) {
        self.call(Method::PATCH, path, Some(body)).await
    }

    async fn get(&self, path: &str) -> (StatusCode, Value) {
        self.call(Method::GET, path, None).await
    }

    async fn put(&self, path: &str, body: Value) -> (StatusCode, Value) {
        self.call(Method::PUT, path, Some(body)).await
    }
}

fn specialized_slugs(list: &Value) -> Vec<&str> {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["generalist"] == false)
        .map(|item| item["slug"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn a_member_who_is_not_an_admin_reads_agents_and_cannot_create_one() {
    let Some(fixture) = fixture_with_roles(None, &[]).await else {
        return;
    };

    let (created, _) = fixture
        .post("/api/v1/team/agents", json!({"slug": "dev", "name": "Dev"}))
        .await;
    let (listed, list) = fixture.get("/api/v1/team/agents").await;

    assert_eq!(created, StatusCode::FORBIDDEN);
    assert_eq!(listed, StatusCode::OK);
    assert!(specialized_slugs(&list).is_empty());
}

#[tokio::test]
async fn an_agent_is_created_read_updated_and_archived() {
    let Some(fixture) = fixture(None).await else {
        return;
    };

    let (status, created) = fixture
        .post(
            "/api/v1/team/agents",
            json!({
                "slug": "dev",
                "name": " Dev ",
                "role": "Développeur",
                "model": "claude-sonnet",
                "hue": 210,
                "instructions": "Tu codes.",
                "connector_grants": ["github", "github", "odoo"],
                "repository_grants": ["acme/web", "Acme/Web"],
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["name"], "Dev");
    assert_eq!(created["slug"], "dev");
    assert_eq!(created["status"], "idle");
    assert_eq!(created["archived"], false);
    assert_eq!(created["reports_to"], Value::Null);
    assert_eq!(created["connector_grants"], json!(["github", "odoo"]));
    assert_eq!(created["repository_grants"], json!(["acme/web"]));
    assert_eq!(created["created_by"], "user-1");
    let path = format!("/api/v1/team/agents/{}", created["id"].as_str().unwrap());

    let (_, list) = fixture.get("/api/v1/team/agents").await;
    assert_eq!(specialized_slugs(&list), ["dev"]);
    let (status, detail) = fixture.get(&path).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["instructions"], "Tu codes.");
    assert_eq!(detail["hue"], 210);

    let (status, updated) = fixture
        .patch(
            &path,
            json!({"name": "Développeuse", "connector_grants": [], "hue": 30, "repository_grants": ["acme/api", "acme/web"]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(
        updated["repository_grants"],
        json!(["acme/api", "acme/web"])
    );
    assert_eq!(updated["name"], "Développeuse");
    assert_eq!(updated["connector_grants"], json!([]));
    assert_eq!(updated["role"], "Développeur");
    assert_eq!(updated["hue"], 30);

    let (status, archived) = fixture.patch(&path, json!({"archived": true})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(archived["archived"], true);
    let (_, active) = fixture.get("/api/v1/team/agents").await;
    assert!(specialized_slugs(&active).is_empty());
    let (_, only_archived) = fixture.get("/api/v1/team/agents?archived=true").await;
    assert_eq!(specialized_slugs(&only_archived), ["dev"]);
    let (status, _) = fixture.call(Method::DELETE, &path, None).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn an_agent_gets_its_own_identity_which_follows_its_archive() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let (status, created) = fixture
        .post(
            "/api/v1/team/agents",
            json!({"slug": "bernard", "name": "Bernard"}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = created["id"].as_str().unwrap();
    let path = format!("/api/v1/team/agents/{id}");
    let identity_path = format!("{path}/identity");

    let (status, identity) = fixture.get(&identity_path).await;
    assert_eq!(status, StatusCode::OK, "{identity}");
    assert_eq!(
        identity,
        json!({
            "client_id": format!("matos-agent-{id}"),
            "status": "pending",
            "failure": null,
            "synced": true,
        })
    );

    fixture.patch(&path, json!({"archived": true})).await;
    let (_, identity) = fixture.get(&identity_path).await;
    assert_eq!(identity["status"], "disabled");

    fixture.patch(&path, json!({"archived": false})).await;
    let (_, identity) = fixture.get(&identity_path).await;
    assert_eq!(identity["status"], "pending");

    let (status, _) = fixture
        .get(&format!("/api/v1/team/agents/{}/identity", Uuid::now_v7()))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_empty_model_is_accepted_on_create_and_clears_on_patch() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let (status, created) = fixture
        .post(
            "/api/v1/team/agents",
            json!({"slug": "dev", "name": "Dev", "model": ""}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["model"], "");
    let path = format!("/api/v1/team/agents/{}", created["id"].as_str().unwrap());

    let (status, set) = fixture
        .patch(&path, json!({"model": "claude-sonnet-5-5"}))
        .await;
    assert_eq!(status, StatusCode::OK, "{set}");
    assert_eq!(set["model"], "claude-sonnet-5-5");
    let (status, cleared) = fixture.patch(&path, json!({"model": ""})).await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert_eq!(cleared["model"], "");
}

#[tokio::test]
async fn the_reporting_line_is_set_cleared_and_never_loops() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let (_, boss) = fixture
        .post(
            "/api/v1/team/agents",
            json!({"slug": "boss", "name": "Boss"}),
        )
        .await;
    let (status, lead) = fixture
        .post(
            "/api/v1/team/agents",
            json!({"slug": "lead", "name": "Lead", "reports_to": boss["id"]}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{lead}");
    assert_eq!(lead["reports_to"], boss["id"]);
    let boss_path = format!("/api/v1/team/agents/{}", boss["id"].as_str().unwrap());
    let lead_path = format!("/api/v1/team/agents/{}", lead["id"].as_str().unwrap());

    let (status, _) = fixture
        .patch(&boss_path, json!({"reports_to": lead["id"]}))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = fixture
        .patch(&boss_path, json!({"reports_to": boss["id"]}))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = fixture
        .patch(&lead_path, json!({"reports_to": Uuid::now_v7()}))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, kept) = fixture.patch(&lead_path, json!({"role": "Lead"})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(kept["reports_to"], boss["id"]);
    let (status, cleared) = fixture.patch(&lead_path, json!({"reports_to": null})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cleared["reports_to"], Value::Null);
}

#[tokio::test]
async fn invalid_input_a_duplicate_slug_and_an_empty_patch_are_refused() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let (status, created) = fixture
        .post("/api/v1/team/agents", json!({"slug": "dev", "name": "Dev"}))
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let path = format!("/api/v1/team/agents/{}", created["id"].as_str().unwrap());

    let (status, _) = fixture
        .post(
            "/api/v1/team/agents",
            json!({"slug": "dev", "name": "Autre"}),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    for body in [
        json!({"slug": "Not Kebab", "name": "x"}),
        json!({"slug": "ok", "name": " "}),
        json!({"slug": "ok", "name": "x", "hue": 400}),
        json!({"slug": "ok", "name": "x", "connector_grants": ["a,b"]}),
        json!({"slug": "ok", "name": "x", "repository_grants": ["acme"]}),
        json!({"slug": "ok", "name": "x", "repository_grants": ["acme/web/x"]}),
    ] {
        let (status, _) = fixture.post("/api/v1/team/agents", body.clone()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
    let (status, _) = fixture.patch(&path, json!({})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let too_many: Vec<String> = (0..51).map(|i| format!("acme/r{i}")).collect();
    let (status, _) = fixture
        .patch(&path, json!({"repository_grants": too_many}))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, list) = fixture.get("/api/v1/team/agents").await;
    assert_eq!(specialized_slugs(&list), ["dev"]);
}

#[tokio::test]
async fn an_agent_of_another_organization_is_a_404_not_a_403() {
    let Some(mine) = fixture(None).await else {
        return;
    };
    let Some(theirs) = fixture(None).await else {
        return;
    };
    let (_, foreign) = theirs
        .post("/api/v1/team/agents", json!({"slug": "dev", "name": "Dev"}))
        .await;
    let path = format!("/api/v1/team/agents/{}", foreign["id"].as_str().unwrap());

    let (status, _) = mine.get(&path).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = mine.patch(&path, json!({"name": "Pris"})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = mine
        .post(
            "/api/v1/team/agents",
            json!({"slug": "mine", "name": "Mine", "reports_to": foreign["id"]}),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, list) = mine.get("/api/v1/team/agents").await;
    assert!(specialized_slugs(&list).is_empty());
    let (_, untouched) = theirs.get(&path).await;
    assert_eq!(untouched["name"], "Dev");
}

#[tokio::test]
async fn an_agent_caller_cannot_read_or_manage_the_registry() {
    let Some(fixture) = fixture(Some("matos-agent-writer")).await else {
        return;
    };

    let (status, _) = fixture.get("/api/v1/team/agents").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = fixture
        .post("/api/v1/team/agents", json!({"slug": "dev", "name": "Dev"}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM agents WHERE organization_id = $1")
        .bind(fixture.organization.id.0)
        .fetch_one(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(stored, 0);
}

#[tokio::test]
async fn every_change_is_a_revision_and_an_old_one_can_be_restored() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let (status, created) = fixture
        .post(
            "/api/v1/team/agents",
            json!({"slug": "dev", "name": "Dev", "role": "Développeur"}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["revision"], 1);
    assert_eq!(created["config"], json!({}));
    assert_eq!(created["skills"], json!([]));
    assert_eq!(created["paused"], false);
    let path = format!("/api/v1/team/agents/{}", created["id"].as_str().unwrap());

    let (status, configured) = fixture
        .patch(
            &path,
            json!({
                "config": {"effort": "Max", "turns": "12", "chrome": true},
                "skills": ["review", "review", "deploy"],
                "repository_grants": ["acme/web"],
                "paused": true,
                "change_summary": "effort de réflexion, tours max",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{configured}");
    assert_eq!(configured["revision"], 2);
    assert_eq!(configured["config"]["effort"], "Max");
    assert_eq!(configured["skills"], json!(["review", "deploy"]));
    assert_eq!(configured["repository_grants"], json!(["acme/web"]));
    assert_eq!(configured["paused"], true);

    let (status, renamed) = fixture.patch(&path, json!({"name": "Dév"})).await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(renamed["revision"], 3);
    let (_, detail) = fixture.get(&path).await;
    assert_eq!(detail["revision"], 3);
    assert_eq!(detail["config"]["chrome"], true);

    let (status, history) = fixture.get(&format!("{path}/revisions")).await;
    assert_eq!(status, StatusCode::OK, "{history}");
    let items = history["items"].as_array().unwrap();
    let numbers: Vec<i64> = items
        .iter()
        .map(|item| item["revision"].as_i64().unwrap())
        .collect();
    assert_eq!(numbers, [3, 2, 1]);
    assert_eq!(items[0]["changed"], "");
    assert_eq!(items[1]["changed"], "effort de réflexion, tours max");
    assert_eq!(items[2]["changed"], "Création");
    assert!(items.iter().all(|item| item["author"] == "user-1"));

    let (status, restored) = fixture
        .post(&format!("{path}/revisions/1/restore"), json!({}))
        .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(restored["revision"], 4);
    assert_eq!(restored["name"], "Dev");
    assert_eq!(restored["config"], json!({}));
    assert_eq!(restored["skills"], json!([]));
    assert_eq!(restored["repository_grants"], json!([]));
    assert_eq!(restored["paused"], false);
    assert_eq!(restored["role"], "Développeur");
    let (_, history) = fixture.get(&format!("{path}/revisions")).await;
    assert_eq!(history["items"][0]["revision"], 4);
    assert_eq!(
        history["items"][0]["changed"],
        "Restauration de la révision 1"
    );

    let (status, back) = fixture
        .post(&format!("{path}/revisions/2/restore"), json!({}))
        .await;
    assert_eq!(status, StatusCode::OK, "{back}");
    assert_eq!(back["revision"], 5);
    assert_eq!(back["name"], "Dev");
    assert_eq!(back["config"]["effort"], "Max");
    assert_eq!(back["paused"], true);

    let (status, _) = fixture
        .post(&format!("{path}/revisions/99/restore"), json!({}))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM agent_revisions WHERE organization_id = $1")
            .bind(fixture.organization.id.0)
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(stored, 5);
}

#[tokio::test]
async fn an_invalid_config_is_refused_and_records_nothing() {
    let Some(mine) = fixture(None).await else {
        return;
    };
    let (_, created) = mine
        .post("/api/v1/team/agents", json!({"slug": "dev", "name": "Dev"}))
        .await;
    let path = format!("/api/v1/team/agents/{}", created["id"].as_str().unwrap());
    for body in [
        json!({"config": [1, 2]}),
        json!({"config": "x"}),
        json!({"config": {"blob": "a".repeat(70_000)}}),
        json!({"skills": ["a,b"]}),
        json!({"name": "x", "change_summary": "a".repeat(2_001)}),
    ] {
        let (status, _) = mine.patch(&path, body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let (_, history) = mine.get(&format!("{path}/revisions")).await;
    assert_eq!(history["items"].as_array().unwrap().len(), 1);

    let Some(other) = fixture(None).await else {
        return;
    };
    let (status, _) = other.get(&format!("{path}/revisions")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = other
        .post(&format!("{path}/revisions/1/restore"), json!({}))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_agent_caller_cannot_read_or_restore_the_history() {
    let Some(fixture) = fixture(Some("matos-agent-writer")).await else {
        return;
    };
    let path = format!("/api/v1/team/agents/{}", Uuid::now_v7());
    let (status, _) = fixture.get(&format!("{path}/revisions")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = fixture
        .post(&format!("{path}/revisions/1/restore"), json!({}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

fn generalists(list: &Value) -> Vec<&Value> {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["generalist"] == true)
        .collect()
}

#[tokio::test]
async fn archiving_the_generalist_is_a_409_generalist_required() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let (_, list) = fixture.get("/api/v1/team/agents").await;
    let id = generalists(&list)[0]["id"].as_str().unwrap().to_owned();
    let path = format!("/api/v1/team/agents/{id}");

    let (status, refused) = fixture.patch(&path, json!({"archived": true})).await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "generalist_required");
    let archived: bool = sqlx::query_scalar("SELECT archived FROM agents WHERE id = $1")
        .bind(Uuid::parse_str(&id).unwrap())
        .fetch_one(&fixture.pool)
        .await
        .unwrap();
    assert!(!archived);
    let (status, paused) = fixture
        .patch(
            &path,
            json!({"paused": true, "instructions": "Tu réponds en anglais."}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(paused["paused"], true);
    assert_eq!(paused["generalist"], true);
}

#[tokio::test]
async fn the_agent_list_shows_one_generalist_however_often_it_is_read() {
    let Some(fixture) = fixture(None).await else {
        return;
    };

    let (status, first) = fixture.get("/api/v1/team/agents").await;
    let (_, second) = fixture.get("/api/v1/team/agents").await;

    assert_eq!(status, StatusCode::OK);
    let found = generalists(&first);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["name"], "Généraliste");
    assert_eq!(found[0]["slug"], "generaliste");
    assert_eq!(found[0]["repository_grants"], json!([]));
    assert_eq!(generalists(&second).len(), 1);
    assert_eq!(found[0]["id"], generalists(&second)[0]["id"]);
    let (_, archived) = fixture.get("/api/v1/team/agents?archived=true").await;
    assert!(generalists(&archived).is_empty());
}

fn template_slugs(list: &Value) -> Vec<&str> {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["slug"].as_str().unwrap())
        .collect()
}

const TEMPLATE_FIELDS: [&str; 8] = [
    "description",
    "hue",
    "instructions",
    "name",
    "role",
    "skills",
    "slug",
    "suggested_model",
];

#[tokio::test]
async fn a_member_reads_the_six_templates_which_carry_no_grant_or_secret() {
    let Some(fixture) = fixture_with_roles(None, &[]).await else {
        return;
    };

    let (status, list) = fixture.get("/api/v1/team/agent-templates").await;

    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(
        template_slugs(&list),
        [
            "audit-tests",
            "optimisation-memoire-rust",
            "devops",
            "securite",
            "relecture-pr",
            "documentation",
        ]
    );
    for template in list["items"].as_array().unwrap() {
        let mut fields: Vec<&str> = template
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        fields.sort_unstable();
        assert_eq!(fields, TEMPLATE_FIELDS, "{template}");
        assert!(!template["instructions"].as_str().unwrap().is_empty());
    }
}

#[tokio::test]
async fn an_agent_caller_cannot_read_the_templates() {
    let Some(fixture) = fixture(Some("matos-agent-writer")).await else {
        return;
    };

    let (status, _) = fixture.get("/api/v1/team/agent-templates").await;

    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_agent_created_from_a_template_has_no_repository_or_connector_grant() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let (_, list) = fixture.get("/api/v1/team/agent-templates").await;
    let template = &list["items"][0];

    let (status, created) = fixture
        .post(
            "/api/v1/team/agents",
            json!({
                "slug": template["slug"],
                "name": template["name"],
                "role": template["role"],
                "description": template["description"],
                "model": template["suggested_model"],
                "hue": template["hue"],
                "instructions": template["instructions"],
                "connector_grants": [],
            }),
        )
        .await;

    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["instructions"], template["instructions"]);
    assert_eq!(created["model"], template["suggested_model"]);
    assert_eq!(created["repository_grants"], json!([]));
    assert_eq!(created["connector_grants"], json!([]));
}

#[tokio::test]
async fn a_member_reads_and_replaces_the_memory_of_an_agent() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let (_, created) = fixture
        .post("/api/v1/team/agents", json!({"slug": "dev", "name": "Dev"}))
        .await;
    let path = format!(
        "/api/v1/team/agents/{}/memory",
        created["id"].as_str().unwrap()
    );

    let (status, empty) = fixture.get(&path).await;
    assert_eq!(status, StatusCode::OK, "{empty}");
    assert_eq!(
        empty,
        json!({"content": "", "updated_by": null, "updated_at": null})
    );

    let (status, saved) = fixture
        .put(&path, json!({"content": "# Notes\n- Tests : `make test`"}))
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["content"], "# Notes\n- Tests : `make test`");
    assert_eq!(saved["updated_by"], "user-1");
    assert!(saved["updated_at"].is_string());
    let (_, read) = fixture.get(&path).await;
    assert_eq!(read, saved);

    let (status, _) = fixture
        .put(&path, json!({"content": "a".repeat(8001)}))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = fixture
        .put(&path, json!({"content": "- jeton ghp_abcdef"}))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, unchanged) = fixture.get(&path).await;
    assert_eq!(unchanged, saved);

    let (status, _) = fixture
        .get(&format!("/api/v1/team/agents/{}/memory", Uuid::now_v7()))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_member_who_may_not_manage_agents_or_an_agent_cannot_edit_a_memory() {
    let Some(member) = fixture_with_roles(None, &[]).await else {
        return;
    };
    let Some(agent) = fixture(Some("matos-agent-writer")).await else {
        return;
    };
    let mut paths = Vec::new();
    for caller in [&member, &agent] {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO agents (id, organization_id, slug, name, created_by, created_at, updated_at)
             VALUES ($1, $2, 'dev', 'Dev', 'test', now(), now())",
        )
        .bind(id)
        .bind(caller.organization.id.0)
        .execute(&caller.pool)
        .await
        .unwrap();
        paths.push((id, format!("/api/v1/team/agents/{id}/memory")));
    }

    let (status, _) = member.get(&paths[0].1).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = member.put(&paths[0].1, json!({"content": "- a"})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = agent.put(&paths[1].1, json!({"content": "- a"})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM agent_memories WHERE agent_id = ANY($1)")
            .bind(vec![paths[0].0, paths[1].0])
            .fetch_one(&member.pool)
            .await
            .unwrap();
    assert_eq!(stored, 0);
}

async fn insert_skill(fixture: &Fixture, slug: &str, content: &str) {
    sqlx::query(
        "INSERT INTO skills (id, organization_id, slug, name, description, content, source, created_by, created_at, updated_at)
         VALUES ($1, $2, $3, $3, '', $4, 'manual', 'user-1', now(), now())",
    )
    .bind(Uuid::now_v7())
    .bind(fixture.organization.id.0)
    .bind(slug)
    .bind(content)
    .execute(&fixture.pool)
    .await
    .unwrap();
}

async fn skill_count(fixture: &Fixture) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM skills WHERE organization_id = $1")
        .bind(fixture.organization.id.0)
        .fetch_one(&fixture.pool)
        .await
        .unwrap()
}

async fn exported_agent(fixture: &Fixture) -> Value {
    insert_skill(fixture, "iam", "Repère le SSO.").await;
    let (_, created) = fixture
        .post(
            "/api/v1/team/agents",
            json!({
                "slug": "leads",
                "name": "Leads",
                "role": "Qualification",
                "model": "claude-haiku-5-5",
                "hue": 210,
                "instructions": "Tu tries.",
                "connector_grants": ["odoo"],
                "repository_grants": ["acme/web"],
            }),
        )
        .await;
    let path = format!("/api/v1/team/agents/{}", created["id"].as_str().unwrap());
    let (status, updated) = fixture
        .patch(
            &path,
            json!({
                "skills": ["iam"],
                "config": {
                    "providerKey": "01a2b3a4-4e2b-73e8-af40-5df419228c4a",
                    "webAccess": true,
                    "autonomy": "auto",
                },
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    let (status, file) = fixture.get(&format!("{path}/export")).await;
    assert_eq!(status, StatusCode::OK, "{file}");
    file
}

#[tokio::test]
async fn an_agent_travels_to_another_organization_with_its_skills() {
    let Some(source) = fixture(None).await else {
        return;
    };
    let Some(target) = fixture(None).await else {
        return;
    };

    let file = exported_agent(&source).await;
    assert_eq!(
        file,
        json!({
            "format": "matos.agent",
            "version": 1,
            "agent": {
                "slug": "leads",
                "name": "Leads",
                "role": "Qualification",
                "description": "",
                "model": "claude-haiku-5-5",
                "hue": 210,
                "instructions": "Tu tries.",
                "settings": {"autonomy": "auto", "webAccess": true},
            },
            "skills": [
                {"slug": "iam", "name": "iam", "description": "", "content": "Repère le SSO."},
            ],
            "connectors": ["odoo"],
            "repositories": ["acme/web"],
        })
    );

    let (status, imported) = target.post("/api/v1/team/agents/import", file).await;
    assert_eq!(status, StatusCode::CREATED, "{imported}");
    assert_eq!(imported["slug"], "leads");
    assert_eq!(imported["paused"], true);
    assert_eq!(imported["connector_grants"], json!([]));
    assert_eq!(imported["repository_grants"], json!([]));
    assert_eq!(imported["skills"], json!(["iam"]));
    assert_eq!(
        imported["config"],
        json!({"autonomy": "ask", "webAccess": true})
    );
    assert_eq!(skill_count(&target).await, 1);

    let path = format!("/api/v1/team/agents/{}", imported["id"].as_str().unwrap());
    let (_, identity) = target.get(&format!("{path}/identity")).await;
    assert_eq!(identity["status"], "pending");
    let (_, history) = target.get(&format!("{path}/revisions")).await;
    assert_eq!(history["items"][0]["changed"], "Import");
}

#[tokio::test]
async fn importing_beside_the_original_adds_a_copy_and_changes_nothing_else() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let file = exported_agent(&fixture).await;

    let (status, copy) = fixture.post("/api/v1/team/agents/import", file).await;

    assert_eq!(status, StatusCode::CREATED, "{copy}");
    assert_eq!(copy["slug"], "leads-2");
    assert_eq!(copy["name"], "Leads (2)");
    assert_eq!(skill_count(&fixture).await, 1);
    let (_, list) = fixture.get("/api/v1/team/agents").await;
    let original = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|agent| agent["slug"] == "leads")
        .unwrap();
    assert_eq!(original["connector_grants"], json!(["odoo"]));
    assert_eq!(original["paused"], false);
}

#[tokio::test]
async fn a_refused_import_leaves_no_skill_behind() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let file = |version: u32, hue: i16, skill: &str| {
        json!({
            "format": "matos.agent",
            "version": version,
            "agent": {"slug": "leads", "name": "Leads", "hue": hue},
            "skills": [
                {"slug": "iam", "name": "iam", "content": "Repère le SSO."},
                {"slug": skill, "name": "other"},
            ],
        })
    };

    for refused in [
        file(2, 0, "ok"),
        file(1, 900, "ok"),
        file(1, 0, "Not A Slug"),
        json!({"nodes": [], "connections": {}}),
    ] {
        let (status, body) = fixture.post("/api/v1/team/agents/import", refused).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }

    assert_eq!(skill_count(&fixture).await, 0);
    let (_, list) = fixture.get("/api/v1/team/agents").await;
    assert!(specialized_slugs(&list).is_empty());
}

#[tokio::test]
async fn a_file_over_two_megabytes_is_imported() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let skills: Vec<Value> = (0..30)
        .map(|n| json!({"slug": format!("s-{n}"), "name": "s", "content": "a".repeat(100_000)}))
        .collect();

    let (status, body) = fixture
        .post(
            "/api/v1/team/agents/import",
            json!({
                "format": "matos.agent",
                "version": 1,
                "agent": {"slug": "big", "name": "Big"},
                "skills": skills,
            }),
        )
        .await;

    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(skill_count(&fixture).await, 30);
}

#[tokio::test]
async fn a_member_exports_but_cannot_import_and_another_organization_exports_nothing() {
    let Some(admin) = fixture(None).await else {
        return;
    };
    let Some(member) = fixture_with_roles(None, &[]).await else {
        return;
    };
    let file = exported_agent(&admin).await;
    let (_, list) = admin.get("/api/v1/team/agents").await;
    let id = list["items"][0]["id"].as_str().unwrap();

    let (imported, _) = member.post("/api/v1/team/agents/import", file).await;
    let (elsewhere, _) = member
        .get(&format!("/api/v1/team/agents/{id}/export"))
        .await;
    let (_, own) = member.get("/api/v1/team/agents").await;
    let own = own["items"][0]["id"].as_str().unwrap();
    let (exported, _) = member
        .get(&format!("/api/v1/team/agents/{own}/export"))
        .await;

    assert_eq!(imported, StatusCode::FORBIDDEN);
    assert_eq!(elsewhere, StatusCode::NOT_FOUND);
    assert_eq!(exported, StatusCode::OK);
    assert_eq!(skill_count(&member).await, 0);
}
