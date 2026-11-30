use std::time::Duration;

use bytes::Bytes;
use matos_common::CoreError;
use object_store::{
    Attribute, Attributes, ObjectStore, ObjectStoreExt, PutOptions, PutPayload,
    aws::{AmazonS3, AmazonS3Builder},
    path::Path,
    signer::Signer,
};

use crate::domain::attachment::ports::AttachmentStore;

#[derive(Clone)]
pub struct S3Config {
    pub endpoint: String,
    pub bucket: String,
    pub access_key: String,
    pub secret_key: String,
    pub region: String,
}

#[derive(Debug, Clone)]
pub struct S3AttachmentStore {
    bucket: AmazonS3,
}

impl S3AttachmentStore {
    pub fn new(config: &S3Config) -> Result<Self, CoreError> {
        let bucket = AmazonS3Builder::new()
            .with_endpoint(&config.endpoint)
            .with_bucket_name(&config.bucket)
            .with_access_key_id(&config.access_key)
            .with_secret_access_key(&config.secret_key)
            .with_region(&config.region)
            .with_allow_http(true)
            .with_virtual_hosted_style_request(false)
            .build()
            .map_err(storage_error)?;
        Ok(Self { bucket })
    }
}

fn storage_error(error: object_store::Error) -> CoreError {
    CoreError::Internal(format!("attachment storage: {error}"))
}

impl AttachmentStore for S3AttachmentStore {
    async fn put(&self, key: &str, media_type: &str, bytes: Bytes) -> Result<(), CoreError> {
        let mut attributes = Attributes::new();
        attributes.insert(Attribute::ContentType, media_type.to_owned().into());
        self.bucket
            .put_opts(
                &Path::from(key),
                PutPayload::from_bytes(bytes),
                PutOptions {
                    attributes,
                    ..PutOptions::default()
                },
            )
            .await
            .map(|_| ())
            .map_err(storage_error)
    }

    async fn get(&self, key: &str) -> Result<Bytes, CoreError> {
        let found = self.bucket.get(&Path::from(key)).await;
        match found {
            Ok(result) => result.bytes().await.map_err(storage_error),
            Err(object_store::Error::NotFound { .. }) => Err(CoreError::NotFound),
            Err(error) => Err(storage_error(error)),
        }
    }

    async fn delete(&self, key: &str) -> Result<(), CoreError> {
        match self.bucket.delete(&Path::from(key)).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(error) => Err(storage_error(error)),
        }
    }

    async fn presign_get(&self, key: &str, ttl: Duration) -> Result<String, CoreError> {
        self.bucket
            .signed_url(http::Method::GET, &Path::from(key), ttl)
            .await
            .map(String::from)
            .map_err(storage_error)
    }
}
