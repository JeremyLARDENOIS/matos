pub mod create_conversation;
pub mod dto;
pub mod get_conversation;
pub mod list_conversations;
pub mod send_message;
pub mod state;
pub mod tools;
pub mod update_conversation;

use axum::Router;
use axum_extra::routing::RouterExt;
use matos_core::domain::{
    attachment::ports::FileReaders, conversation::turn::CaptainRuntime,
    delegation::ports::TokenExchanger, execution::ports::CodeHost,
};

pub use state::ConversationsState;

pub const TAG: &str = "conversations";

pub fn router<S, R, H, X, D>(state: ConversationsState<R, H, X, D>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    R: CaptainRuntime + 'static,
    H: CodeHost + 'static,
    X: TokenExchanger + 'static,
    D: FileReaders + 'static,
{
    Router::<ConversationsState<R, H, X, D>>::new()
        .typed_post(create_conversation::handler::<R, H, X, D>)
        .typed_get(list_conversations::handler::<R, H, X, D>)
        .typed_get(get_conversation::handler::<R, H, X, D>)
        .typed_patch(update_conversation::handler::<R, H, X, D>)
        .typed_post(send_message::handler::<R, H, X, D>)
        .with_state(state)
}
