use chrono::{DateTime, Utc};
use matos_common::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Currency {
    Usd,
    Eur,
    Gbp,
    Chf,
    Cad,
}

impl Currency {
    pub fn code(self) -> &'static str {
        match self {
            Self::Usd => "USD",
            Self::Eur => "EUR",
            Self::Gbp => "GBP",
            Self::Chf => "CHF",
            Self::Cad => "CAD",
        }
    }

    pub fn parse(code: &str) -> Result<Self, CoreError> {
        match code {
            "USD" => Ok(Self::Usd),
            "EUR" => Ok(Self::Eur),
            "GBP" => Ok(Self::Gbp),
            "CHF" => Ok(Self::Chf),
            "CAD" => Ok(Self::Cad),
            other => Err(CoreError::Invalid(format!("unsupported currency {other}"))),
        }
    }
}

const MIN_RATE: f64 = 0.000_001;
const MAX_RATE: f64 = 999_999_999_999.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrganizationCurrency {
    pub currency: Currency,
    pub usd_rate: f64,
    pub updated_at: Option<DateTime<Utc>>,
}

impl OrganizationCurrency {
    pub fn checked(currency: Currency, usd_rate: f64) -> Result<Self, CoreError> {
        let usd_rate = if currency == Currency::Usd {
            1.0
        } else {
            usd_rate
        };
        if !usd_rate.is_finite() || !(MIN_RATE..=MAX_RATE).contains(&usd_rate) {
            return Err(CoreError::Invalid(
                "the exchange rate must be a positive number".into(),
            ));
        }
        Ok(Self {
            currency,
            usd_rate,
            updated_at: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usd_forces_the_rate_to_one() {
        let money = OrganizationCurrency::checked(Currency::Usd, 0.0).unwrap();
        assert_eq!(money.usd_rate, 1.0);
    }

    #[test]
    fn a_rate_of_zero_or_less_is_refused() {
        for rate in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(matches!(
                OrganizationCurrency::checked(Currency::Eur, rate),
                Err(CoreError::Invalid(_))
            ));
        }
    }

    #[test]
    fn a_positive_rate_is_kept() {
        let money = OrganizationCurrency::checked(Currency::Eur, 0.9).unwrap();
        assert_eq!(money.usd_rate, 0.9);
    }

    #[test]
    fn an_unknown_code_is_refused() {
        assert!(Currency::parse("JPY").is_err());
        assert_eq!(Currency::parse("CHF").unwrap(), Currency::Chf);
    }
}
