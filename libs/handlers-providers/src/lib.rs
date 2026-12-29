pub mod add_provider_key;
pub mod add_user_provider_key;
pub mod delete_provider_key;
pub mod delete_user_provider_key;
pub mod dto;
pub mod get_assignments;
mod keys;
pub mod list_harnesses;
pub mod list_models;
pub mod list_providers;
pub mod list_user_providers;
pub mod put_assignments;
pub mod put_provider_routing;
pub mod put_user_provider_preferences;
pub mod put_user_provider_routing;
pub mod state;
pub mod test_provider_key;
pub mod test_user_provider_key;
pub mod update_model_price;
pub mod update_provider_key;
pub mod update_user_provider_key;

use axum::Router;
use axum_extra::routing::RouterExt;
use matos_core::{MatosUseCase, domain::provider::ports::ModelCatalog};

use crate::state::ProvidersState;

pub const TAG: &str = "providers";

pub fn router<S, C>(usecase: MatosUseCase, catalog: C) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    C: ModelCatalog + 'static,
{
    Router::<ProvidersState<C>>::new()
        .typed_get(list_providers::handler::<C>)
        .typed_post(add_provider_key::handler::<C>)
        .typed_patch(update_provider_key::handler::<C>)
        .typed_delete(delete_provider_key::handler::<C>)
        .typed_post(test_provider_key::handler::<C>)
        .typed_put(put_provider_routing::handler::<C>)
        .typed_get(list_user_providers::handler::<C>)
        .typed_post(add_user_provider_key::handler::<C>)
        .typed_patch(update_user_provider_key::handler::<C>)
        .typed_delete(delete_user_provider_key::handler::<C>)
        .typed_post(test_user_provider_key::handler::<C>)
        .typed_put(put_user_provider_routing::handler::<C>)
        .typed_put(put_user_provider_preferences::handler::<C>)
        .typed_get(list_models::handler::<C>)
        .typed_patch(update_model_price::handler::<C>)
        .typed_get(list_harnesses::handler)
        .typed_get(get_assignments::handler::<C>)
        .typed_put(put_assignments::handler::<C>)
        .with_state(ProvidersState::new(usecase, catalog))
}
