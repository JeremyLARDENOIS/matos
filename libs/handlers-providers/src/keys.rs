use axum::{Json, http::StatusCode};
use matos_common::ProviderKeyId;
use matos_core::domain::{
    agent::SecretToken,
    provider::{
        KeyPriority, ProviderKind,
        keys::{AddKey, ChangeKey, KeyOwner},
        ports::ModelCatalog,
    },
};
use matos_handlers::{ApiError, Caller};

use crate::{
    dto::{
        AddKeyRequest, KeyResponse, ModelResponse, RoutingRequest, TestKeyResponse,
        UpdateKeyRequest,
    },
    state::ProvidersState,
};

fn changed<C>(state: &ProvidersState<C>, caller: &Caller, owner: KeyOwner) {
    match owner {
        KeyOwner::Organization => state.cache.invalidate(caller.organization.id),
        KeyOwner::Member => state
            .cache
            .invalidate_member(&(caller.organization.id, caller.subject().id)),
    }
}

pub(crate) async fn add<C>(
    state: &ProvidersState<C>,
    caller: &Caller,
    owner: KeyOwner,
    kind: ProviderKind,
    request: AddKeyRequest,
) -> Result<(StatusCode, Json<KeyResponse>), ApiError> {
    let key = state
        .usecase
        .add_provider_key(AddKey {
            subject: caller.subject(),
            owner,
            kind,
            label: request.label,
            secret: SecretToken::new(request.api_key),
            base_url: request.base_url,
            priority: KeyPriority::try_from(request.priority)?,
        })
        .await?;
    changed(state, caller, owner);
    Ok((StatusCode::CREATED, Json(key.into())))
}

pub(crate) async fn update<C>(
    state: &ProvidersState<C>,
    caller: &Caller,
    owner: KeyOwner,
    id: ProviderKeyId,
    request: UpdateKeyRequest,
) -> Result<Json<KeyResponse>, ApiError> {
    let key = state
        .usecase
        .update_provider_key(ChangeKey {
            subject: caller.subject(),
            owner,
            id,
            label: request.label,
            priority: request.priority.map(KeyPriority::try_from).transpose()?,
            enabled: request.enabled,
        })
        .await?;
    changed(state, caller, owner);
    Ok(Json(key.into()))
}

pub(crate) async fn delete<C>(
    state: &ProvidersState<C>,
    caller: &Caller,
    owner: KeyOwner,
    id: ProviderKeyId,
) -> Result<StatusCode, ApiError> {
    state
        .usecase
        .delete_provider_key(caller.subject(), owner, id)
        .await?;
    changed(state, caller, owner);
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn test<C: ModelCatalog>(
    state: &ProvidersState<C>,
    caller: &Caller,
    owner: KeyOwner,
    id: ProviderKeyId,
) -> Result<Json<TestKeyResponse>, ApiError> {
    let outcome = state
        .usecase
        .test_provider_key(caller.subject(), owner, id, state.catalog.as_ref())
        .await?;
    Ok(Json(match outcome {
        Ok(models) => TestKeyResponse {
            ok: true,
            error: None,
            models: models.into_iter().map(ModelResponse::from).collect(),
        },
        Err(message) => TestKeyResponse {
            ok: false,
            error: Some(message),
            models: Vec::new(),
        },
    }))
}

pub(crate) async fn routing<C>(
    state: &ProvidersState<C>,
    caller: &Caller,
    owner: KeyOwner,
    kind: ProviderKind,
    request: RoutingRequest,
) -> Result<StatusCode, ApiError> {
    state
        .usecase
        .set_provider_routing(caller.subject(), owner, kind, request.strategy.into())
        .await?;
    changed(state, caller, owner);
    Ok(StatusCode::NO_CONTENT)
}
