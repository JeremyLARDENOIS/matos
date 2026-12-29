pub mod budgets;
pub mod cards;
pub mod costs;
pub mod events;
pub mod summary;

use axum::Router;
use axum_extra::routing::RouterExt;
use matos_handlers::AppState;

pub const TAG: &str = "audit";

pub fn router() -> Router<AppState> {
    Router::new()
        .typed_get(events::handler)
        .typed_get(summary::handler)
        .typed_get(budgets::get_handler)
        .typed_put(budgets::put_handler)
        .typed_post(budgets::override_handler)
        .typed_get(costs::projects_handler)
        .typed_get(costs::agents_handler)
        .typed_get(costs::tasks_handler)
        .typed_get(costs::users_handler)
        .typed_get(costs::models_handler)
        .typed_get(costs::days_handler)
        .typed_get(cards::handler)
}
