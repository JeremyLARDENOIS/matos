pub mod decide_approval;
pub mod envelopes;
pub mod get_approval;
pub mod list_approvals;
pub mod response;
pub mod slack_interactions;

use std::sync::Arc;

use axum::{Extension, Router, extract::DefaultBodyLimit};
use axum_extra::routing::RouterExt;
use matos_core::infrastructure::notification::SlackInteractivity;
use matos_github::GithubApps;
use matos_handlers::AppState;

use crate::{
    decide_approval::CodeHostHandle,
    slack_interactions::{INTERACTION_MAX_BYTES, SlackHandle},
};

pub const TAG: &str = "approvals";

pub fn router(github: Arc<GithubApps>) -> Router<AppState> {
    Router::new()
        .typed_get(list_approvals::handler)
        .typed_get(get_approval::handler)
        .typed_post(decide_approval::handler)
        .typed_get(envelopes::list_handler)
        .typed_post(envelopes::create_handler)
        .typed_delete(envelopes::revoke_handler)
        .layer(Extension(CodeHostHandle(github)))
}

/// The public Slack interactivity hook: no bearer token, the Slack
/// signature authenticates each request. Answers 404 without `slack`.
pub fn slack_router(
    github: Arc<GithubApps>,
    slack: Option<SlackInteractivity>,
) -> Router<AppState> {
    Router::new()
        .typed_post(slack_interactions::handler)
        .layer(DefaultBodyLimit::max(INTERACTION_MAX_BYTES))
        .layer(Extension(SlackHandle(slack)))
        .layer(Extension(CodeHostHandle(github)))
}
