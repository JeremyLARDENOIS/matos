#![allow(clippy::unwrap_used)]

use std::str::FromStr;

use chrono::Utc;
use matos_common::{OrganizationId, RunId};
use matos_core::{
    MatosUseCase,
    domain::{
        budget::ReservationStatus,
        execution::{ExecutionMode, TaskGrant},
        github_user::GitIdentity,
        provider::ProviderKind,
    },
};
use sqlx::{
    Connection, PgConnection, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use uuid::Uuid;

const ROLE_SQL: &str = include_str!("../../../deploy/postgres/egress-proxy-role.sql");
const ROLE: &str = "matos_egress_proxy";
const PASSWORD: &str = "proxy-role-test";

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

fn random_hash() -> [u8; 32] {
    let mut hash = [0u8; 32];
    hash[..16].copy_from_slice(Uuid::now_v7().as_bytes());
    hash[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    hash
}

async fn as_proxy(url: &str) -> PgPool {
    let mut owner = PgConnection::connect(url).await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(hashtext($1))")
        .bind(ROLE)
        .execute(&mut owner)
        .await
        .unwrap();
    sqlx::raw_sql(ROLE_SQL).execute(&mut owner).await.unwrap();
    sqlx::query(&format!("ALTER ROLE {ROLE} PASSWORD '{PASSWORD}'"))
        .execute(&mut owner)
        .await
        .unwrap();
    owner.close().await.unwrap();
    let options = PgConnectOptions::from_str(url)
        .unwrap()
        .username(ROLE)
        .password(PASSWORD);
    PgPoolOptions::new()
        .max_connections(2)
        .connect_with(options)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_proxy_role_reads_what_the_proxy_reads_and_writes_nothing() {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return;
    };
    let pool = as_proxy(&url).await;
    let usecase = MatosUseCase::with_test_policies(pool.clone());
    let organization = OrganizationId(Uuid::now_v7());

    assert_eq!(usecase.find_task_grant(random_hash()).await.unwrap(), None);
    assert!(
        usecase
            .provider_access(organization, ProviderKind::Anthropic)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        usecase
            .user_credentials_of(organization, "user-1")
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        usecase
            .executor_keys(organization, Some("user-1"), &[], ProviderKind::Anthropic)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        usecase
            .github_installation_for(organization)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        usecase
            .github_app_for(organization)
            .await
            .unwrap()
            .is_none()
    );

    assert!(
        usecase
            .member_git_access_token(organization, "user-1")
            .await
            .unwrap()
            .is_none()
    );

    let grant = TaskGrant {
        run_id: RunId::new(),
        organization_id: organization,
        repository: "acme/web".parse().unwrap(),
        branch: "matos/x".into(),
        model: "claude-sonnet-5-5".into(),
        mode: ExecutionMode::Change,
        companions: Vec::new(),
        writable_repositories: Vec::new(),
        attachment_paths: Vec::new(),
        initiated_by: None,
        provider_keys: Vec::new(),
        git_identity: GitIdentity::App,
        expires_at: Utc::now() + chrono::Duration::minutes(1),
        revoked_at: None,
    };
    assert!(
        usecase
            .create_task_grant(grant.run_id, random_hash(), grant)
            .await
            .is_err()
    );
    assert!(usecase.revoke_task_grants(RunId::new()).await.is_err());
    for statement in [
        "INSERT INTO authorization_decisions (id, organization_id, subject, action, resource_kind, allowed) VALUES (gen_random_uuid(), gen_random_uuid(), 's', 'a', 'k', true)",
        "DELETE FROM github_installations",
        "DELETE FROM github_apps",
        "DELETE FROM github_user_connections",
        "DELETE FROM github_personal_tokens",
        "UPDATE github_personal_tokens SET active = FALSE",
        "SELECT count(*) FROM runs",
        "UPDATE provider_credentials SET enabled = FALSE",
        "UPDATE user_provider_credentials SET enabled = FALSE",
        "UPDATE run_steps SET cost_micros = 0",
        "SELECT cost_micros FROM run_steps",
    ] {
        assert!(
            sqlx::query(statement).execute(&pool).await.is_err(),
            "{statement}"
        );
    }
}

#[tokio::test]
async fn spec_116_the_proxy_role_pauses_keys_and_records_the_executor_key_only() {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return;
    };
    let proxy = as_proxy(&url).await;
    for statement in [
        "UPDATE provider_credentials SET cooldown_until = now() WHERE id = gen_random_uuid()",
        "UPDATE user_provider_credentials SET cooldown_until = now() WHERE id = gen_random_uuid()",
        "UPDATE run_steps SET provider_key_id = gen_random_uuid() WHERE organization_id = gen_random_uuid() AND run_id = gen_random_uuid() AND kind = 'execute'",
    ] {
        assert!(
            sqlx::query(statement).execute(&proxy).await.is_ok(),
            "{statement}"
        );
    }
}

#[tokio::test]
async fn spec_budget_9_the_proxy_role_reserves_budget_without_reading_budgets() {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return;
    };
    let owner = PgPool::connect(&url).await.unwrap();
    let proxy = as_proxy(&url).await;
    let organization = OrganizationId(Uuid::now_v7());
    let transcript = Uuid::now_v7();
    let run = RunId::new();
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(organization.0)
    .bind(format!("test-{}", organization.0.simple()))
    .bind(format!("http://idp.test/realms/{}", organization.0))
    .execute(&owner)
    .await
    .unwrap();
    sqlx::query("INSERT INTO transcripts (id, organization_id, submitted_by, title, body, created_at) VALUES ($1, $2, 'u', 't', 'b', now())")
        .bind(transcript)
        .bind(organization.0)
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query("INSERT INTO runs (id, organization_id, transcript_id, initiated_by, status, pipeline, created_at) VALUES ($1, $2, $3, 'u', 'running', '{extract}', now())")
        .bind(run.0)
        .bind(organization.0)
        .bind(transcript)
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query("INSERT INTO budgets (id, organization_id, monthly_limit_cents, updated_by, updated_at) VALUES ($1, $2, 100, 'admin', now())")
        .bind(Uuid::now_v7())
        .bind(organization.0)
        .execute(&owner)
        .await
        .unwrap();

    assert!(
        sqlx::query("SELECT monthly_limit_cents FROM budgets")
            .execute(&proxy)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("SELECT extra_cents FROM budget_overrides")
            .execute(&proxy)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("SELECT estimate_micros FROM budget_reservations")
            .execute(&proxy)
            .await
            .is_err()
    );
    let usecase = MatosUseCase::with_test_policies(proxy.clone());
    assert_eq!(
        usecase
            .reserve_for_run(run, organization, 600_000)
            .await
            .unwrap(),
        ReservationStatus::Reserved
    );
    assert_eq!(
        usecase
            .reserve_for_run(run, organization, 600_000)
            .await
            .unwrap(),
        ReservationStatus::Refused
    );
    let privileges: (bool, bool, bool, bool, bool) = sqlx::query_as(
        "SELECT has_table_privilege($1, 'budget_reservations', 'INSERT'), has_table_privilege($1, 'budget_reservations', 'UPDATE'), has_any_column_privilege($1, 'budget_reservations', 'INSERT'), has_any_column_privilege($1, 'budget_reservations', 'UPDATE'), has_table_privilege($1, 'budget_reservations', 'DELETE')",
    )
    .bind(ROLE)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(privileges, (false, false, true, true, false));
}

