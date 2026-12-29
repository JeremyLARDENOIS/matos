pub mod ports;
pub mod service;

use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Duration, Utc};
use matos_common::{ApiTokenId, CoreError, OrganizationId};

pub use crate::domain::source::TokenHash;

/// A long-lived bearer token a member creates for a CI job, bound to that
/// member and organization. Only its hash is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiToken {
    pub id: ApiTokenId,
    pub organization_id: OrganizationId,
    /// FerrisKey subject of the member who created it, whom it acts as.
    pub member_subject: String,
    pub name: ApiTokenName,
    pub scopes: ApiTokenScopes,
    pub token_hash: TokenHash,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
}

impl ApiToken {
    pub fn is_active(&self, now: DateTime<Utc>) -> bool {
        self.revoked_at.is_none() && self.expires_at > now
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiTokenName(String);

impl ApiTokenName {
    pub const MAX_CHARS: usize = 100;

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ApiTokenName {
    type Error = CoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(CoreError::Invalid("the token name is empty".into()));
        }
        if trimmed.chars().count() > Self::MAX_CHARS {
            return Err(CoreError::Invalid(format!(
                "the token name exceeds {} characters",
                Self::MAX_CHARS
            )));
        }
        if trimmed.chars().any(char::is_control) {
            return Err(CoreError::Invalid(
                "the token name has control characters".into(),
            ));
        }
        Ok(Self(trimmed.to_owned()))
    }
}

/// What a token may do: `matos:read` allows safe methods only, `matos:write`
/// allows every method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ApiTokenScope {
    Read,
    Write,
}

impl ApiTokenScope {
    pub const ALL: [ApiTokenScope; 2] = [ApiTokenScope::Read, ApiTokenScope::Write];

    pub fn as_str(self) -> &'static str {
        match self {
            ApiTokenScope::Read => "matos:read",
            ApiTokenScope::Write => "matos:write",
        }
    }

    pub fn parse(value: &str) -> Result<Self, CoreError> {
        Self::ALL
            .into_iter()
            .find(|scope| scope.as_str() == value)
            .ok_or_else(|| CoreError::Invalid(format!("unknown token scope {value}")))
    }
}

/// A non-empty set of scopes, sorted and without duplicates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiTokenScopes(Vec<ApiTokenScope>);

impl ApiTokenScopes {
    pub fn parse<S: AsRef<str>>(values: &[S]) -> Result<Self, CoreError> {
        let mut scopes = values
            .iter()
            .map(|value| ApiTokenScope::parse(value.as_ref()))
            .collect::<Result<Vec<_>, _>>()?;
        scopes.sort();
        scopes.dedup();
        if scopes.is_empty() {
            return Err(CoreError::Invalid(
                "a token needs at least one scope".into(),
            ));
        }
        Ok(Self(scopes))
    }

    pub fn as_slice(&self) -> &[ApiTokenScope] {
        &self.0
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.0.iter().map(|scope| scope.as_str()).collect()
    }

    pub fn allows_writes(&self) -> bool {
        self.0.contains(&ApiTokenScope::Write)
    }
}

/// How long a new token lives: 90 days unless asked, between a minute and a year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiTokenLifetime(Duration);

impl ApiTokenLifetime {
    pub const MIN_SECONDS: i64 = 60;
    pub const MAX_SECONDS: i64 = 366 * 24 * 3600;
    pub const DEFAULT_SECONDS: i64 = 90 * 24 * 3600;

    pub fn from_seconds(seconds: Option<i64>) -> Result<Self, CoreError> {
        let seconds = seconds.unwrap_or(Self::DEFAULT_SECONDS);
        if !(Self::MIN_SECONDS..=Self::MAX_SECONDS).contains(&seconds) {
            return Err(CoreError::Invalid(format!(
                "expires_in must be between {} and {} seconds",
                Self::MIN_SECONDS,
                Self::MAX_SECONDS
            )));
        }
        Ok(Self(Duration::seconds(seconds)))
    }

