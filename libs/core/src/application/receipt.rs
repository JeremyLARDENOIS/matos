use chrono::{DateTime, Utc};
use matos_common::CoreError;
use matos_macros::transactional;

use super::MatosUseCase;
use crate::domain::receipt::{
    Claim, IdempotencyKey, ReceiptScope, RequestFingerprint, StoredResponse,
    ports::ReceiptRepository,
};

impl MatosUseCase {
    /// Takes an idempotency key for a request. The claim is committed at
    /// once, so a concurrent request with the same key sees it in progress.
    #[transactional(receipt)]
    pub async fn claim_receipt(
        &self,
        scope: &ReceiptScope,
        key: &IdempotencyKey,
        fingerprint: &RequestFingerprint,
        now: DateTime<Utc>,
    ) -> Result<Claim, CoreError> {
        let mut receipt_repository = receipt_repository;
        receipt_repository.claim(scope, key, fingerprint, now).await
    }

    #[transactional(receipt)]
    pub async fn complete_receipt(
        &self,
        scope: &ReceiptScope,
        key: &IdempotencyKey,
        response: &StoredResponse,
        now: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let mut receipt_repository = receipt_repository;
        receipt_repository.complete(scope, key, response, now).await
    }

    #[transactional(receipt)]
    pub async fn release_receipt(
        &self,
        scope: &ReceiptScope,
        key: &IdempotencyKey,
    ) -> Result<(), CoreError> {
        let mut receipt_repository = receipt_repository;
        receipt_repository.release(scope, key).await
    }

    /// Deletes the receipts created before `before`; the number deleted.
    #[transactional(receipt)]
    pub async fn purge_receipts(&self, before: DateTime<Utc>) -> Result<u64, CoreError> {
        let mut receipt_repository = receipt_repository;
        receipt_repository.purge(before).await
    }
}
