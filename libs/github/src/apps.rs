use std::{collections::HashMap, fmt, time::Duration};

use chrono::{DateTime, NaiveDateTime, Utc};
use matos_common::{CoreError, OrganizationId};
use matos_core::{
    MatosUseCase,
    domain::{
        agent::SecretToken,
        execution::{
            DraftPullRequest, GithubAppCredentials, PullRequestUrl, RepositoryIssue,
            RepositoryListing, RepositoryRef,
            issue_context::{ISSUES_PERMISSION_MISSING, IssueThreads},
            ports::CodeHost,
        },
        github_user::{
            GithubUser, PersonalTokenCheck, UserTokens,
            ports::{GithubUserOAuth, PersonalTokenValidator},
        },
        review_relaunch::{
            FailingCheck, ReviewComment, SubmittedReview, ports::PullRequestFeedbackSource,
            trigger::PullHead,
        },
    },
};
use reqwest::header::{ACCEPT, AUTHORIZATION, USER_AGENT};
use serde::Deserialize;
use tokio::{sync::Mutex, time::Instant};

use crate::{
    GithubApp, GithubBases, GithubClient, GithubError,
    client::{AGENT, API_VERSION},
};

const CACHE_TTL: Duration = Duration::from_secs(5 * 60);
const TOKEN_EXPIRATION_HEADER: &str = "github-authentication-token-expiration";
const APP_MISSING: &str = "application GitHub absente";

#[derive(Deserialize)]
struct ConversionBody {
    id: i64,
    slug: String,
    client_id: String,
    client_secret: String,
    pem: String,
    webhook_secret: Option<String>,
    html_url: String,
    owner: ConversionOwner,
}

#[derive(Deserialize)]
struct ConversionOwner {
    login: String,
    #[serde(rename = "type")]
    kind: String,
}

pub struct ManifestConversion {
    pub app_id: i64,
    pub slug: String,
    pub client_id: String,
    pub client_secret: SecretToken,
    pub private_key_pem: SecretToken,
    pub webhook_secret: SecretToken,
    pub html_url: String,
    pub owner_login: String,
    pub owner_type: String,
}

impl fmt::Debug for ManifestConversion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ManifestConversion")
            .field("app_id", &self.app_id)
            .field("slug", &self.slug)
            .field("client_id", &self.client_id)
            .field("html_url", &self.html_url)
            .field("owner_login", &self.owner_login)
            .field("owner_type", &self.owner_type)
            .finish_non_exhaustive()
    }
}

impl ManifestConversion {
    pub fn into_credentials(
        self,
        organization_id: OrganizationId,
        created_by: String,
    ) -> GithubAppCredentials {
        GithubAppCredentials {
            organization_id,
            app_id: self.app_id,
            slug: self.slug,
            client_id: self.client_id,
            client_secret: self.client_secret,
            private_key_pem: self.private_key_pem,
            webhook_secret: self.webhook_secret,
            html_url: self.html_url,
            owner_login: self.owner_login,
            owner_type: self.owner_type,
            created_by,
            created_at: chrono::Utc::now(),
        }
    }
}

#[derive(Deserialize)]
struct UserBody {
    id: i64,
    login: String,
}

fn parse_token_expiration(value: &str) -> Option<DateTime<Utc>> {
    let value = value.trim();
    match value.strip_suffix(" UTC") {
        Some(naive) => NaiveDateTime::parse_from_str(naive, "%Y-%m-%d %H:%M:%S")
            .ok()
            .map(|naive| naive.and_utc()),
        None => DateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S %z")
            .ok()
            .map(|parsed| parsed.with_timezone(&Utc)),
    }
}

struct Cached {
    app_id: i64,
    client: GithubClient,
    checked_at: Instant,
}

pub struct GithubApps {
    usecase: MatosUseCase,
    bases: GithubBases,
    http: reqwest::Client,
    ttl: Duration,
    cache: Mutex<HashMap<OrganizationId, Cached>>,
}

