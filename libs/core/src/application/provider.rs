use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId, ProviderKeyId, RunId};
use matos_macros::transactional;

use super::MatosUseCase;
use crate::{
    domain::{
        agent_task::model_choice::{Served, ServedChoice, in_order},
        authorization::{Action, Subject},
        crew::CrewAgent,
        provider::{
            AgentRole, KeyQuery, KeyScope, KeySummary, KeyUse, ModelAssignments, ModelRef,
            ModelTarget, ProviderAccess, ProviderKey, ProviderKind, RoutingStrategy,
            keys::{AddKey, ChangeKey, KeyOwner, KeyService, ProviderGroup},
            ports::{CatalogModel, ModelAssignmentRepository, ModelCatalog, ProviderKeyRepository},
            price::{ModelPrice, ModelPriceRepository, PriceService},
            service::{
                CallKeys, ProviderService, PutProvider, keys_for_call, validate_assignments,
            },
        },
        run::step::Pricing,
        user_provider::service::UserProviderService,
    },
    infrastructure::{
        provider::postgres::{PgModelPriceRepository, PgProviderKeyRepository},
        user_provider::postgres::PgUserPreferenceRepository,
    },
};

const FAILURE_MAX_CHARS: usize = 300;

fn scrubbed(message: &str, secret: &str) -> String {
    let cleaned = match secret {
        "" => message.to_owned(),
        secret => message.replace(secret, "***"),
    };
    cleaned.chars().take(FAILURE_MAX_CHARS).collect()
}

pub(super) async fn serve_choices<K: ProviderKeyRepository>(
    keys: &mut K,
    organization_id: OrganizationId,
    initiated_by: &str,
    agent: &CrewAgent,
    key_use: KeyUse,
) -> Result<Served, CoreError> {
    let now = Utc::now();
    let mut choices = Vec::new();
    for choice in agent.model_choices() {
        let key = keys.find(organization_id, choice.key).await?;
        choices.push(ServedChoice::new(&choice, key, initiated_by, key_use, now));
    }
    Ok(in_order(choices))
}

/// What the configured providers announce, and which of them failed to answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelListing {
    pub models: Vec<CatalogModel>,
    pub failures: Vec<ProviderFailure>,
    pub custom_prices: Vec<(ProviderKind, String)>,
    pub served_by: Vec<(ProviderKind, String, ProviderKeyId)>,
}

