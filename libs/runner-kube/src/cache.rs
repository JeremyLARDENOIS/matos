use std::{
    collections::BTreeMap,
    future::Future,
    num::NonZeroU16,
    time::{Duration, Instant},
};

use k8s_openapi::{
    api::core::v1::{PersistentVolumeClaim, PersistentVolumeClaimSpec, VolumeResourceRequirements},
    apimachinery::pkg::{api::resource::Quantity, apis::meta::v1::ObjectMeta},
};
use matos_core::domain::execution::RepositoryRef;

use crate::{config::CacheConfig, manifest::PART_OF_LABEL};

pub const CACHE_LABEL: &str = "matos.dev/cache";
pub const REPOSITORY_ANNOTATION: &str = "matos.dev/repository";
const NAME_PREFIX: &str = "matos-cache-";
const MAX_NAME_LEN: usize = 63;
const HASH_LEN: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheClaim(String);

impl CacheClaim {
    pub fn of(repository: &RepositoryRef) -> Self {
        let key = format!("{}/{}", repository.owner(), repository.name()).to_lowercase();
        let hash = format!("{:08x}", fnv1a(key.as_bytes()) & 0xffff_ffff);
        let room = MAX_NAME_LEN - NAME_PREFIX.len() - 1 - HASH_LEN;
        let slug = slug(&key);
        let slug = slug[..slug.len().min(room)].trim_end_matches('-');
        if slug.is_empty() {
            Self(format!("{NAME_PREFIX}{hash}"))
        } else {
            Self(format!("{NAME_PREFIX}{slug}-{hash}"))
        }
    }

    pub fn name(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CacheMount<'a> {
    pub claim: &'a CacheClaim,
    pub slots: NonZeroU16,
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn slug(key: &str) -> String {
    let mapped: String = key
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                '-'
            }
        })
        .collect();
    let mut slug = String::with_capacity(mapped.len());
    for c in mapped.chars() {
        if c != '-' || !slug.ends_with('-') {
            slug.push(c);
        }
    }
    slug.trim_matches('-').to_owned()
}

pub fn build_claim(
    config: &CacheConfig,
    namespace: &str,
    repository: &RepositoryRef,
) -> PersistentVolumeClaim {
    let claim = CacheClaim::of(repository);
    PersistentVolumeClaim {
        metadata: ObjectMeta {
            name: Some(claim.name().to_owned()),
            namespace: Some(namespace.to_owned()),
            labels: Some(BTreeMap::from([
                (PART_OF_LABEL.to_owned(), "matos".to_owned()),
                (CACHE_LABEL.to_owned(), "build".to_owned()),
            ])),
            annotations: Some(BTreeMap::from([(
                REPOSITORY_ANNOTATION.to_owned(),
                format!("{}/{}", repository.owner(), repository.name()),
            )])),
            ..Default::default()
        },
        spec: Some(PersistentVolumeClaimSpec {
            access_modes: Some(vec!["ReadWriteMany".to_owned()]),
            storage_class_name: Some(config.storage_class.clone()),
            resources: Some(VolumeResourceRequirements {
                requests: Some(BTreeMap::from([(
                    "storage".to_owned(),
                    Quantity(config.size.clone()),
                )])),
                ..Default::default()
            }),
            ..Default::default()
        }),
        status: None,
    }
}

pub fn is_bound(claim: &PersistentVolumeClaim) -> bool {
    claim
        .status
        .as_ref()
        .and_then(|status| status.phase.as_deref())
        == Some("Bound")
}

#[derive(Debug, thiserror::Error)]
pub enum CacheUnavailable {
    #[error("the claim was not bound after {0:?}")]
    NotBound(Duration),

    #[error("the claim exists and is not bound")]
    Unbound,