impl GithubApps {
    pub fn new(usecase: MatosUseCase, bases: GithubBases) -> Result<Self, GithubError> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(GithubError::transport)?;
        Ok(Self {
            usecase,
            bases,
            http,
            ttl: CACHE_TTL,
            cache: Mutex::new(HashMap::new()),
        })
    }

    pub fn with_ttl(mut self, ttl: Duration) -> Self {
        self.ttl = ttl;
        self
    }

    pub fn bases(&self) -> &GithubBases {
        &self.bases
    }

    pub async fn client(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Option<GithubClient>, CoreError> {
        if let Some(cached) = self.cache.lock().await.get(&organization_id)
            && cached.checked_at.elapsed() < self.ttl
        {
            return Ok(Some(cached.client.clone()));
        }
        let Some(credentials) = self.usecase.github_app_for(organization_id).await? else {
            self.cache.lock().await.remove(&organization_id);
            return Ok(None);
        };
        let mut cache = self.cache.lock().await;
        if let Some(cached) = cache.get_mut(&organization_id)
            && cached.app_id == credentials.app_id
        {
            cached.checked_at = Instant::now();
            return Ok(Some(cached.client.clone()));
        }
        let app = GithubApp::new(&credentials, &self.bases)?;
        let client = GithubClient::with_http(app, self.http.clone());
        cache.insert(
            organization_id,
            Cached {
                app_id: credentials.app_id,
                client: client.clone(),
                checked_at: Instant::now(),
            },
        );
        Ok(Some(client))
    }

    pub async fn personal_token_check(
        &self,
        token: &SecretToken,
    ) -> Result<PersonalTokenCheck, GithubError> {
        let url = format!("{}/user", self.bases.api_base.trim_end_matches('/'));
        let response = GithubClient::send(
            self.http
                .get(url)
                .header(ACCEPT, "application/vnd.github+json")
                .header("X-GitHub-Api-Version", API_VERSION)
                .header(USER_AGENT, AGENT)
                .header(AUTHORIZATION, format!("Bearer {}", token.expose())),
        )
        .await?;
        let expires_at = response
            .headers()
            .get(TOKEN_EXPIRATION_HEADER)
            .and_then(|value| value.to_str().ok())
            .and_then(parse_token_expiration);
        let user: UserBody = GithubClient::decode(response).await?;
        Ok(PersonalTokenCheck {
            user: GithubUser {
                id: user.id,
                login: user.login,
            },
            expires_at,
        })
    }

    async fn required(&self, organization_id: OrganizationId) -> Result<GithubClient, CoreError> {
        self.client(organization_id)
            .await?
            .ok_or_else(|| CoreError::Invalid(APP_MISSING.into()))
    }

    async fn for_member(&self, organization_id: OrganizationId) -> Result<GithubClient, CoreError> {
        self.client(organization_id)
            .await?
            .ok_or_else(|| CoreError::Conflict(APP_MISSING.into()))
    }

    pub async fn default_branch(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
    ) -> Result<String, CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .default_branch(installation_id, repository)
            .await?)
    }

    pub async fn convert_manifest(&self, code: &str) -> Result<ManifestConversion, GithubError> {
        if code.is_empty()
            || code.len() > 128
            || !code
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            return Err(GithubError::Status {
                status: 400,
                message: "the manifest code is malformed".into(),
            });
        }
        let url = format!(
            "{}/app-manifests/{code}/conversions",
            self.bases.api_base.trim_end_matches('/')
        );
        let response = GithubClient::send(
            self.http
                .post(url)
                .header(ACCEPT, "application/vnd.github+json")
                .header("X-GitHub-Api-Version", API_VERSION)
                .header(USER_AGENT, AGENT),
        )
        .await?;
        let body: ConversionBody = GithubClient::decode(response).await?;
        Ok(ManifestConversion {
            app_id: body.id,
            slug: body.slug,
            client_id: body.client_id,
            client_secret: SecretToken::new(body.client_secret),
            private_key_pem: SecretToken::new(body.pem),
            webhook_secret: SecretToken::new(body.webhook_secret.unwrap_or_default()),
            html_url: body.html_url,
            owner_login: body.owner.login,
            owner_type: body.owner.kind,
        })
    }
}

