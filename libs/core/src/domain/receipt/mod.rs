pub mod ports;

use aws_lc_rs::digest;
use chrono::{DateTime, TimeDelta, Utc};
use matos_common::{CoreError, OrganizationId};

/// How long a receipt counts; an older one is treated as absent.
pub const RECEIPT_TTL: TimeDelta = TimeDelta::hours(24);
/// The largest response body a receipt keeps; a larger one is kept empty.
pub const STORED_BODY_MAX_BYTES: usize = 1024 * 1024;

const KEY_MAX_CHARS: usize = 255;

/// The client's `Idempotency-Key`: 1 to 255 visible ASCII characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdempotencyKey(String);

impl TryFrom<&str> for IdempotencyKey {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        if value.is_empty() || value.len() > KEY_MAX_CHARS {
            return Err(CoreError::Invalid(
                "an idempotency key is 1 to 255 characters long".to_owned(),
            ));
        }
        if !value.bytes().all(|byte| (0x21..=0x7E).contains(&byte)) {
            return Err(CoreError::Invalid(
                "an idempotency key only holds visible ASCII characters".to_owned(),
            ));
        }
        Ok(Self(value.to_owned()))
    }
}

impl IdempotencyKey {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// SHA-256 of the method, the path with its query, and the body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestFingerprint([u8; 32]);

impl RequestFingerprint {
    pub fn of(method: &str, path_and_query: &str, body: &[u8]) -> Self {
        let mut input = Vec::with_capacity(method.len() + path_and_query.len() + body.len() + 2);
        input.extend_from_slice(method.as_bytes());
        input.push(b'\n');
        input.extend_from_slice(path_and_query.as_bytes());
        input.push(b'\n');
        input.extend_from_slice(body);
        let hash = digest::digest(&digest::SHA256, &input);
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(hash.as_ref());
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

/// Whose key it is: keys of two subjects never meet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiptScope {
    pub organization_id: OrganizationId,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredResponse {
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExistingReceipt {
    pub fingerprint: RequestFingerprint,
    pub response: Option<StoredResponse>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Start,
    Restart,
    Replay(StoredResponse),
    InProgress,
    Reused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Claim {
    Started,
    Replay(StoredResponse),
    InProgress,
    Reused,
}

/// What to do with a request given the receipt already stored under its key.
pub fn decide(
    existing: Option<ExistingReceipt>,
    fingerprint: &RequestFingerprint,
    now: DateTime<Utc>,
) -> Decision {
    let Some(existing) = existing else {
        return Decision::Start;
    };
    if now - existing.created_at > RECEIPT_TTL {
        return Decision::Restart;
    }
    if existing.fingerprint != *fingerprint {
        return Decision::Reused;
    }
    match existing.response {
        Some(response) => Decision::Replay(response),
        None => Decision::InProgress,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn existing(
        fingerprint: &RequestFingerprint,
        response: Option<StoredResponse>,
        created_at: DateTime<Utc>,
    ) -> ExistingReceipt {
        ExistingReceipt {
            fingerprint: fingerprint.clone(),
            response,
            created_at,
        }
    }

    fn response() -> StoredResponse {
        StoredResponse {
            status: 201,
            content_type: Some("application/json".to_owned()),
            body: b"{}".to_vec(),
        }
    }

    #[test]
    fn a_missing_receipt_starts() {
        let fingerprint = RequestFingerprint::of("POST", "/a", b"x");
        assert_eq!(decide(None, &fingerprint, Utc::now()), Decision::Start);
    }

    #[test]
    fn a_receipt_older_than_the_ttl_counts_as_absent() {
        let now = Utc::now();
        let fingerprint = RequestFingerprint::of("POST", "/a", b"x");
        let old = existing(&fingerprint, Some(response()), now - RECEIPT_TTL * 2);
        assert_eq!(decide(Some(old), &fingerprint, now), Decision::Restart);
        let other = RequestFingerprint::of("POST", "/a", b"y");
        let old = existing(&fingerprint, None, now - RECEIPT_TTL * 2);
        assert_eq!(decide(Some(old), &other, now), Decision::Restart);
    }

    #[test]
    fn a_receipt_inside_the_ttl_still_counts() {
        let now = Utc::now();
        let fingerprint = RequestFingerprint::of("POST", "/a", b"x");
        let recent = existing(
            &fingerprint,
            None,
            now - RECEIPT_TTL + TimeDelta::minutes(1),
        );
        assert_eq!(
            decide(Some(recent), &fingerprint, now),
            Decision::InProgress
        );
    }

    #[test]
    fn another_fingerprint_is_a_reused_key() {
        let now = Utc::now();
        let first = RequestFingerprint::of("POST", "/a", b"x");
        let second = RequestFingerprint::of("POST", "/a", b"y");
        let stored = existing(&first, Some(response()), now);
        assert_eq!(decide(Some(stored), &second, now), Decision::Reused);
    }

    #[test]
    fn a_receipt_without_response_is_in_progress() {
        let now = Utc::now();
        let fingerprint = RequestFingerprint::of("POST", "/a", b"x");
        let stored = existing(&fingerprint, None, now);
        assert_eq!(
            decide(Some(stored), &fingerprint, now),
            Decision::InProgress
        );
    }

    #[test]
    fn a_completed_receipt_replays() {
        let now = Utc::now();
        let fingerprint = RequestFingerprint::of("POST", "/a", b"x");
        let stored = existing(&fingerprint, Some(response()), now);
        assert_eq!(
            decide(Some(stored), &fingerprint, now),
            Decision::Replay(response())
        );
    }

    #[test]
    fn the_fingerprint_covers_method_path_and_body() {
        let base = RequestFingerprint::of("POST", "/a?x=1", b"body");
        assert_eq!(base, RequestFingerprint::of("POST", "/a?x=1", b"body"));
        assert_ne!(base, RequestFingerprint::of("PUT", "/a?x=1", b"body"));
        assert_ne!(base, RequestFingerprint::of("POST", "/a?x=2", b"body"));
        assert_ne!(base, RequestFingerprint::of("POST", "/a?x=1", b"bodz"));
        let round = RequestFingerprint::from_bytes(*base.as_bytes());
        assert_eq!(base, round);
    }

    #[test]
    fn a_key_is_one_to_255_visible_ascii_characters() {
        assert!(IdempotencyKey::try_from("abc-123_~!").is_ok());
        assert!(IdempotencyKey::try_from(&"a".repeat(255)[..]).is_ok());
        assert!(IdempotencyKey::try_from("").is_err());
        assert!(IdempotencyKey::try_from(&"a".repeat(256)[..]).is_err());
        assert!(IdempotencyKey::try_from("a b").is_err());
        assert!(IdempotencyKey::try_from("clé").is_err());
        assert!(IdempotencyKey::try_from("a\u{7f}").is_err());
        assert_eq!(IdempotencyKey::try_from("k").unwrap().as_str(), "k");
    }
}
