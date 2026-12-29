use chrono::{DateTime, Utc};
use matos_common::CoreError;
use uuid::Uuid;

use super::MAX_LIMIT_CENTS;
use crate::domain::run::step::Pricing;

pub const OVERRIDE_REASON_MAX_CHARS: usize = 500;
pub const PAUSE_REASON_BUDGET: &str = "budget";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReservationStatus {
    Reserved,
    Refused,
    Released,
}

impl ReservationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reserved => "reserved",
            Self::Refused => "refused",
            Self::Released => "released",
        }
    }
}

impl TryFrom<&str> for ReservationStatus {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "reserved" => Ok(Self::Reserved),
            "refused" => Ok(Self::Refused),
            "released" => Ok(Self::Released),
            other => Err(CoreError::Internal(format!(
                "unknown reservation status {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetReservation {
    pub id: Uuid,
    pub status: ReservationStatus,
}

/// What a call is expected to cost: the request's bytes as input tokens (four
/// bytes a token, rounded up) plus the whole output allowance.
pub fn estimate(pricing: &Pricing, request_bytes: usize, max_output_tokens: u32) -> i64 {
    let input_tokens = u128::try_from(request_bytes.div_ceil(4)).unwrap_or(u128::MAX);
    let cost = input_tokens.saturating_mul(u128::from(pricing.input_per_million_micros))
        + u128::from(max_output_tokens) * u128::from(pricing.output_per_million_micros);
    i64::try_from(cost.div_ceil(1_000_000)).unwrap_or(i64::MAX)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetOverride {
    pub id: Uuid,
    pub budget_id: Uuid,
    pub extra_cents: i64,
    pub reason: String,
    pub granted_by: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

impl BudgetOverride {
    pub fn grant(
        budget_id: Uuid,
        extra_cents: i64,
        reason: &str,
        granted_by: String,
        now: DateTime<Utc>,
    ) -> Result<Self, CoreError> {
        if !(1..=MAX_LIMIT_CENTS).contains(&extra_cents) {
            return Err(CoreError::Invalid(format!(
                "an override adds between 1 and {MAX_LIMIT_CENTS} cents"
            )));
        }
        let reason = reason.trim();
        if reason.is_empty() || reason.chars().count() > OVERRIDE_REASON_MAX_CHARS {
            return Err(CoreError::Invalid(format!(
                "an override needs a reason of at most {OVERRIDE_REASON_MAX_CHARS} characters"
            )));
        }
        let (_, month_end) = super::month_of(now);
        Ok(Self {
            id: Uuid::now_v7(),
            budget_id,
            extra_cents,
            reason: reason.to_owned(),
            granted_by,
            created_at: now,
            expires_at: month_end,
        })
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn the_estimate_prices_the_request_and_the_whole_output_allowance() {
        let pricing = Pricing {
            input_per_million_micros: 2_000_000,
            output_per_million_micros: 10_000_000,
        };
        assert_eq!(estimate(&pricing, 4_000, 1_000), 2_000 + 10_000);
        assert_eq!(estimate(&pricing, 1, 0), 2);
        assert_eq!(estimate(&pricing, 0, 0), 0);
        assert_eq!(estimate(&Pricing::default(), 4_000, 16_000), 0);
    }

    #[test]
    fn an_override_lasts_until_the_end_of_the_month_and_needs_a_reason() {
        let now = Utc.with_ymd_and_hms(2026, 12, 18, 10, 0, 0).unwrap();
        let granted =
            BudgetOverride::grant(Uuid::now_v7(), 100, "  launch  ", "admin".into(), now).unwrap();
        assert_eq!(granted.reason, "launch");
        assert_eq!(
            granted.expires_at,
            Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap()
        );
        assert!(BudgetOverride::grant(Uuid::now_v7(), 0, "x", "admin".into(), now).is_err());
        assert!(BudgetOverride::grant(Uuid::now_v7(), 5, "  ", "admin".into(), now).is_err());
    }

    #[test]
    fn reservation_statuses_round_trip_through_text() {
        for status in [
            ReservationStatus::Reserved,
            ReservationStatus::Refused,
            ReservationStatus::Released,
        ] {
            assert_eq!(
                ReservationStatus::try_from(status.as_str()).unwrap(),
                status
            );
        }
        assert!(ReservationStatus::try_from("other").is_err());
    }
}
