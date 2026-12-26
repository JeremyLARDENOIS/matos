pub mod agent_bundle;
pub mod agent_identity;
pub mod agent_memory;
pub mod agent_revisions;
pub mod create_agent;
pub mod export_agent;
pub mod get_agent;
pub mod import_agent;
pub mod list_agent_templates;
pub mod list_agents;
pub mod response;
pub mod update_agent;

use axum::{Router, extract::DefaultBodyLimit};
use axum_extra::routing::RouterExt;
use matos_handlers::AppState;

pub const TAG: &str = "team";

const BUNDLE_MAX_BYTES: usize = 8 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    let bundles = Router::new()
        .typed_post(import_agent::handler)
        .layer(DefaultBodyLimit::max(BUNDLE_MAX_BYTES));
    Router::new()
        .typed_get(list_agents::handler)
        .typed_get(list_agent_templates::handler)
        .typed_post(create_agent::handler)
        .typed_get(get_agent::handler)
        .typed_patch(update_agent::handler)
        .typed_get(agent_identity::handler)
        .typed_get(agent_memory::get_handler)
        .typed_put(agent_memory::put_handler)
        .typed_get(agent_revisions::list_handler)
        .typed_post(agent_revisions::restore_handler)
        .typed_get(export_agent::handler)
        .merge(bundles)
}
