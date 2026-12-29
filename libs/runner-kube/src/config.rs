use std::{collections::BTreeMap, num::NonZeroU16, time::Duration};

use k8s_openapi::{
    api::core::v1::ResourceRequirements, apimachinery::pkg::api::resource::Quantity,
};

pub const DEFAULT_NAMESPACE: &str = "matos-tasks";
pub const DEFAULT_TTL_SECONDS: i32 = 1800;
pub const EPHEMERAL_STORAGE: &str = "6Gi";

/// Size limits of the task pod's writable directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskVolumes {
    pub workspace: String,
    pub tmp: String,
    pub home: String,
}

impl Default for TaskVolumes {
    fn default() -> Self {
        Self {
            workspace: "4Gi".to_owned(),
            tmp: "1Gi".to_owned(),
            home: "1Gi".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheConfig {
    pub storage_class: String,
    pub size: String,
    pub slots: NonZeroU16,
    pub bind_timeout: Duration,
}

#[derive(Debug, Clone)]
pub struct KubeRunnerConfig {
    pub namespace: String,
    pub image: String,
    pub codex_image: Option<String>,
    pub antigravity_image: Option<String>,
    pub mistral_vibe_image: Option<String>,
    pub proxy_base_url: String,
    pub resources: ResourceRequirements,
    pub volumes: TaskVolumes,
    pub ttl_seconds_after_finished: i32,
    pub command: Option<Vec<String>>,
    pub cache: Option<CacheConfig>,
}

impl KubeRunnerConfig {
    /// Host and port of the credentials proxy, which the pod can only reach
    /// through a pinned address.
    pub fn proxy_endpoint(&self) -> Option<(String, u16)> {
        let (scheme, rest) = self.proxy_base_url.split_once("://")?;
        let authority = rest.split('/').next()?;
        let authority = authority.rsplit('@').next()?;
        let default_port = if scheme == "https" { 443 } else { 80 };
        match authority.rsplit_once(':') {
            Some((host, port)) if !host.is_empty() && !host.ends_with(':') => {
                Some((host.to_owned(), port.parse().ok()?))
            }
            _ if !authority.is_empty() => Some((authority.to_owned(), default_port)),
            _ => None,
        }
    }

    pub fn with_limits(self, cpu: &str, memory: &str) -> Self {
        self.with_limit("cpu", cpu).with_limit("memory", memory)
    }

    /// `total` bounds the pod's ephemeral storage, the directories included.
    pub fn with_storage(self, total: &str, workspace: &str, tmp: &str) -> Self {
        let mut config = self.with_limit("ephemeral-storage", total);
        config.volumes.workspace = workspace.to_owned();
        config.volumes.tmp = tmp.to_owned();
        config
    }

    fn with_limit(mut self, resource: &str, quantity: &str) -> Self {
        self.resources
            .limits
            .get_or_insert_with(BTreeMap::new)
            .insert(resource.to_owned(), Quantity(quantity.to_owned()));
        self
    }

    pub fn with_cache(mut self, cache: Option<CacheConfig>) -> Self {
        self.cache = cache;
        self
    }

    pub fn with_codex_image(mut self, image: Option<String>) -> Self {
        self.codex_image = image;
        self
    }

    pub fn with_antigravity_image(mut self, image: Option<String>) -> Self {
        self.antigravity_image = image;
        self
    }

    pub fn with_mistral_vibe_image(mut self, image: Option<String>) -> Self {
        self.mistral_vibe_image = image;
        self
    }

    pub fn new(image: impl Into<String>, proxy_base_url: impl Into<String>) -> Self {
        Self {
            namespace: DEFAULT_NAMESPACE.to_owned(),
            image: image.into(),
            codex_image: None,
            antigravity_image: None,
            mistral_vibe_image: None,
            proxy_base_url: proxy_base_url.into().trim_end_matches('/').to_owned(),
            resources: default_resources(),
            volumes: TaskVolumes::default(),
            ttl_seconds_after_finished: DEFAULT_TTL_SECONDS,
            command: None,
            cache: None,
        }
    }
}

fn with_default_storage(mut limits: BTreeMap<String, Quantity>) -> BTreeMap<String, Quantity> {
    limits.insert(
        "ephemeral-storage".to_owned(),
        Quantity(EPHEMERAL_STORAGE.to_owned()),
    );
    limits
}

fn default_resources() -> ResourceRequirements {
    let quantities = |cpu: &str, memory: &str| {
        BTreeMap::from([
            ("cpu".to_owned(), Quantity(cpu.to_owned())),
            ("memory".to_owned(), Quantity(memory.to_owned())),
        ])
    };
    ResourceRequirements {
        requests: Some(quantities("250m", "512Mi")),
        limits: Some(with_default_storage(quantities("2", "2Gi"))),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_spec() {
        let config = KubeRunnerConfig::new("matos-executor:dev", "http://proxy:4130/");
        assert_eq!(config.namespace, "matos-tasks");
        assert_eq!(config.ttl_seconds_after_finished, 1800);
        assert_eq!(config.proxy_base_url, "http://proxy:4130");
        let limits = config.resources.limits.unwrap();
        assert_eq!(limits["ephemeral-storage"].0, "6Gi");
        assert!(config.cache.is_none());
    }

    #[test]
    fn limits_replace_cpu_and_memory_and_keep_the_storage_limit() {
        let config = KubeRunnerConfig::new("i", "http://proxy:4130").with_limits("4", "8Gi");
        let limits = config.resources.limits.unwrap();
        assert_eq!(limits["cpu"].0, "4");
        assert_eq!(limits["memory"].0, "8Gi");
        assert_eq!(limits["ephemeral-storage"].0, "6Gi");
        assert_eq!(config.resources.requests.unwrap()["memory"].0, "512Mi");
    }

    #[test]
    fn storage_sets_the_ephemeral_limit_and_the_directory_sizes_in_any_order() {
        let config = KubeRunnerConfig::new("i", "http://proxy:4130")
            .with_storage("18Gi", "12Gi", "4Gi")
            .with_limits("4", "8Gi");
        let limits = config.resources.limits.unwrap();
        assert_eq!(limits["ephemeral-storage"].0, "18Gi");
        assert_eq!(limits["memory"].0, "8Gi");
        assert_eq!(config.volumes.workspace, "12Gi");
        assert_eq!(config.volumes.tmp, "4Gi");
        assert_eq!(config.volumes.home, "1Gi");
    }

    #[test]
    fn the_proxy_endpoint_is_read_from_its_url() {
        let endpoint = |url: &str| KubeRunnerConfig::new("i", url).proxy_endpoint();
        assert_eq!(
            endpoint("http://matos-egress-proxy.matos.svc:4130"),
            Some(("matos-egress-proxy.matos.svc".to_owned(), 4130))
        );
        assert_eq!(
            endpoint("http://proxy/path"),
            Some(("proxy".to_owned(), 80))
        );
        assert_eq!(endpoint("https://proxy"), Some(("proxy".to_owned(), 443)));
        assert_eq!(endpoint("proxy:4130"), None);
        assert_eq!(endpoint("http://"), None);
    }
}
