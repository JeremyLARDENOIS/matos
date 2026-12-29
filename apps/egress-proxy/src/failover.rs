use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::http::{HeaderMap, StatusCode, header};
use chrono::Utc;
use matos_common::{OrganizationId, ProviderKeyId, RunId};
use matos_core::domain::agent::SecretToken;

use crate::{credentials::Credentials, error::ProxyError, proxy::Proxy};

const DEFAULT_PAUSE: Duration = Duration::from_secs(60);
const REFUSED_PAUSE: Duration = Duration::from_secs(15 * 60);
const MAX_PAUSE: Duration = Duration::from_secs(60 * 60);
const RECORDED_MAX: usize = 10_000;

pub(crate) type Keys = Vec<(ProviderKeyId, SecretToken)>;

#[derive(Default)]
pub(crate) struct Pauses {
    until: Mutex<HashMap<ProviderKeyId, Instant>>,
    recorded: Mutex<HashMap<RunId, ProviderKeyId>>,
}

impl Pauses {
    fn first_use(&self, run_id: RunId, key: ProviderKeyId) -> bool {
        let mut recorded = self.recorded.lock().unwrap_or_else(|e| e.into_inner());
        if recorded.len() >= RECORDED_MAX {
            recorded.clear();
        }
        recorded.insert(run_id, key) != Some(key)
    }

    fn forget_use(&self, run_id: RunId) {
        let mut recorded = self.recorded.lock().unwrap_or_else(|e| e.into_inner());
        recorded.remove(&run_id);
    }

    fn order(&self, keys: Keys, now: Instant) -> Keys {
        let pauses = self.until.lock().unwrap_or_else(|e| e.into_inner());
        let paused = |id: &ProviderKeyId| pauses.get(id).copied().filter(|until| *until > now);
        let (open, mut waiting): (Keys, Keys) =
            keys.into_iter().partition(|(id, _)| paused(id).is_none());
        if open.is_empty() {
            waiting.sort_by_key(|(id, _)| paused(id));
            waiting.truncate(1);
            return waiting;
        }
        open
    }

    fn pause(&self, id: ProviderKeyId, length: Duration, now: Instant) {
        let mut pauses = self.until.lock().unwrap_or_else(|e| e.into_inner());
        pauses.retain(|_, until| *until > now);
        pauses.insert(id, now + length);
    }
}

fn fails_over(status: StatusCode) -> bool {
    matches!(
        status.as_u16(),
        401 | 403 | 429 | 500 | 502 | 503 | 504 | 529
    )
}

fn pause_length(status: StatusCode, headers: &HeaderMap) -> Duration {
    if matches!(status.as_u16(), 401 | 403) {
        return REFUSED_PAUSE;
    }
    retry_after(headers).unwrap_or(DEFAULT_PAUSE).min(MAX_PAUSE)
}

fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    let value = headers.get(header::RETRY_AFTER)?.to_str().ok()?.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let at = chrono::DateTime::parse_from_rfc2822(value).ok()?;
    let wait = at.with_timezone(&Utc) - Utc::now();
    Some(wait.to_std().unwrap_or(Duration::ZERO))
}

