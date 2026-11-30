mod memory;
pub mod postgres;
mod s3;

use std::time::Duration;

use bytes::Bytes;
use matos_common::CoreError;

pub use memory::MemoryAttachmentStore;
pub use s3::{S3AttachmentStore, S3Config};

use crate::domain::attachment::ports::AttachmentStore;

#[derive(Debug, Clone)]
pub enum AttachmentStorage {
    S3(S3AttachmentStore),
    Memory(MemoryAttachmentStore),
}

impl AttachmentStore for AttachmentStorage {
    async fn put(&self, key: &str, media_type: &str, bytes: Bytes) -> Result<(), CoreError> {
        match self {
            Self::S3(store) => store.put(key, media_type, bytes).await,
            Self::Memory(store) => store.put(key, media_type, bytes).await,
        }
    }

    async fn get(&self, key: &str) -> Result<Bytes, CoreError> {
        match self {
            Self::S3(store) => store.get(key).await,
            Self::Memory(store) => store.get(key).await,
        }
    }

    async fn delete(&self, key: &str) -> Result<(), CoreError> {
        match self {
            Self::S3(store) => store.delete(key).await,
            Self::Memory(store) => store.delete(key).await,
        }
    }

    async fn presign_get(&self, key: &str, ttl: Duration) -> Result<String, CoreError> {
        match self {
            Self::S3(store) => store.presign_get(key, ttl).await,
            Self::Memory(store) => store.presign_get(key, ttl).await,
        }
    }
}

#[derive(Debug)]
pub struct AttachmentSetup {
    pub storage: AttachmentStorage,
    pub hard_max_bytes: u64,
}