impl CodeHost for GithubApps {
    async fn default_branch(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
    ) -> Result<String, CoreError> {
        GithubApps::default_branch(self, organization_id, installation_id, repository).await
    }

    async fn repositories(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
    ) -> Result<Vec<RepositoryRef>, CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .list_repositories(installation_id)
            .await?)
    }

    async fn repository_listing(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
    ) -> Result<Vec<RepositoryListing>, CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .list_repository_listing(installation_id)
            .await?)
    }

    async fn open_issues(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
    ) -> Result<Vec<RepositoryIssue>, CoreError> {
        self.required(organization_id)
            .await?
            .list_open_issues(installation_id, repository)
            .await
            .map_err(|error| match error {
                GithubError::MissingPermission("issues") => {
                    CoreError::Invalid("github_app_issues_permission_missing".into())
                }
                other => other.into(),
            })
    }

    async fn issue_threads(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        limit: usize,
    ) -> Result<IssueThreads, CoreError> {
        self.required(organization_id)
            .await?
            .list_issue_threads(installation_id, repository, limit)
            .await
            .map_err(|error| match error {
                GithubError::MissingPermission("issues") => {
                    CoreError::Invalid(ISSUES_PERMISSION_MISSING.into())
                }
                other => other.into(),
            })
    }

    async fn create_issue(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        title: &str,
        body: &str,
        author: Option<SecretToken>,
    ) -> Result<String, CoreError> {
        self.required(organization_id)
            .await?
            .create_issue(installation_id, repository, title, body, author.as_ref())
            .await
            .map_err(|error| match error {
                GithubError::MissingPermission("issues") => {
                    CoreError::Invalid("github_app_issues_permission_missing".into())
                }
                other => other.into(),
            })
    }

    async fn comment_issue(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        number: u64,
        body: &str,
    ) -> Result<(), CoreError> {
        self.required(organization_id)
            .await?
            .comment_issue(installation_id, repository, number, body)
            .await
            .map_err(|error| match error {
                GithubError::MissingPermission("issues") => {
                    CoreError::Invalid("github_app_issues_permission_missing".into())
                }
                other => other.into(),
            })
    }

    async fn branch_head(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        branch: &str,
    ) -> Result<Option<String>, CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .branch_sha(installation_id, repository, branch)
            .await?)
    }

    async fn file_at(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        git_ref: &str,
        path: &str,
    ) -> Result<Option<String>, CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .file_text(installation_id, repository, git_ref, path)
            .await?)
    }

    async fn open_draft_pr(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        pull_request: DraftPullRequest,
    ) -> Result<PullRequestUrl, CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .create_draft_pr(installation_id, &pull_request)
            .await?)
    }

    async fn open_draft_pr_as_member(
        &self,
        organization_id: OrganizationId,
        token: &SecretToken,
        pull_request: DraftPullRequest,
    ) -> Result<PullRequestUrl, CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .create_draft_pr_as_user(token.expose(), &pull_request)
            .await?)
    }

    async fn update_pull_request_body(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        pull_request: &PullRequestUrl,
        body: &str,
    ) -> Result<(), CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .update_pull_request_body(installation_id, repository, pull_request, body)
            .await?)
    }

    async fn member_can_push(
        &self,
        organization_id: OrganizationId,
        token: &SecretToken,
        repository: &RepositoryRef,
    ) -> Result<bool, CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .user_can_push(token.expose(), repository)
            .await?)
    }

    async fn refresh_user_token(
        &self,
        organization_id: OrganizationId,
        refresh_token: &SecretToken,
    ) -> Result<UserTokens, CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .refresh_user_token(refresh_token.expose())
            .await?
            .into_tokens())
    }
}