    pub fn expires_at(self, now: DateTime<Utc>) -> DateTime<Utc> {
        now + self.0
    }
}

/// The bearer secret of an API token, shown once at creation.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiTokenSecret(String);

impl std::fmt::Debug for ApiTokenSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiTokenSecret(***)")
    }
}

impl ApiTokenSecret {
    pub const PREFIX: &str = "mat_";
    const RANDOM_BYTES: usize = 32;
    /// Longer than any secret issued: a bearer beyond it is not worth hashing.
    pub const MAX_CHARS: usize = 64;

    pub fn generate() -> Result<Self, CoreError> {
        let mut bytes = [0u8; Self::RANDOM_BYTES];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| CoreError::Internal("the system random source failed".into()))?;
        Ok(Self(format!(
            "{}{}",
            Self::PREFIX,
            URL_SAFE_NO_PAD.encode(bytes)
        )))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn hash(&self) -> TokenHash {
        TokenHash::of(&self.0)
    }

    /// Whether a bearer could be an API token rather than a FerrisKey JWT,
    /// checked before any lookup.
    pub fn plausible(token: &str) -> bool {
        token.starts_with(Self::PREFIX)
            && token.len() <= Self::MAX_CHARS
            && token[Self::PREFIX.len()..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }
}

/// A token together with its secret, just created.
#[derive(Debug, Clone)]
pub struct IssuedApiToken {
    pub token: ApiToken,
    pub secret: ApiTokenSecret,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_are_known_sorted_deduplicated_and_not_empty() {
        let scopes = ApiTokenScopes::parse(&["matos:write", "matos:read", "matos:write"]).unwrap();
        assert_eq!(scopes.names(), ["matos:read", "matos:write"]);
        assert!(scopes.allows_writes());
        assert!(
            !ApiTokenScopes::parse(&["matos:read"])
                .unwrap()
                .allows_writes()
        );
        assert!(ApiTokenScopes::parse::<&str>(&[]).is_err());
        assert!(ApiTokenScopes::parse(&["matos:admin"]).is_err());
    }

    #[test]
    fn the_lifetime_defaults_to_ninety_days_and_is_bounded() {
        let now = Utc::now();
        let lifetime = ApiTokenLifetime::from_seconds(None).unwrap();
        assert_eq!(lifetime.expires_at(now) - now, Duration::days(90));
        assert!(ApiTokenLifetime::from_seconds(Some(59)).is_err());
        assert!(ApiTokenLifetime::from_seconds(Some(ApiTokenLifetime::MAX_SECONDS + 1)).is_err());
        assert!(ApiTokenLifetime::from_seconds(Some(31_536_000)).is_ok());
    }

    #[test]
    fn names_are_trimmed_bounded_and_printable() {
        assert_eq!(
            ApiTokenName::try_from("  github-actions ".to_owned())
                .unwrap()
                .as_str(),
            "github-actions"
        );
        assert!(ApiTokenName::try_from("   ".to_owned()).is_err());
        assert!(ApiTokenName::try_from("a\nb".to_owned()).is_err());
        assert!(ApiTokenName::try_from("x".repeat(101)).is_err());
    }

    #[test]
    fn a_generated_secret_is_plausible_and_only_its_hash_differs() {
        let secret = ApiTokenSecret::generate().unwrap();
        assert!(ApiTokenSecret::plausible(secret.expose()));
        assert_eq!(secret.expose().len(), 47);
        assert_ne!(secret.hash().as_str(), secret.expose());
        assert_ne!(secret, ApiTokenSecret::generate().unwrap());
        assert_eq!(format!("{secret:?}"), "ApiTokenSecret(***)");
    }

    #[test]
    fn jwts_and_odd_bearers_are_not_plausible() {
        assert!(!ApiTokenSecret::plausible("eyJhbGciOiJSUzI1NiJ9.e30.sig"));
        assert!(!ApiTokenSecret::plausible("mat_a.b"));
        assert!(!ApiTokenSecret::plausible(&format!(
            "mat_{}",
            "a".repeat(80)
        )));
    }
}
