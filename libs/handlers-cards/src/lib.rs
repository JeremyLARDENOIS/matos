pub mod auto_run;
pub mod change_agent;
pub mod comment_card;
pub mod create_card;
pub mod create_diff_note;
pub mod delete_card;
pub mod delete_diff_note;
pub mod execute_card;
pub mod fix_ci;
pub mod get_card;
pub mod github_webhook;
pub mod interrupt_card;
pub mod intervene_card;
pub mod list_cards;
pub mod list_diff_notes;
pub mod move_card;
pub mod patch_card;
pub mod patch_diff_note;
pub mod response;
pub mod routing;
pub mod run_agent;
pub mod send_diff_notes;
pub mod worksites;

use std::sync::Arc;

use axum::{Extension, Router};
use axum_extra::routing::RouterExt;
use matos_core::domain::{agent::SecretToken, routing::ports::TaskRouter};
use matos_github::GithubApps;
use matos_handlers::AppState;

use crate::{execute_card::CodeHostHandle, github_webhook::WebhookSecret, routing::TaskRouting};

pub const TAG: &str = "cards";

pub fn router<R: TaskRouter + 'static>(
    github: Arc<GithubApps>,
    routing: TaskRouting<R>,
) -> Router<AppState> {
    Router::new()
        .typed_get(list_cards::handler)
        .typed_post(create_card::handler::<R>)
        .typed_get(get_card::handler)
        .typed_delete(delete_card::handler)
        .typed_patch(patch_card::handler)
        .typed_post(move_card::handler)
        .typed_post(comment_card::handler)
        .typed_post(interrupt_card::handler)
        .typed_post(change_agent::handler)
        .typed_post(execute_card::handler)
        .typed_post(intervene_card::handler)
        .typed_post(run_agent::handler)
        .typed_post(fix_ci::handler)
        .typed_get(list_diff_notes::handler)
        .typed_post(create_diff_note::handler)
        .typed_patch(patch_diff_note::handler)
        .typed_delete(delete_diff_note::handler)
        .typed_post(send_diff_notes::handler)
        .typed_get(worksites::list_handler)
        .typed_post(worksites::launch_handler)
        .layer(Extension(CodeHostHandle(github)))
        .layer(Extension(routing))
}

/// The public GitHub App webhook: GitHub signs each delivery, no bearer.
pub fn hooks_router(github: Arc<GithubApps>, secret: Option<SecretToken>) -> Router<AppState> {
    Router::new()
        .typed_post(github_webhook::handler)
        .layer(Extension(WebhookSecret(secret.map(Arc::new))))
        .layer(Extension(CodeHostHandle(github)))
}