impl ModelListing {
    pub fn priced_with(mut self, prices: &[ModelPrice]) -> Self {
        for model in &mut self.models {
            if let Some(price) = prices
                .iter()
                .find(|price| price.provider == model.provider && price.model == model.id)
            {
                model.input_price_per_mtok_micros = Some(price.input_per_mtok_micros);
                model.output_price_per_mtok_micros = Some(price.output_per_mtok_micros);
                self.custom_prices.push((model.provider, model.id.clone()));
            }
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderFailure {
    pub provider: ProviderKind,
    pub key: Option<ProviderKeyId>,
    pub message: String,
}

/// The models of every access, each once, with the accesses that did not
/// answer.
async fn announced<C: ModelCatalog>(accesses: &[ProviderAccess], catalog: &C) -> ModelListing {
    let mut listing = ModelListing::default();
    for access in accesses {
        match catalog.list_models(access).await {
            Ok(models) => {
                for model in models {
                    if let Some(key) = access.key {
                        listing
                            .served_by
                            .push((model.provider, model.id.clone(), key));
                    }
                    let known = listing
                        .models
                        .iter()
                        .any(|listed| listed.provider == model.provider && listed.id == model.id);
                    if !known {
                        listing.models.push(model);
                    }
                }
            }
            Err(error) => listing.failures.push(ProviderFailure {
                provider: access.kind,
                key: access.key,
                message: scrubbed(&error.to_string(), access.secret.expose()),
            }),
        }
    }
    listing
}

impl MatosUseCase {
    #[transactional(authz)]
    pub async fn list_providers(&self, subject: Subject) -> Result<Vec<ProviderGroup>, CoreError> {
        let keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        KeyService::new(keys, authz)
            .list(&subject, KeyOwner::Organization)
            .await
    }

    /// Connects a provider on the organization's side with its first key, or
    /// replaces that key's secret.
    #[transactional(authz)]
    pub async fn put_provider(&self, command: PutProvider) -> Result<KeySummary, CoreError> {
        let keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        KeyService::new(keys, authz)
            .put_primary(
                &command.subject,
                KeyOwner::Organization,
                command.kind,
                Some(command.secret),
                command.base_url,
            )
            .await
    }

    #[transactional(authz)]
    pub async fn add_provider_key(&self, command: AddKey) -> Result<KeySummary, CoreError> {
        let keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        KeyService::new(keys, authz).add(command).await
    }

    #[transactional(authz)]
    pub async fn update_provider_key(&self, command: ChangeKey) -> Result<KeySummary, CoreError> {
        let keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        KeyService::new(keys, authz).change(command).await
    }

    /// A member's last key of a provider takes their preference for it along.
    #[transactional(authz)]
    pub async fn delete_provider_key(
        &self,
        subject: Subject,
        owner: KeyOwner,
        id: ProviderKeyId,
    ) -> Result<(), CoreError> {
        let keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        match owner {
            KeyOwner::Organization => KeyService::new(keys, authz)
                .delete(&subject, owner, id)
                .await
                .map(|_| ()),
            KeyOwner::Member => {
                let preferences = PgUserPreferenceRepository::new(&tx);
                UserProviderService::new(keys, preferences, authz)
                    .delete_key(subject, id)
                    .await
            }
        }
    }

    #[transactional(authz)]
    pub async fn set_provider_routing(
        &self,
        subject: Subject,
        owner: KeyOwner,
        kind: ProviderKind,
        strategy: RoutingStrategy,
    ) -> Result<(), CoreError> {
        let keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        KeyService::new(keys, authz)
            .set_strategy(&subject, owner, kind, strategy)
            .await
    }

    /// Calls the provider with one stored key; the transaction is closed
    /// before the network call. A provider failure is the inner `Err`, with
    /// the key scrubbed from its message.
    pub async fn test_provider_key<C: ModelCatalog>(
        &self,
        subject: Subject,
        owner: KeyOwner,
        id: ProviderKeyId,
        catalog: &C,
    ) -> Result<Result<Vec<CatalogModel>, String>, CoreError> {
        let access = self.key_access(subject, owner, id).await?;
        Ok(catalog
            .list_models(&access)
            .await
            .map_err(|error| scrubbed(&error.to_string(), access.secret.expose())))
    }

    #[transactional(authz)]
    async fn key_access(
        &self,
        subject: Subject,
        owner: KeyOwner,
        id: ProviderKeyId,
    ) -> Result<ProviderAccess, CoreError> {
        let keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        KeyService::new(keys, authz)
            .access(&subject, owner, id)
            .await
    }

    pub async fn list_models<C: ModelCatalog>(
        &self,
        subject: Subject,
        catalog: &C,
    ) -> Result<ModelListing, CoreError> {
        let accesses = self.accesses(subject, Action::ProviderRead).await?;
        Ok(announced(&accesses, catalog).await)
    }

    #[transactional(authz)]
    pub async fn model_prices(&self, subject: Subject) -> Result<Vec<ModelPrice>, CoreError> {
        let prices = PgModelPriceRepository::new(&tx);
        PriceService::new(prices, authz).list(subject).await
    }

    #[transactional(authz)]
    pub async fn set_model_price(
        &self,
        subject: Subject,
        provider: ProviderKind,
        model: String,
        input_per_mtok_micros: u64,
        output_per_mtok_micros: u64,
    ) -> Result<ModelPrice, CoreError> {
        let prices = PgModelPriceRepository::new(&tx);
        PriceService::new(prices, authz)
            .set(
                subject,
                provider,
                &model,
                input_per_mtok_micros,
                output_per_mtok_micros,
                Utc::now(),
            )
            .await
    }

    #[transactional()]
    pub async fn stored_model_prices(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Vec<(ProviderKind, String, Pricing)>, CoreError> {
        let mut prices = PgModelPriceRepository::new(&tx);
        prices.pricing(organization_id).await
    }

    #[transactional(model_assignment, authz)]
    pub async fn get_model_assignments(
        &self,
        subject: Subject,
    ) -> Result<Option<ModelAssignments>, CoreError> {
        let provider_repository = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        ProviderService::new(provider_repository, model_assignment_repository, authz)
            .assignments(subject)
            .await
    }

    /// Checks each choice against what its provider announces right now.
    pub async fn put_model_assignments<C: ModelCatalog>(
        &self,
        subject: Subject,
        assignments: ModelAssignments,
        catalog: &C,
    ) -> Result<ModelAssignments, CoreError> {
        assignments.check_transcriber()?;
        assignments.check_reader()?;
        let accesses = self.accesses(subject.clone(), Action::ModelsAssign).await?;
        let chosen: Vec<ProviderAccess> = accesses
            .into_iter()
            .filter(|access| {
                AgentRole::ALL
                    .iter()
                    .flat_map(|role| assignments.models_of(*role))
                    .any(|model| {
                        model.provider == access.kind
                            && (model.key.is_none() || model.key == access.key)
                    })
            })
            .collect();
        let listing = announced(&chosen, catalog).await;
        if let Some(failure) = listing.failures.iter().find(|failure| {
            !listing
                .models
                .iter()
                .any(|model| model.provider == failure.provider)
        }) {
            return Err(CoreError::Invalid(format!(
                "cannot list the models of {}: {}",
                failure.provider.as_str(),
                failure.message
            )));
        }
        validate_assignments(&assignments, &listing.models)?;
        self.store_assignments(subject, assignments).await
    }

    /// For the worker, which acts for no user: the organization's first key of
    /// `kind`, without a policy decision. Never reachable from an API handler.
    pub async fn provider_access(
        &self,
        organization_id: OrganizationId,
        kind: ProviderKind,
    ) -> Result<Option<ProviderAccess>, CoreError> {
        Ok(self
            .ordered_keys(organization_id, None, KeyQuery::any(kind, KeyUse::Direct))
            .await?
            .accesses
            .into_iter()
            .next())
    }

    /// Keys to try for a call to `model`: the initiator's, then the
    /// organization's, ordered. `access` is `None` when neither has one.
    pub async fn model_target(
        &self,
        organization_id: OrganizationId,
        initiated_by: Option<&str>,
        model: ModelRef,
    ) -> Result<ModelTarget, CoreError> {
        let mut keys = self
            .ordered_keys(organization_id, initiated_by, KeyQuery::from(&model))
            .await?
            .accesses
            .into_iter();
        Ok(ModelTarget {
            access: keys.next(),
            fallbacks: keys.collect(),
            effort: None,
            model,
        })
    }

    /// For the credentials proxy, which acts for no user: the keys of `kind` an
    /// execution started by `initiated_by` may use, in order. `chosen` keys
    /// are the only ones when there are some.
    pub async fn executor_keys(
        &self,
        organization_id: OrganizationId,
        initiated_by: Option<&str>,
        chosen: &[ProviderKeyId],
        kind: ProviderKind,
    ) -> Result<Vec<ProviderAccess>, CoreError> {
        if chosen.is_empty() {
            return Ok(self
                .ordered_keys(
                    organization_id,
                    initiated_by,
                    KeyQuery::any(kind, KeyUse::Harness),
                )
                .await?
                .accesses);
        }
        let now = Utc::now();
        let mut keys = self.keys_by_id(organization_id, chosen).await?;
        keys.retain(|key| key.enabled && key.kind == kind && key.opens_for(initiated_by));
        keys.sort_by_key(|key| key.paused_at(now));
        Ok(keys.into_iter().map(ProviderAccess::from).collect())
    }

    #[transactional()]
    async fn keys_by_id(
        &self,
        organization_id: OrganizationId,
        ids: &[ProviderKeyId],
    ) -> Result<Vec<ProviderKey>, CoreError> {
        let mut keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        let mut found = Vec::with_capacity(ids.len());
        for id in ids {
            found.extend(keys.find(organization_id, *id).await?);
        }
        Ok(found)
    }

    /// The providers chosen for `agent` that a run of `initiated_by` can use,
    /// the paused ones last. Empty when none was chosen.
    #[transactional()]
    pub(super) async fn served_choices(
        &self,
        organization_id: OrganizationId,
        initiated_by: &str,
        agent: &CrewAgent,
        key_use: KeyUse,
    ) -> Result<Served, CoreError> {
        let mut keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        serve_choices(&mut keys, organization_id, initiated_by, agent, key_use).await
    }

    /// The name of the first of `chosen` when every one of them is paused.
    pub(super) async fn paused_provider(
        &self,
        organization_id: OrganizationId,
        chosen: &[ProviderKeyId],
    ) -> Result<Option<String>, CoreError> {
        let now = Utc::now();
        let keys = self.keys_by_id(organization_id, chosen).await?;
        Ok(keys
            .iter()
            .all(|key| key.paused_at(now))
            .then(|| keys.first().map(ProviderKey::name))
            .flatten())
    }

    #[transactional()]
    pub async fn cool_down_key(
        &self,
        organization_id: OrganizationId,
        key: ProviderKeyId,
        until: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let mut keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        keys.cool_down(organization_id, key, until).await
    }

    /// For the credentials proxy: the key an executor run's step went out with.
    #[transactional()]
    pub async fn record_executor_key(
        &self,
        organization_id: OrganizationId,
        run_id: RunId,
        key: ProviderKeyId,
    ) -> Result<(), CoreError> {
        let mut keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        keys.record_executor_key(organization_id, run_id, key).await
    }

    #[transactional()]
    pub async fn mark_key_used(
        &self,
        organization_id: OrganizationId,
        key: ProviderKeyId,
        at: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let mut keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        keys.mark_used(organization_id, key, at).await
    }

    /// The keys to try, and whether every enabled one is paused (the list then
    /// holds the one whose pause ends first).
    #[transactional()]
    pub(super) async fn ordered_keys(
        &self,
        organization_id: OrganizationId,
        initiated_by: Option<&str>,
        query: KeyQuery,
    ) -> Result<CallKeys, CoreError> {
        let mut keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        let member = initiated_by.map(|subject| KeyScope::Member {
            subject: subject.to_owned(),
        });
        keys_for_call(&mut keys, organization_id, member.as_ref(), query).await
    }

    /// For the worker, which acts for no user: the organization's choice, if any.
    #[transactional(model_assignment)]
    pub async fn model_assignments_for(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Option<ModelAssignments>, CoreError> {
        let mut model_assignment_repository = model_assignment_repository;
        model_assignment_repository.get(organization_id).await
    }

    #[transactional(model_assignment, authz)]
    async fn accesses(
        &self,
        subject: Subject,
        action: Action,
    ) -> Result<Vec<ProviderAccess>, CoreError> {
        let provider_repository = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        ProviderService::new(provider_repository, model_assignment_repository, authz)
            .accesses(subject, action)
            .await
    }

    #[transactional(model_assignment, authz)]
    async fn store_assignments(
        &self,
        subject: Subject,
        assignments: ModelAssignments,
    ) -> Result<ModelAssignments, CoreError> {
        let provider_repository = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        ProviderService::new(provider_repository, model_assignment_repository, authz)
            .assign(subject, assignments)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_message_never_carries_the_key_and_stays_short() {
        let message = scrubbed(
            "401 invalid key sk-secret-1234 for sk-secret-1234",
            "sk-secret-1234",
        );
        assert_eq!(message, "401 invalid key *** for ***");
        assert_eq!(scrubbed("down", ""), "down");
        assert_eq!(
            scrubbed(&"x".repeat(500), "k").chars().count(),
            FAILURE_MAX_CHARS
        );
    }
}
