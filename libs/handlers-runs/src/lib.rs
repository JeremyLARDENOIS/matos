pub mod cancel;
pub mod checkpoints;
pub mod close_session;
pub mod events;
pub mod get_run;
pub mod integrate_session;
pub mod list_active_runs;
pub mod list_runners;
pub mod list_runs;
pub mod list_sessions;
pub mod response;
pub mod review_session;
pub mod submit_transcript;
pub mod timeline;

use axum::Router;
use axum_extra::routing::RouterExt;
use matos_handlers::AppState;

pub const TAG: &str = "runs";
pub const RUNNERS_TAG: &str = "runners";

pub fn router() -> Router<AppState> {
    Router::new()
        .typed_post(submit_transcript::handler)
        .typed_get(list_runs::handler)
        .typed_get(list_active_runs::handler)
        .typed_get(get_run::handler)
        .typed_get(timeline::handler)
        .typed_get(events::handler)
        .typed_get(checkpoints::list_handler)
        .typed_get(checkpoints::get_handler)
        .typed_post(cancel::handler)
        .typed_get(list_runners::handler)
        .typed_get(list_sessions::handler)
        .typed_post(close_session::handler)
        .typed_post(integrate_session::handler)
        .typed_post(review_session::handler)
}
