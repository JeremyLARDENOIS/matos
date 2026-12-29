use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use matos_common::OrganizationId;
use matos_core::{MatosUseCase, application::ModelListing};

pub const CATALOG_TTL: Duration = Duration::from_secs(10 * 60);

pub struct ProvidersState<C> {
    pub usecase: MatosUseCase,
    pub catalog: Arc<C>,
    pub cache: Arc<CatalogCache>,
}

impl<C> ProvidersState<C> {
    pub fn new(usecase: MatosUseCase, catalog: C) -> Self {
        Self {
            usecase,
            catalog: Arc::new(catalog),
            cache: Arc::new(CatalogCache::new(CATALOG_TTL)),
        }
    }
}

impl<C> Clone for ProvidersState<C> {
    fn clone(&self) -> Self {
        Self {
            usecase: self.usecase.clone(),
            catalog: Arc::clone(&self.catalog),
            cache: Arc::clone(&self.cache),
        }
    }
}

type Viewer = (OrganizationId, String);

/// Providers' catalogs per member, whose own keys count too, kept for `ttl` so
/// the console does not call every provider on each page view. Process-local.
pub struct CatalogCache {
    ttl: Duration,
    entries: Mutex<HashMap<Viewer, (Instant, ModelListing)>>,
}

impl CatalogCache {
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            entries: Mutex::new(HashMap::new()),
        }
    }

    pub fn get(&self, viewer: &Viewer, now: Instant) -> Option<ModelListing> {
        let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries
            .get(viewer)
            .filter(|(stored_at, _)| now.saturating_duration_since(*stored_at) < self.ttl)
            .map(|(_, listing)| listing.clone())
    }

    pub fn put(&self, viewer: Viewer, listing: ModelListing, now: Instant) {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.retain(|_, (stored_at, _)| now.saturating_duration_since(*stored_at) < self.ttl);
        entries.insert(viewer, (now, listing));
    }

    pub fn invalidate(&self, organization_id: OrganizationId) {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(organization, _), _| *organization != organization_id);
    }

    pub fn invalidate_member(&self, viewer: &Viewer) {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(viewer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewer(organization_id: OrganizationId, subject: &str) -> Viewer {
        (organization_id, subject.to_owned())
    }

    #[test]
    fn an_entry_lives_for_the_ttl_and_only_for_its_viewer() {
        let cache = CatalogCache::new(Duration::from_secs(600));
        let (acme, other) = (OrganizationId::new(), OrganizationId::new());
        let start = Instant::now();
        let alice = viewer(acme, "alice");
        cache.put(alice.clone(), ModelListing::default(), start);

        assert!(
            cache
                .get(&alice, start + Duration::from_secs(599))
                .is_some()
        );
        assert!(
            cache
                .get(&alice, start + Duration::from_secs(600))
                .is_none()
        );
        assert!(cache.get(&viewer(acme, "bob"), start).is_none());
        assert!(cache.get(&viewer(other, "alice"), start).is_none());
    }

    #[test]
    fn invalidating_drops_an_organization_or_one_member() {
        let cache = CatalogCache::new(Duration::from_secs(600));
        let (acme, other) = (OrganizationId::new(), OrganizationId::new());
        let now = Instant::now();
        let (alice, bob, carol) = (
            viewer(acme, "alice"),
            viewer(acme, "bob"),
            viewer(other, "carol"),
        );
        for member in [&alice, &bob, &carol] {
            cache.put(member.clone(), ModelListing::default(), now);
        }

        cache.invalidate_member(&alice);
        assert!(cache.get(&alice, now).is_none());
        assert!(cache.get(&bob, now).is_some());

        cache.invalidate(acme);
        assert!(cache.get(&bob, now).is_none());
        assert!(cache.get(&carol, now).is_some());
    }
}
