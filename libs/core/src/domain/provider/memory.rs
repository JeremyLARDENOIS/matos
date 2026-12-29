use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId, ProviderKeyId, RunId};

use super::{KeyScope, ProviderKey, ProviderKind, RoutingStrategy, ports::ProviderKeyRepository};

#[derive(Clone, Default)]
pub struct MemoryKeys {
    pub keys: Arc<Mutex<Vec<ProviderKey>>>,
    pub strategies: Arc<Mutex<HashMap<(KeyScope, ProviderKind), RoutingStrategy>>>,
    pub executor_keys: Arc<Mutex<HashMap<RunId, ProviderKeyId>>>,
}

fn poisoned<T>(_: PoisonError<T>) -> CoreError {
    CoreError::Internal("poisoned".into())
}

impl ProviderKeyRepository for MemoryKeys {
    async fn list(
        &mut self,
        _: OrganizationId,
        scope: &KeyScope,
        kind: Option<ProviderKind>,
    ) -> Result<Vec<ProviderKey>, CoreError> {
        let keys = self.keys.lock().map_err(poisoned)?;
        let mut listed: Vec<ProviderKey> = keys
            .iter()
            .filter(|key| key.scope == *scope && kind.is_none_or(|kind| key.kind == kind))
            .cloned()
            .collect();
        listed.sort_by_key(|key| (key.priority, key.id.0));
        Ok(listed)
    }

    async fn find(
        &mut self,
        _: OrganizationId,
        id: ProviderKeyId,
    ) -> Result<Option<ProviderKey>, CoreError> {
        let keys = self.keys.lock().map_err(poisoned)?;
        Ok(keys.iter().find(|key| key.id == id).cloned())
    }

    async fn insert(&mut self, key: &ProviderKey) -> Result<(), CoreError> {
        self.keys.lock().map_err(poisoned)?.push(key.clone());
        Ok(())
    }

    async fn update(&mut self, key: &ProviderKey) -> Result<(), CoreError> {
        let mut keys = self.keys.lock().map_err(poisoned)?;
        let stored = keys
            .iter_mut()
            .find(|stored| stored.id == key.id)
            .ok_or(CoreError::NotFound)?;
        *stored = key.clone();
        Ok(())
    }

    async fn delete(&mut self, _: OrganizationId, id: ProviderKeyId) -> Result<bool, CoreError> {
        let mut keys = self.keys.lock().map_err(poisoned)?;
        let before = keys.len();
        keys.retain(|key| key.id != id);
        Ok(keys.len() < before)
    }

    async fn strategy(
        &mut self,
        _: OrganizationId,
        scope: &KeyScope,
        kind: ProviderKind,
    ) -> Result<RoutingStrategy, CoreError> {
        let strategies = self.strategies.lock().map_err(poisoned)?;
        Ok(strategies
            .get(&(scope.clone(), kind))
            .copied()
            .unwrap_or_default())
    }

    async fn set_strategy(
        &mut self,
        _: OrganizationId,
        scope: &KeyScope,
        kind: ProviderKind,
        strategy: RoutingStrategy,
    ) -> Result<(), CoreError> {
        self.strategies
            .lock()
            .map_err(poisoned)?
            .insert((scope.clone(), kind), strategy);
        Ok(())
    }

    async fn cool_down(
        &mut self,
        _: OrganizationId,
        id: ProviderKeyId,
        until: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let mut keys = self.keys.lock().map_err(poisoned)?;
        let key = keys
            .iter_mut()
            .find(|key| key.id == id)
            .ok_or(CoreError::NotFound)?;
        key.cooldown_until = Some(until);
        Ok(())
    }

    async fn mark_used(
        &mut self,
        _: OrganizationId,
        id: ProviderKeyId,
        at: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let mut keys = self.keys.lock().map_err(poisoned)?;
        let key = keys
            .iter_mut()
            .find(|key| key.id == id)
            .ok_or(CoreError::NotFound)?;
        key.last_used_at = Some(at);
        Ok(())
    }

    async fn record_executor_key(
        &mut self,
        _: OrganizationId,
        run_id: RunId,
        key: ProviderKeyId,
    ) -> Result<(), CoreError> {
        self.executor_keys
            .lock()
            .map_err(poisoned)?
            .insert(run_id, key);
        Ok(())
    }
}