    #[error("kubernetes request failed: {0}")]
    Kube(#[from] kube::Error),
}

pub async fn await_bound<F, Fut>(
    timeout: Duration,
    interval: Duration,
    mut fetch: F,
) -> Result<(), CacheUnavailable>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<PersistentVolumeClaim, kube::Error>>,
{
    let started = Instant::now();
    loop {
        if is_bound(&fetch().await?) {
            return Ok(());
        }
        if started.elapsed() >= timeout {
            return Err(CacheUnavailable::NotBound(timeout));
        }
        tokio::time::sleep(interval).await;
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use k8s_openapi::api::core::v1::PersistentVolumeClaimStatus;

    use super::*;

    fn repository(value: &str) -> RepositoryRef {
        value.parse().unwrap()
    }

    fn name_of(value: &str) -> String {
        CacheClaim::of(&repository(value)).name().to_owned()
    }

    fn dns_label(name: &str) -> bool {
        let bytes = name.as_bytes();
        !bytes.is_empty()
            && bytes
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
            && bytes[0] != b'-'
            && bytes[bytes.len() - 1] != b'-'
    }

    fn config() -> CacheConfig {
        CacheConfig {
            storage_class: "longhorn".to_owned(),
            size: "30Gi".to_owned(),
            slots: NonZeroU16::new(2).unwrap(),
            bind_timeout: Duration::from_secs(60),
        }
    }

    fn with_phase(phase: Option<&str>) -> PersistentVolumeClaim {
        PersistentVolumeClaim {
            status: Some(PersistentVolumeClaimStatus {
                phase: phase.map(str::to_owned),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn the_claim_name_is_pinned() {
        assert_eq!(name_of("ferris/matos"), "matos-cache-ferris-matos-a77bcd1f");
    }

    #[test]
    fn the_claim_name_is_a_dns_label_within_63_characters() {
        let long = format!("{}/{}", "O".repeat(39), "n".repeat(100));
        for value in [
            "ferris/matos",
            "a.b/c",
            "_x_/_y_",
            "Ferris-Labs/My_Repo.rs",
            long.as_str(),
        ] {
            let name = name_of(value);
            assert!(name.len() <= 63, "{name}");
            assert!(dns_label(&name), "{name}");
        }
        assert_eq!(name_of(&long).len(), 63);
    }

    #[test]
    fn truncation_never_leaves_a_dash_before_the_hash() {
        let name = name_of(&format!("{}-/x", "a".repeat(41)));
        assert!(dns_label(&name), "{name}");
        assert!(!name.contains("--"), "{name}");
    }

    #[test]
    fn the_claim_name_ignores_the_case() {
        assert_eq!(name_of("Ferris/Matos"), name_of("ferris/matos"));
    }

    #[test]
    fn two_repositories_get_two_claims() {
        assert_ne!(name_of("ferris/matos"), name_of("ferris/autharie"));
        assert_ne!(name_of("a.b/c"), name_of("a-b/c"));
        assert_ne!(name_of("a/b-c"), name_of("a-b/c"));
    }

    #[test]
    fn the_claim_has_the_expected_fields() {
        let claim = build_claim(&config(), "matos-tasks", &repository("Ferris/Matos"));
        assert_eq!(
            claim.metadata.name.as_deref(),
            Some(name_of("ferris/matos").as_str())
        );
        assert_eq!(claim.metadata.namespace.as_deref(), Some("matos-tasks"));
        let labels = claim.metadata.labels.unwrap();
        assert_eq!(labels[PART_OF_LABEL], "matos");
        assert_eq!(labels["matos.dev/cache"], "build");
        assert_eq!(
            claim.metadata.annotations.unwrap()["matos.dev/repository"],
            "Ferris/Matos"
        );
        let spec = claim.spec.unwrap();
        assert_eq!(spec.access_modes.unwrap(), ["ReadWriteMany"]);
        assert_eq!(spec.storage_class_name.as_deref(), Some("longhorn"));
        assert_eq!(
            spec.resources.unwrap().requests.unwrap()["storage"].0,
            "30Gi"
        );
    }

    #[test]
    fn only_the_bound_phase_counts_as_bound() {
        assert!(is_bound(&with_phase(Some("Bound"))));
        assert!(!is_bound(&with_phase(Some("Pending"))));
        assert!(!is_bound(&with_phase(Some("Lost"))));
        assert!(!is_bound(&with_phase(None)));
        assert!(!is_bound(&PersistentVolumeClaim::default()));
    }

    #[tokio::test]
    async fn a_claim_that_binds_in_time_is_used() {
        let calls = Cell::new(0);
        let result = await_bound(Duration::from_secs(5), Duration::from_millis(1), || {
            calls.set(calls.get() + 1);
            let phase = if calls.get() < 3 { "Pending" } else { "Bound" };
            std::future::ready(Ok(with_phase(Some(phase))))
        })
        .await;
        assert!(result.is_ok());
        assert_eq!(calls.get(), 3);
    }

    #[tokio::test]
    async fn a_claim_that_stays_pending_falls_back_after_the_timeout() {
        let result = await_bound(Duration::from_millis(30), Duration::from_millis(5), || {
            std::future::ready(Ok(with_phase(Some("Pending"))))
        })
        .await;
        assert!(matches!(result, Err(CacheUnavailable::NotBound(_))));
    }

    #[tokio::test]
    async fn a_kubernetes_error_falls_back_at_once() {
        let calls = Cell::new(0);
        let result = await_bound(Duration::from_secs(5), Duration::from_millis(1), || {
            calls.set(calls.get() + 1);
            std::future::ready(Err(kube::Error::LinesCodecMaxLineLengthExceeded))
        })
        .await;
        assert!(matches!(result, Err(CacheUnavailable::Kube(_))));
        assert_eq!(calls.get(), 1);
    }
}