impl PullRequestFeedbackSource for GithubApps {
    async fn review(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        number: i64,
        review_id: i64,
    ) -> Result<Option<SubmittedReview>, CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .pull_request_review(installation_id, repository, number, review_id)
            .await?)
    }

    async fn review_comments(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        number: i64,
        review_id: i64,
    ) -> Result<Vec<ReviewComment>, CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .pull_request_review_comments(installation_id, repository, number, review_id)
            .await?)
    }

    async fn pull_request_head(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        number: i64,
    ) -> Result<Option<PullHead>, CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .pull_request_head(installation_id, repository, number)
            .await?)
    }

    async fn failing_checks(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        sha: &str,
    ) -> Result<Vec<FailingCheck>, CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .failing_check_runs(installation_id, repository, sha)
            .await?)
    }

    async fn job_log(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        job_id: i64,
    ) -> Result<Option<String>, CoreError> {
        Ok(self
            .required(organization_id)
            .await?
            .job_log(installation_id, repository, job_id)
            .await?)
    }
}

impl GithubUserOAuth for GithubApps {
    async fn authorize_url(
        &self,
        organization_id: OrganizationId,
        state: &str,
    ) -> Result<String, CoreError> {
        Ok(self.for_member(organization_id).await?.authorize_url(state))
    }

    async fn exchange_code(
        &self,
        organization_id: OrganizationId,
        code: &str,
    ) -> Result<UserTokens, CoreError> {
        Ok(self
            .for_member(organization_id)
            .await?
            .exchange_user_code(code)
            .await?
            .into_tokens())
    }

    async fn user(
        &self,
        organization_id: OrganizationId,
        access_token: &SecretToken,
    ) -> Result<GithubUser, CoreError> {
        Ok(self
            .for_member(organization_id)
            .await?
            .authenticated_user(access_token.expose())
            .await?)
    }

    async fn revoke(
        &self,
        organization_id: OrganizationId,
        access_token: &SecretToken,
    ) -> Result<(), CoreError> {
        Ok(self
            .for_member(organization_id)
            .await?
            .revoke_user_grant(access_token.expose())
            .await?)
    }
}

impl PersonalTokenValidator for GithubApps {
    async fn validate(&self, token: &SecretToken) -> Result<PersonalTokenCheck, CoreError> {
        Ok(self.personal_token_check(token).await?)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::{
        Json, Router,
        extract::{Path, Request},
        http::StatusCode,
        response::IntoResponse,
        routing::{get, post},
    };
    use chrono::TimeZone;
    use serde_json::{Value, json};

    use super::*;

    async fn conversions(Path(code): Path<String>) -> (StatusCode, Json<Value>) {
        if code == "expired" {
            return (StatusCode::NOT_FOUND, Json(json!({"message": "Not Found"})));
        }
        (
            StatusCode::CREATED,
            Json(json!({
                "id": 4242,
                "slug": "matos-acme-1a2b3c",
                "client_id": "Iv1.client",
                "client_secret": "oauth-secret-leak",
                "pem": "-----BEGIN RSA PRIVATE KEY-----\nleak\n-----END RSA PRIVATE KEY-----\n",
                "webhook_secret": null,
                "html_url": "https://github.com/apps/matos-acme-1a2b3c",
                "owner": {"login": "acme", "type": "Organization"},
            })),
        )
    }

    async fn user(request: Request) -> axum::response::Response {
        let token = request.headers()["authorization"].to_str().unwrap();
        let expiry = match token {
            "Bearer github_pat_utc" => Some("2026-12-31 00:00:00 UTC"),
            "Bearer github_pat_offset" => Some("2026-12-31 00:00:00 +0100"),
            "Bearer github_pat_garbled" => Some("someday"),
            "Bearer github_pat_forever" => None,
            _ => {
                return (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({"message": "Bad credentials"})),
                )
                    .into_response();
            }
        };
        let mut headers = axum::http::HeaderMap::new();
        if let Some(expiry) = expiry {
            headers.insert(TOKEN_EXPIRATION_HEADER, expiry.parse().unwrap());
        }
        (headers, Json(json!({"id": 583231, "login": "octocat"}))).into_response()
    }

