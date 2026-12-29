#![allow(clippy::unwrap_used)]

use matos_common::{CoreError, OrganizationId};
use matos_core::{
    MatosUseCase,
    domain::{api_token::service::CreateApiToken, authorization::Subject},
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
    let pool = postgres::connect(&database_url()?, 3).await.unwrap();
    let usecase = MatosUseCase::with_test_policies(pool.clone());
    Some((pool, usecase))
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

fn member(organization_id: OrganizationId, id: &str, is_admin: bool) -> Subject {
    Subject {
        id: id.into(),
        organization_id,
        actor: None,
        is_admin,
    }
}

fn read_only(name: &str) -> CreateApiToken {
    CreateApiToken {
        name: name.into(),
        scopes: vec!["matos:read".into()],
        expires_in: Some(3600),
    }
}

#[tokio::test]
async fn a_created_token_authenticates_until_revoked() {
    let Some((pool, usecase)) = setup().await else {
        return;
    };
    let organization_id = organization(&pool).await;
    let alice = member(organization_id, "alice", false);

    let issued = usecase
        .create_api_token(alice.clone(), read_only("github-actions"))
        .await
        .unwrap();
    let stored: String = sqlx::query_scalar("SELECT token_hash FROM api_tokens WHERE id = $1")
        .bind(issued.token.id.0)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, issued.token.token_hash.as_str());
    assert_ne!(stored, issued.secret.expose());

    let (token, organization) = usecase
        .authenticate_api_token(issued.secret.expose())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(token.member_subject, "alice");
    assert_eq!(organization.id, organization_id);

    usecase
        .revoke_api_token(alice.clone(), issued.token.id)
        .await
        .unwrap();
    assert!(
        usecase
            .authenticate_api_token(issued.secret.expose())
            .await
            .unwrap()
            .is_none()
    );
    assert!(usecase.list_api_tokens(alice).await.unwrap().is_empty());
}

#[tokio::test]
async fn an_unknown_or_expired_secret_does_not_authenticate() {
    let Some((pool, usecase)) = setup().await else {
        return;
    };
    let organization_id = organization(&pool).await;
    let issued = usecase
        .create_api_token(member(organization_id, "alice", false), read_only("ci"))
        .await
        .unwrap();
    sqlx::query(
        "UPDATE api_tokens SET created_at = now() - interval '2 hours', expires_at = now() - interval '1 hour' WHERE id = $1",
    )
    .bind(issued.token.id.0)
    .execute(&pool)
    .await
    .unwrap();

    assert!(
        usecase
            .authenticate_api_token(issued.secret.expose())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        usecase
            .authenticate_api_token("mat_doesnotexist")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn members_see_their_own_tokens_and_admins_all_of_the_organization() {
    let Some((pool, usecase)) = setup().await else {
        return;
    };
    let organization_id = organization(&pool).await;
    let other_organization = organization(&pool).await;
    let alice = member(organization_id, "alice", false);
    let bob = member(organization_id, "bob", false);
    let admin = member(organization_id, "root", true);

    let alices = usecase
        .create_api_token(alice.clone(), read_only("alice-ci"))
        .await
        .unwrap();
    usecase
        .create_api_token(bob.clone(), read_only("bob-ci"))
        .await
        .unwrap();
    usecase
        .create_api_token(
            member(other_organization, "alice", true),
            read_only("elsewhere"),
        )
        .await
        .unwrap();

    let names = |tokens: Vec<matos_core::domain::api_token::ApiToken>| {
        let mut names: Vec<String> = tokens
            .into_iter()
            .map(|token| token.name.as_str().to_owned())
            .collect();
        names.sort();
        names
    };
    assert_eq!(
        names(usecase.list_api_tokens(alice).await.unwrap()),
        ["alice-ci"]
    );
    assert_eq!(
        names(usecase.list_api_tokens(admin.clone()).await.unwrap()),
        ["alice-ci", "bob-ci"]
    );

    let error = usecase
        .revoke_api_token(bob, alices.token.id)
        .await
        .unwrap_err();
    assert!(matches!(error, CoreError::NotFound));
    let error = usecase
        .revoke_api_token(member(other_organization, "root", true), alices.token.id)
        .await
        .unwrap_err();
    assert!(matches!(error, CoreError::NotFound));
    usecase
        .revoke_api_token(admin, alices.token.id)
        .await
        .unwrap();
}