#[tokio::test]
async fn spec_117_the_proxy_role_settles_a_reservation_and_reads_prices_and_nothing_more() {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return;
    };
    let owner = PgPool::connect(&url).await.unwrap();
    let proxy = as_proxy(&url).await;
    let organization = OrganizationId(Uuid::now_v7());
    let transcript = Uuid::now_v7();
    let run = RunId::new();
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(organization.0)
    .bind(format!("test-{}", organization.0.simple()))
    .bind(format!("http://idp.test/realms/{}", organization.0))
    .execute(&owner)
    .await
    .unwrap();
    sqlx::query("INSERT INTO transcripts (id, organization_id, submitted_by, title, body, created_at) VALUES ($1, $2, 'u', 't', 'b', now())")
        .bind(transcript)
        .bind(organization.0)
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query("INSERT INTO runs (id, organization_id, transcript_id, initiated_by, status, pipeline, created_at) VALUES ($1, $2, $3, 'u', 'running', '{extract}', now())")
        .bind(run.0)
        .bind(organization.0)
        .bind(transcript)
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query("INSERT INTO model_prices (organization_id, provider, model, input_per_mtok_micros, output_per_mtok_micros, updated_by, updated_at) VALUES ($1, 'anthropic', 'm', 1, 2, 'admin', now())")
        .bind(organization.0)
        .execute(&owner)
        .await
        .unwrap();
    let usecase = MatosUseCase::with_test_policies(proxy.clone());
    let held = usecase
        .hold_for_run(run, organization, 600_000)
        .await
        .unwrap();

    assert!(usecase.settle_reservation(held.id, 100_000).await.unwrap());
    assert!(!usecase.settle_reservation(held.id, 1).await.unwrap());
    let priced = usecase.stored_model_prices(organization).await.unwrap();
    assert_eq!(priced.len(), 1);
    assert_eq!(priced[0].1, "m");
    assert_eq!(priced[0].2.output_per_million_micros, 2);

    for statement in [
        "UPDATE budget_reservations SET estimate_micros = 0",
        "UPDATE budget_reservations SET status = 'released'",
        "UPDATE budget_reservations SET member_subject = 'x'",
        "SELECT member_subject FROM budget_reservations",
        "SELECT estimate_micros FROM budget_reservations",
        "SELECT updated_by FROM model_prices",
        "UPDATE model_prices SET input_per_mtok_micros = 0",
        "INSERT INTO model_prices (organization_id, provider, model, input_per_mtok_micros, output_per_mtok_micros, updated_by, updated_at) VALUES (gen_random_uuid(), 'anthropic', 'x', 1, 1, 'a', now())",
        "DELETE FROM model_prices",
        "SELECT member_subject FROM budgets",
    ] {
        assert!(
            sqlx::query(statement).execute(&proxy).await.is_err(),
            "{statement}"
        );
    }
}
