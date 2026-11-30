use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use bytes::Bytes;
use matos_common::CoreError;

use crate::domain::attachment::ports::AttachmentStore;

#[derive(Debug, Clone, Default)]
pub struct MemoryAttachmentStore {
    objects: Arc<Mutex<HashMap<String, Bytes>>>,
    failing_deletes: Arc<AtomicBool>,
}

impl MemoryAttachmentStore {
    pub fn keys(&self) -> Vec<String> {
        self.lock().keys().cloned().collect()
    }

    pub fn fail_deletes(&self, failing: bool) {
        self.failing_deletes.store(failing, Ordering::SeqCst);
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Bytes>> {
        self.objects
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl AttachmentStore for MemoryAttachmentStore {
    async fn put(&self, key: &str, _media_type: &str, bytes: Bytes) -> Result<(), CoreError> {
        self.lock().insert(key.to_owned(), bytes);
        Ok(())
    }

    async fn get(&self, key: &str) -> Result<Bytes, CoreError> {
        self.lock().get(key).cloned().ok_or(CoreError::NotFound)
    }

    async fn delete(&self, key: &str) -> Result<(), CoreError> {
        if self.failing_deletes.load(Ordering::SeqCst) {
            return Err(CoreError::Internal("attachment storage is down".into()));
        }
        self.lock().remove(key);
        Ok(())
    }

    async fn presign_get(&self, key: &str, _ttl: Duration) -> Result<String, CoreError> {
        Ok(format!("memory://{key}"))
    }
}
