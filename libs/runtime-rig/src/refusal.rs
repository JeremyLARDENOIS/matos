use std::time::Duration;

use chrono::{DateTime, Utc};
use matos_common::{CoreError, UnavailableReason};
use rig_agent::run::PromptError;

const RETRY_AFTER: &str = "retry-after";

pub(crate) fn unavailable(
    status: u16,
    body: &str,
    retry_after: Option<Duration>,
) -> Option<CoreError> {
    let reason = match status {
        429 => UnavailableReason::RateLimited,
        529 => UnavailableReason::Overloaded,
        401 | 403 => UnavailableReason::Unauthorized,
        500 | 502 | 503 | 504 => UnavailableReason::Upstream,
        _ if status >= 400 && body.contains("overloaded_error") => UnavailableReason::Overloaded,
        _ => return None,
    };
    tracing::warn!(status, %reason, ?retry_after, "the provider is not serving this key");
    Some(CoreError::Unavailable {
        reason,
        retry_after,
    })
}

pub(crate) fn of_prompt(error: &PromptError) -> Option<CoreError> {
    let status = error.provider_response_status()?;
    let retry_after = error.provider_response_headers().and_then(retry_after);
    unavailable(
        status.as_u16(),
        error.provider_response_body().unwrap_or_default(),
        retry_after,
    )
}

pub(crate) fn retry_after(headers: &http::HeaderMap) -> Option<Duration> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?;
    parse_retry_after(value, Utc::now())
}

pub(crate) fn parse_retry_after(value: &str, now: DateTime<Utc>) -> Option<Duration> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let date = DateTime::parse_from_rfc2822(value).ok()?;
    Some(
        date.with_timezone(&Utc)
            .signed_duration_since(now)
            .to_std()
            .unwrap_or_default(),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn reason(error: Option<CoreError>) -> (UnavailableReason, Option<Duration>) {
        match error {
            Some(CoreError::Unavailable {
                reason,
                retry_after,
            }) => (reason, retry_after),
            other => panic!("expected an unavailable error, got {other:?}"),
        }
    }

    #[test]
    fn statuses_map_to_the_reason_a_key_is_set_aside() {
        let wait = Some(Duration::from_secs(30));
        assert_eq!(
            reason(unavailable(429, "{}", wait)),
            (UnavailableReason::RateLimited, wait)
        );
        assert_eq!(
            reason(unavailable(529, "{}", None)),
            (UnavailableReason::Overloaded, None)
        );
        assert_eq!(
            reason(unavailable(
                400,
                r#"{"error":{"type":"overloaded_error"}}"#,
                None
            )),
            (UnavailableReason::Overloaded, None)
        );
        for status in [401, 403] {
            assert_eq!(
                reason(unavailable(status, "{}", None)).0,
                UnavailableReason::Unauthorized
            );
        }
        for status in [500, 502, 503, 504] {
            assert_eq!(
                reason(unavailable(status, "{}", None)).0,
                UnavailableReason::Upstream
            );
        }
    }

    #[test]
    fn other_statuses_are_not_a_refusal_of_the_key() {
        for status in [400, 404, 408, 409, 422, 501, 505, 599] {
            assert!(unavailable(status, "{}", None).is_none(), "{status}");
        }
    }

    #[test]
    fn retry_after_is_seconds_or_an_http_date() {
        let now = Utc.with_ymd_and_hms(2026, 12, 19, 10, 0, 0).unwrap();
        assert_eq!(parse_retry_after("30", now), Some(Duration::from_secs(30)));
        assert_eq!(parse_retry_after(" 7 ", now), Some(Duration::from_secs(7)));
        assert_eq!(
            parse_retry_after("Sat, 19 Dec 2026 10:01:30 GMT", now),
            Some(Duration::from_secs(90))
        );
        assert_eq!(
            parse_retry_after("Sat, 19 Dec 2026 09:00:00 GMT", now),
            Some(Duration::ZERO)
        );
        assert_eq!(parse_retry_after("soon", now), None);
        assert_eq!(parse_retry_after("", now), None);
    }

    #[test]
    fn a_missing_header_gives_no_delay() {
        let mut headers = http::HeaderMap::new();
        assert_eq!(retry_after(&headers), None);
        headers.insert("retry-after", "12".parse().unwrap());
        assert_eq!(retry_after(&headers), Some(Duration::from_secs(12)));
    }
}
