use std::{
    sync::{Mutex, PoisonError},
    time::Duration,
};

use matos_common::{ProviderKeyId, UnavailableReason};
use serde_json::{Value, json};

use crate::domain::provider::SkippedKey;

const DEFAULT_COOL_DOWN: Duration = Duration::from_secs(60);
const UNAUTHORIZED_COOL_DOWN: Duration = Duration::from_secs(15 * 60);
const LONGEST_COOL_DOWN: Duration = Duration::from_secs(24 * 60 * 60);

pub fn cool_down(reason: UnavailableReason, retry_after: Option<Duration>) -> Duration {
    retry_after
        .unwrap_or(match reason {
            UnavailableReason::Unauthorized => UNAUTHORIZED_COOL_DOWN,
            _ => DEFAULT_COOL_DOWN,
        })
        .min(LONGEST_COOL_DOWN)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepKeys {
    pub used: Option<ProviderKeyId>,
    pub skipped: Vec<SkippedKey>,
}

impl StepKeys {
    pub fn skipped_json(&self) -> Option<Value> {
        (!self.skipped.is_empty()).then(|| {
            Value::Array(
                self.skipped
                    .iter()
                    .map(|skipped| json!({ "key_id": skipped.key.0, "reason": skipped.reason.as_str() }))
                    .collect(),
            )
        })
    }
}

#[derive(Debug, Default)]
pub struct KeyTrail(Mutex<StepKeys>);

impl KeyTrail {
    pub fn served_by(&self, key: ProviderKeyId) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .used
            .get_or_insert(key);
    }

    pub fn set_aside(&self, key: ProviderKeyId, reason: UnavailableReason) {
        let mut keys = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if keys.skipped.iter().all(|skipped| skipped.key != key) {
            keys.skipped.push(SkippedKey { key, reason });
        }
    }

    pub fn keys(&self) -> StepKeys {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_rests_for_the_retry_after_else_a_minute_else_a_quarter_hour_when_refused() {
        let wait = Some(Duration::from_secs(30));
        assert_eq!(
            cool_down(UnavailableReason::RateLimited, wait),
            Duration::from_secs(30)
        );
        assert_eq!(
            cool_down(UnavailableReason::Overloaded, None),
            Duration::from_secs(60)
        );
        assert_eq!(
            cool_down(UnavailableReason::Upstream, None),
            Duration::from_secs(60)
        );
        assert_eq!(
            cool_down(UnavailableReason::Unauthorized, None),
            Duration::from_secs(900)
        );
        assert_eq!(
            cool_down(UnavailableReason::RateLimited, Some(Duration::MAX)),
            LONGEST_COOL_DOWN
        );
    }

    #[test]
    fn the_trail_keeps_the_first_server_and_each_skipped_key_once() {
        let (first, second) = (ProviderKeyId::new(), ProviderKeyId::new());
        let trail = KeyTrail::default();
        trail.set_aside(first, UnavailableReason::RateLimited);
        trail.set_aside(first, UnavailableReason::Overloaded);
        trail.served_by(second);
        trail.served_by(first);

        let keys = trail.keys();
        assert_eq!(keys.used, Some(second));
        assert_eq!(
            keys.skipped,
            [SkippedKey {
                key: first,
                reason: UnavailableReason::RateLimited
            }]
        );
        assert_eq!(
            keys.skipped_json(),
            Some(json!([{ "key_id": first.0, "reason": "rate_limited" }]))
        );
        assert_eq!(StepKeys::default().skipped_json(), None);
    }
}
