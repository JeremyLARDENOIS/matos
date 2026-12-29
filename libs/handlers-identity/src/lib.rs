pub mod attachment_limit;
pub mod currency;
pub mod default_agent;
pub mod list_members;
pub mod me;
pub mod notifications;
pub mod tokens;

use axum::Router;
use axum_extra::routing::RouterExt;
use matos_handlers::AppState;

pub const TAG: &str = "identity";

pub fn router() -> Router<AppState> {
    Router::new()
        .typed_get(me::handler)
        .typed_get(list_members::handler)
        .typed_get(default_agent::get_handler)
        .typed_put(default_agent::put_handler)
        .typed_get(attachment_limit::get_handler)
        .typed_put(attachment_limit::put_handler)
        .typed_get(currency::get_handler)
        .typed_put(currency::put_handler)
        .typed_post(tokens::create_handler)
        .typed_get(tokens::list_handler)
        .typed_delete(tokens::revoke_handler)
        .typed_get(notifications::get_handler)
        .typed_put(notifications::put_handler)
}
