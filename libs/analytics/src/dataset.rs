use std::{path::Path as FsPath, sync::Arc};

use chrono::NaiveDate;
use datafusion::execution::object_store::ObjectStoreUrl;
use matos_args::S3Settings;
use object_store_datafusion::{
    ObjectStore, aws::AmazonS3Builder, local::LocalFileSystem, path::Path,
};
use uuid::Uuid;

use crate::AnalyticsError;

#[derive(Debug, Clone, clap::Args)]
pub struct AnalyticsArgs {
    #[arg(
        long = "analytics-uri",
        env = "ANALYTICS_URI",
        default_value = "./data/analytics"
    )]
    pub uri: String,
}

#[derive(Debug, Clone)]
pub struct Dataset {
    store: Arc<dyn ObjectStore>,
    url: String,
    prefix: Path,
}

impl Dataset {
    pub fn parse(uri: &str, s3: Option<&S3Settings>) -> Result<Self, AnalyticsError> {
        if let Some(location) = uri.strip_prefix("s3://") {
            let (bucket, prefix) = location.split_once('/').unwrap_or((location, ""));
            if bucket.is_empty() {
                return Err(AnalyticsError::UnsupportedUri(uri.to_owned()));
            }
            let settings = s3.ok_or_else(|| AnalyticsError::MissingS3Settings(uri.to_owned()))?;
            let store = AmazonS3Builder::new()
                .with_endpoint(&settings.endpoint)
                .with_bucket_name(bucket)
                .with_access_key_id(&settings.access_key)
                .with_secret_access_key(&settings.secret_key)
                .with_region(&settings.region)
                .with_allow_http(true)
                .with_virtual_hosted_style_request(false)
                .build()?;
            return Ok(Self {
                store: Arc::new(store),
                url: format!("s3://{bucket}/"),
                prefix: Path::from(prefix),
            });
        }
        let path = match uri.strip_prefix("file://") {
            Some(path) => path,
            None if uri.contains("://") => {
                return Err(AnalyticsError::UnsupportedUri(uri.to_owned()));
            }
            None => uri,
        };
        let absolute = std::path::absolute(FsPath::new(path))?;
        let prefix = Path::from_absolute_path(&absolute)
            .map_err(|error| AnalyticsError::Store(error.into()))?;
        Ok(Self {
            store: Arc::new(LocalFileSystem::new()),
            url: "file:///".to_owned(),
            prefix,
        })
    }

    pub fn from_store(store: Arc<dyn ObjectStore>, url: &str, prefix: &str) -> Self {
        let url = if url.ends_with('/') {
            url.to_owned()
        } else {
            format!("{url}/")
        };
        Self {
            store,
            url,
            prefix: Path::from(prefix),
        }
    }

    pub fn store(&self) -> &Arc<dyn ObjectStore> {
        &self.store
    }

    pub fn store_url(&self) -> Result<ObjectStoreUrl, AnalyticsError> {
        Ok(ObjectStoreUrl::parse(&self.url)?)
    }

    pub fn organization_path(&self, organization_id: Uuid) -> Path {
        self.prefix
            .clone()
            .join("events")
            .join(format!("organization_id={organization_id}"))
    }

    pub fn partition_path(&self, organization_id: Uuid, date: NaiveDate) -> Path {
        self.organization_path(organization_id)
            .join(format!("date={date}"))
    }

    pub fn organization_url(&self, organization_id: Uuid) -> String {
        format!("{}{}/", self.url, self.organization_path(organization_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s3() -> S3Settings {
        S3Settings {
            endpoint: "http://localhost:4140".into(),
            bucket: "ignored".into(),
            access_key: "k".into(),
            secret_key: "s".into(),
            region: "us-east-1".into(),
        }
    }

    #[test]
    fn local_paths_and_file_urls_are_accepted() {
        let relative = Dataset::parse("./data/analytics", None).unwrap();
        assert!(relative.organization_path(Uuid::nil()).as_ref().ends_with(
            "data/analytics/events/organization_id=00000000-0000-0000-0000-000000000000"
        ));
        let url = Dataset::parse("file:///var/analytics", None).unwrap();
        assert_eq!(
            url.organization_url(Uuid::nil()),
            "file:///var/analytics/events/organization_id=00000000-0000-0000-0000-000000000000/"
        );
    }

    #[test]
    fn s3_uris_parse_with_settings_and_fail_without() {
        let dataset = Dataset::parse("s3://bucket/analytics/v1", Some(&s3())).unwrap();
        assert_eq!(
            dataset.organization_url(Uuid::nil()),
            "s3://bucket/analytics/v1/events/organization_id=00000000-0000-0000-0000-000000000000/"
        );
        assert!(Dataset::parse("s3://bucket", Some(&s3())).is_ok());
        assert!(matches!(
            Dataset::parse("s3://bucket/analytics", None),
            Err(AnalyticsError::MissingS3Settings(_))
        ));
        assert!(matches!(
            Dataset::parse("s3:///analytics", Some(&s3())),
            Err(AnalyticsError::UnsupportedUri(_))
        ));
    }

    #[test]
    fn other_schemes_are_refused() {
        assert!(matches!(
            Dataset::parse("gs://bucket/analytics", Some(&s3())),
            Err(AnalyticsError::UnsupportedUri(_))
        ));
    }

    #[test]
    fn partitions_are_hive_style() {
        let org = Uuid::nil();
        let path = Dataset::parse("/d", None)
            .unwrap()
            .partition_path(org, NaiveDate::from_ymd_opt(2026, 10, 17).unwrap());
        assert_eq!(
            path.to_string(),
            format!("d/events/organization_id={org}/date=2026-10-17")
        );
    }
}