    async fn apps_against_fake() -> GithubApps {
        let app = Router::new()
            .route("/app-manifests/{code}/conversions", post(conversions))
            .route("/user", get(user));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let pool = sqlx::PgPool::connect_lazy("postgres://nobody@127.0.0.1:1/none").unwrap();
        GithubApps::new(
            MatosUseCase::with_test_policies(pool),
            GithubBases {
                api_base: base.clone(),
                web_base: base,
            },
        )
        .unwrap()
    }

    #[tokio::test]
    async fn a_manifest_code_is_converted_into_the_app_credentials() {
        let apps = apps_against_fake().await;
        let conversion = apps.convert_manifest("abc-123_x").await.unwrap();
        assert_eq!(conversion.app_id, 4242);
        assert_eq!(conversion.slug, "matos-acme-1a2b3c");
        assert_eq!(conversion.client_id, "Iv1.client");
        assert_eq!(conversion.client_secret.expose(), "oauth-secret-leak");
        assert!(conversion.private_key_pem.expose().contains("PRIVATE KEY"));
        assert_eq!(conversion.webhook_secret.expose(), "");
        assert_eq!(conversion.owner_login, "acme");
        assert_eq!(conversion.owner_type, "Organization");
        let shown = format!("{conversion:?}");
        assert!(!shown.contains("leak"), "{shown}");
    }

    #[tokio::test]
    async fn an_expired_code_is_a_permanent_error() {
        let apps = apps_against_fake().await;
        let error = apps.convert_manifest("expired").await.unwrap_err();
        assert!(matches!(error, GithubError::Status { status: 404, .. }));
        assert!(matches!(CoreError::from(error), CoreError::Invalid(_)));
    }

    #[tokio::test]
    async fn a_code_that_could_alter_the_url_is_refused_before_any_call() {
        let apps = apps_against_fake().await;
        for code in ["", "a/b", "a?b", "..", "a b", "é"] {
            assert!(
                matches!(
                    apps.convert_manifest(code).await,
                    Err(GithubError::Status { status: 400, .. })
                ),
                "{code:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_personal_token_is_checked_and_its_expiry_read_from_the_header() {
        let apps = apps_against_fake().await;
        let midnight = Utc.with_ymd_and_hms(2026, 12, 31, 0, 0, 0).unwrap();

        let utc = apps
            .personal_token_check(&SecretToken::new("github_pat_utc"))
            .await
            .unwrap();
        assert_eq!(utc.user.login, "octocat");
        assert_eq!(utc.user.id, 583231);
        assert_eq!(utc.expires_at, Some(midnight));

        let offset = apps
            .personal_token_check(&SecretToken::new("github_pat_offset"))
            .await
            .unwrap();
        assert_eq!(
            offset.expires_at,
            Some(midnight - chrono::Duration::hours(1))
        );

        for token in ["github_pat_forever", "github_pat_garbled"] {
            let check = apps
                .personal_token_check(&SecretToken::new(token))
                .await
                .unwrap();
            assert_eq!(check.expires_at, None, "{token}");
        }
    }

    #[tokio::test]
    async fn a_personal_token_github_refuses_is_invalid() {
        let apps = apps_against_fake().await;
        let error = apps
            .validate(&SecretToken::new("github_pat_nope"))
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Invalid(_)), "{error:?}");
    }

    #[test]
    fn the_expiration_header_reads_both_of_githubs_formats() {
        assert!(parse_token_expiration("2026-12-31 00:00:00 UTC").is_some());
        assert!(parse_token_expiration("2026-12-31 00:00:00 -0500").is_some());
        assert!(parse_token_expiration("").is_none());
        assert!(parse_token_expiration("31/12/2026").is_none());
    }
}
