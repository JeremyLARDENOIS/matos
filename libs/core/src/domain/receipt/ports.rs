use chrono::{DateTime, Utc};
use matos_common::CoreError;

use super::{Claim, IdempotencyKey, ReceiptScope, RequestFingerprint, StoredResponse};

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait ReceiptRepository: Send {
    /// Takes the key for the request, or says what the receipt already
    /// stored under it means for the request.
    fn claim(
        &mut self,
        scope: &ReceiptScope,
        key: &IdempotencyKey,
        fingerprint: &RequestFingerprint,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<Claim, CoreError>> + Send;

    fn complete(
        &mut self,
        scope: &ReceiptScope,
        key: &IdempotencyKey,
        response: &StoredResponse,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Drops a claim that has no response yet, so the key can be used again.
    fn release(
        &mut self,
        scope: &ReceiptScope,
        key: &IdempotencyKey,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Deletes the receipts created before `before`; the number deleted.
    fn purge(
        &mut self,
        before: DateTime<Utc>,
    ) -> impl Future<Output = Result<u64, CoreError>> + Send;
}