/// Sends the request with the first usable key and moves to the next one
/// while the provider refuses or cannot serve it. A response that is not
/// refused, or the last one, is returned unread: nothing is relayed before.
/// A pause is also written to the database, where the other replicas read
/// it, and the key that served is recorded on the run's step.
pub(crate) async fn send<C, F>(
    proxy: &Proxy<C>,
    run_id: RunId,
    organization_id: OrganizationId,
    keys: Keys,
    build: F,
) -> Result<reqwest::Response, ProxyError>
where
    C: Credentials,
    F: Fn(&SecretToken) -> Result<reqwest::RequestBuilder, ProxyError>,
{
    let candidates = proxy.pauses.order(keys, Instant::now());
    let last = candidates.len().saturating_sub(1);
    let mut attempts = candidates.iter().enumerate();
    loop {
        let Some((index, (id, secret))) = attempts.next() else {
            return Err(ProxyError::forbidden(run_id, "no provider key is usable"));
        };
        let upstream = build(secret)?
            .send()
            .await
            .map_err(|error| ProxyError::Upstream(error.without_url().to_string()))?;
        let status = upstream.status();
        tracing::info!(
            run_id = %run_id,
            matos.provider.key_id = %id,
            status = status.as_u16(),
            "provider key used"
        );
        if !fails_over(status) {
            if proxy.pauses.first_use(run_id, *id)
                && let Err(error) = proxy
                    .credentials
                    .record_key(run_id, organization_id, *id)
                    .await
            {
                proxy.pauses.forget_use(run_id);
                tracing::warn!(run_id = %run_id, %error, "the key of the step could not be recorded");
            }
            return Ok(upstream);
        }
        let length = pause_length(status, upstream.headers());
        proxy.pauses.pause(*id, length, Instant::now());
        if let Ok(rest) = chrono::Duration::from_std(length)
            && let Err(error) = proxy
                .credentials
                .pause_key(organization_id, *id, Utc::now() + rest)
                .await
        {
            tracing::warn!(run_id = %run_id, %error, "the key pause could not be shared");
        }
        if index == last {
            return Ok(upstream);
        }
        tracing::warn!(
            run_id = %run_id,
            matos.provider.key_id = %id,
            status = status.as_u16(),
            "provider key refused, trying the next one"
        );
    }
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn key(name: &str) -> (ProviderKeyId, SecretToken) {
        (ProviderKeyId::new(), SecretToken::new(name))
    }

    fn names(keys: &Keys) -> Vec<&str> {
        keys.iter().map(|(_, secret)| secret.expose()).collect()
    }

    #[test]
    fn a_paused_key_is_skipped_until_its_pause_ends() {
        let pauses = Pauses::default();
        let now = Instant::now();
        let (a, b) = (key("a"), key("b"));
        pauses.pause(a.0, Duration::from_secs(30), now);
        let keys = vec![a.clone(), b.clone()];
        assert_eq!(names(&pauses.order(keys.clone(), now)), ["b"]);
        let later = now + Duration::from_secs(31);
        assert_eq!(names(&pauses.order(keys, later)), ["a", "b"]);
    }

    #[test]
    fn with_every_key_paused_the_one_ending_first_is_tried() {
        let pauses = Pauses::default();
        let now = Instant::now();
        let (a, b) = (key("a"), key("b"));
        pauses.pause(a.0, Duration::from_secs(90), now);
        pauses.pause(b.0, Duration::from_secs(30), now);
        assert_eq!(names(&pauses.order(vec![a, b], now)), ["b"]);
    }

    #[test]
    fn retry_after_reads_seconds_and_dates() {
        let mut headers = HeaderMap::new();
        assert_eq!(retry_after(&headers), None);
        headers.insert(header::RETRY_AFTER, HeaderValue::from_static("30"));
        assert_eq!(retry_after(&headers), Some(Duration::from_secs(30)));
        headers.insert(
            header::RETRY_AFTER,
            HeaderValue::from_static("Wed, 21 Oct 2015 07:28:00 GMT"),
        );
        assert_eq!(retry_after(&headers), Some(Duration::ZERO));
        headers.insert(header::RETRY_AFTER, HeaderValue::from_static("soon"));
        assert_eq!(retry_after(&headers), None);
    }

    #[test]
    fn a_refused_key_is_paused_longer_than_a_rate_limited_one() {
        let headers = HeaderMap::new();
        assert_eq!(
            pause_length(StatusCode::TOO_MANY_REQUESTS, &headers),
            DEFAULT_PAUSE
        );
        assert_eq!(
            pause_length(StatusCode::UNAUTHORIZED, &headers),
            REFUSED_PAUSE
        );
        assert_eq!(pause_length(StatusCode::FORBIDDEN, &headers), REFUSED_PAUSE);
    }

    #[test]
    fn only_the_listed_statuses_fail_over() {
        for status in [401, 403, 429, 500, 502, 503, 504, 529] {
            assert!(
                fails_over(StatusCode::from_u16(status).unwrap()),
                "{status}"
            );
        }
        for status in [200, 400, 404, 413, 422, 501] {
            assert!(
                !fails_over(StatusCode::from_u16(status).unwrap()),
                "{status}"
            );
        }
    }
}
