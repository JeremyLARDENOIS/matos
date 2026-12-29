//! Relaunches the agent of a card when GitHub reports a review or failing
//! checks on a pull request one of its runs opened.

pub mod instruction;
pub mod ports;
pub mod service;
pub mod signature;
pub mod trigger;

use chrono::{DateTime, TimeDelta, Utc};
use matos_common::{CardId, OrganizationId, RunId};

use crate::domain::execution::RepositoryRef;

pub const MAX_AUTOMATIC_ATTEMPTS: i32 = 2;
pub const COMMENT_DEBOUNCE: TimeDelta = TimeDelta::minutes(2);
pub const HAND_BACK_NOTE: &str = "Deux tentatives automatiques ont échoué, à toi de reprendre.";
pub const DELIVERY_ID_MAX_CHARS: usize = 100;
pub const DELIVERY_RETENTION: TimeDelta = TimeDelta::days(30);

/// An inline review comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewComment {
    pub path: String,
    pub line: Option<i64>,
    pub body: String,
}

/// A review as GitHub reads it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmittedReview {
    pub state: String,
    pub body: String,
}

/// A check run of a commit that failed; `job_id` is set for a GitHub Actions
/// job, whose log can be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailingCheck {
    pub name: String,
    pub job_id: Option<i64>,
    pub summary: Option<String>,
}

/// A pull request a run of Matos opened for a card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedPullRequest {
    pub organization_id: OrganizationId,
    pub card_id: CardId,
    pub run_id: RunId,
    /// Who started the run that opened it.
    pub initiated_by: String,
    pub repository: RepositoryRef,
    pub number: i64,
    pub url: String,
    pub branch: Option<String>,
}

/// The automatic relaunches of one pull request of a card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelaunchAttempts {
    pub organization_id: OrganizationId,
    pub card_id: CardId,
    pub repository: String,
    pub number: i64,
    pub automatic: i32,
    pub last_relaunch_at: Option<DateTime<Utc>>,
    pub handed_back_at: Option<DateTime<Utc>>,
}

/// What happened on the card lately.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CardActivity {
    pub last_run_at: Option<DateTime<Utc>>,
    pub last_member_comment_at: Option<DateTime<Utc>>,
}

/// The number of a pull request from its URL, `…/pull/<number>`.
pub fn pull_number(url: &str) -> Option<i64> {
    let (_, number) = url.trim_end_matches('/').rsplit_once("/pull/")?;
    number.parse().ok().filter(|number| *number > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_number_is_read_from_the_url() {
        assert_eq!(pull_number("https://github.com/acme/web/pull/12"), Some(12));
        assert_eq!(
            pull_number("https://github.com/acme/web/pull/12/"),
            Some(12)
        );
        assert_eq!(pull_number("https://github.com/acme/web/issues/12"), None);
        assert_eq!(pull_number("https://github.com/acme/web/pull/x"), None);
    }
}
