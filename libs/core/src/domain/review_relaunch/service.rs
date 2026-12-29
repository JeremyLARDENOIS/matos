use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId};

use super::{
    COMMENT_DEBOUNCE, CardActivity, MAX_AUTOMATIC_ATTEMPTS, OpenedPullRequest, RelaunchAttempts,
    ReviewComment,
    instruction::{Feedback, log_excerpt},
    ports::{PullRequestFeedbackSource, PullRequestRelaunchRepository},
    trigger::relaunching_review,
};
use crate::domain::execution::RepositoryRef;

const NO_LOG: &str = "(aucun journal ni résumé disponible)";

/// How soon a trigger may relaunch: an isolated inline comment waits for the
/// previous relaunch of the card to be old enough.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    Immediate,
    Debounced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Starts the agent again; the attempt counts once the run started.
    Relaunch,
    /// Notes the feedback on the card without starting the agent.
    Defer,
    /// The attempts are spent: the card goes back to its member.
    HandBack,
    /// The card was handed back already.
    Ignore,
}

/// What a trigger does, given the attempts so far and the card's activity;
/// returns the attempts to keep.
pub fn decide(
    attempts: &RelaunchAttempts,
    activity: CardActivity,
    pace: Pace,
    now: DateTime<Utc>,
) -> (Decision, RelaunchAttempts) {
    let mut next = attempts.clone();
    let settled = attempts.last_relaunch_at.max(attempts.handed_back_at);
    if let (Some(settled), Some(replied)) = (settled, activity.last_member_comment_at)
        && replied > settled
    {
        next.automatic = 0;
        next.handed_back_at = None;
    }
    if next.handed_back_at.is_some() {
        return (Decision::Ignore, next);
    }
    if pace == Pace::Debounced
        && activity
            .last_run_at
            .is_some_and(|started| now - started < COMMENT_DEBOUNCE)
    {
        return (Decision::Defer, next);
    }
    if next.automatic >= MAX_AUTOMATIC_ATTEMPTS {
        next.handed_back_at = Some(now);
        return (Decision::HandBack, next);
    }
    (Decision::Relaunch, next)
}

pub struct RelaunchService<R> {
    repository: R,
}

impl<R: PullRequestRelaunchRepository> RelaunchService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    /// Locks the attempts of the pull request and decides what the trigger
    /// does; a hand back is recorded at once.
    pub async fn admit(
        mut self,
        opened: &OpenedPullRequest,
        pace: Pace,
        now: DateTime<Utc>,
    ) -> Result<Decision, CoreError> {
        let attempts = self.repository.lock_attempts(opened, now).await?;
        let activity = self
            .repository
            .card_activity(opened.organization_id, opened.card_id)
            .await?;
        let (decision, next) = decide(&attempts, activity, pace, now);
        if next != attempts {
            self.repository.save_attempts(&next, now).await?;
        }
        Ok(decision)
    }

    /// Counts an automatic relaunch that started.
    pub async fn record_relaunch(
        mut self,
        opened: &OpenedPullRequest,
        now: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let mut attempts = self.repository.lock_attempts(opened, now).await?;
        attempts.automatic += 1;
        attempts.last_relaunch_at = Some(now);
        self.repository.save_attempts(&attempts, now).await
    }
}

/// Reads what GitHub says about a pull request into the feedback the
/// instruction quotes.
pub struct FeedbackReader<'a, G> {
    source: &'a G,
    organization_id: OrganizationId,
    installation_id: i64,
}

impl<'a, G: PullRequestFeedbackSource> FeedbackReader<'a, G> {
    pub fn new(source: &'a G, organization_id: OrganizationId, installation_id: i64) -> Self {
        Self {
            source,
            organization_id,
            installation_id,
        }
    }

    pub async fn review(
        &self,
        repository: &RepositoryRef,
        number: i64,
        review_id: i64,
        body: &str,
    ) -> Result<Feedback, CoreError> {
        let comments = self
            .source
            .review_comments(
                self.organization_id,
                self.installation_id,
                repository,
                number,
                review_id,
            )
            .await?;
        Ok(Feedback::Review {
            body: body.to_owned(),
            comments,
        })
    }

    /// `None` when the comment belongs to a review handled as a whole.
    pub async fn comment(
        &self,
        repository: &RepositoryRef,
        number: i64,
        review_id: Option<i64>,
        comment: &ReviewComment,
    ) -> Result<Option<Feedback>, CoreError> {
        if let Some(review_id) = review_id
            && let Some(review) = self
                .source
                .review(
                    self.organization_id,
                    self.installation_id,
                    repository,
                    number,
                    review_id,
                )
                .await?
            && relaunching_review(&review.state, &review.body)
        {
            return Ok(None);
        }
        Ok(Some(Feedback::Comments(vec![comment.clone()])))
    }

    /// The failing checks of `sha`, with the log of the first failing job;
    /// `None` when nothing fails.
    pub async fn checks(
        &self,
        repository: &RepositoryRef,
        sha: &str,
    ) -> Result<Option<Feedback>, CoreError> {
        let checks = self
            .source
            .failing_checks(self.organization_id, self.installation_id, repository, sha)
            .await?;
        let Some(first) = checks
            .iter()
            .find(|check| check.job_id.is_some())
            .or(checks.first())
        else {
            return Ok(None);
        };
        let log = match first.job_id {
            Some(job_id) => match self
                .source
                .job_log(
                    self.organization_id,
                    self.installation_id,
                    repository,
                    job_id,
                )
                .await
            {
                Ok(log) => log.filter(|log| !log.trim().is_empty()),
                Err(error) => {
                    tracing::warn!(%job_id, %error, "the job log was not read");
                    None
                }
            },
            None => None,
        };
        let excerpt = log
            .as_deref()
            .or(first.summary.as_deref())
            .map(log_excerpt)
            .filter(|excerpt| !excerpt.is_empty())
            .unwrap_or_else(|| NO_LOG.to_owned());
        Ok(Some(Feedback::Check {
            name: first.name.clone(),
            excerpt,
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use chrono::TimeDelta;
    use matos_common::{CardId, RunId};

    use super::*;
    use crate::domain::review_relaunch::{
        FailingCheck, SubmittedReview,
        ports::{MockPullRequestFeedbackSource, MockPullRequestRelaunchRepository},
    };

    fn opened() -> OpenedPullRequest {
        OpenedPullRequest {
            organization_id: OrganizationId::new(),
            card_id: CardId::new(),
            run_id: RunId::new(),
            initiated_by: "user-1".into(),
            repository: "acme/web".parse().unwrap(),
            number: 12,
            url: "https://github.com/acme/web/pull/12".into(),
            branch: Some("change/fix-abc".into()),
        }
    }

    fn attempts(automatic: i32) -> RelaunchAttempts {
        let opened = opened();
        RelaunchAttempts {
            organization_id: opened.organization_id,
            card_id: opened.card_id,
            repository: "acme/web".into(),
            number: 12,
            automatic,
            last_relaunch_at: None,
            handed_back_at: None,
        }
    }

    fn stored_attempts(
        stored: RelaunchAttempts,
        activity: CardActivity,
    ) -> (
        MockPullRequestRelaunchRepository,
        Arc<Mutex<Option<RelaunchAttempts>>>,
    ) {
        let mut repository = MockPullRequestRelaunchRepository::new();
        repository.expect_lock_attempts().returning(move |_, _| {
            let stored = stored.clone();
            Box::pin(async move { Ok(stored) })
        });
        repository
            .expect_card_activity()
            .returning(move |_, _| Box::pin(async move { Ok(activity) }));
        let saved = Arc::new(Mutex::new(None));
        let kept = saved.clone();
        repository
            .expect_save_attempts()
            .returning(move |attempts, _| {
                *kept.lock().unwrap() = Some(attempts.clone());
                Box::pin(async { Ok(()) })
            });
        (repository, saved)
    }

    #[tokio::test]
    async fn two_attempts_relaunch_and_the_third_hands_the_card_back() {
        let now = Utc::now();
        for (automatic, expected) in [
            (0, Decision::Relaunch),
            (1, Decision::Relaunch),
            (2, Decision::HandBack),
        ] {
            let (repository, saved) = stored_attempts(attempts(automatic), CardActivity::default());
            let decision = RelaunchService::new(repository)
                .admit(&opened(), Pace::Immediate, now)
                .await
                .unwrap();
            assert_eq!(decision, expected, "{automatic}");
            let saved = saved.lock().unwrap().clone();
            match expected {
                Decision::HandBack => assert_eq!(saved.unwrap().handed_back_at, Some(now)),
                _ => assert_eq!(saved, None),
            }
        }
    }

    #[tokio::test]
    async fn a_card_handed_back_is_left_alone() {
        let mut handed = attempts(2);
        handed.last_relaunch_at = Some(Utc::now() - TimeDelta::hours(2));
        handed.handed_back_at = Some(Utc::now() - TimeDelta::hours(1));
        let (repository, saved) = stored_attempts(handed, CardActivity::default());
        let decision = RelaunchService::new(repository)
            .admit(&opened(), Pace::Immediate, Utc::now())
            .await
            .unwrap();
        assert_eq!(decision, Decision::Ignore);
        assert_eq!(*saved.lock().unwrap(), None);
    }

    #[tokio::test]
    async fn a_member_reply_after_the_last_attempt_resets_the_count() {
        let now = Utc::now();
        let mut handed = attempts(2);
        handed.last_relaunch_at = Some(now - TimeDelta::hours(2));
        handed.handed_back_at = Some(now - TimeDelta::hours(1));
        let activity = CardActivity {
            last_run_at: Some(now - TimeDelta::hours(2)),
            last_member_comment_at: Some(now - TimeDelta::minutes(30)),
        };
        let (repository, saved) = stored_attempts(handed, activity);
        let decision = RelaunchService::new(repository)
            .admit(&opened(), Pace::Immediate, now)
            .await
            .unwrap();
        assert_eq!(decision, Decision::Relaunch);
        let saved = saved.lock().unwrap().clone().unwrap();
        assert_eq!(saved.automatic, 0);
        assert_eq!(saved.handed_back_at, None);
    }

    #[tokio::test]
    async fn an_inline_comment_soon_after_a_run_started_is_deferred() {
        let now = Utc::now();
        let recent = CardActivity {
            last_run_at: Some(now - TimeDelta::seconds(90)),
            last_member_comment_at: None,
        };
        let (repository, _) = stored_attempts(attempts(1), recent);
        assert_eq!(
            RelaunchService::new(repository)
                .admit(&opened(), Pace::Debounced, now)
                .await
                .unwrap(),
            Decision::Defer
        );
        let (repository, _) = stored_attempts(attempts(1), recent);
        assert_eq!(
            RelaunchService::new(repository)
                .admit(&opened(), Pace::Immediate, now)
                .await
                .unwrap(),
            Decision::Relaunch
        );
        let old = CardActivity {
            last_run_at: Some(now - TimeDelta::minutes(3)),
            last_member_comment_at: None,
        };
        let (repository, _) = stored_attempts(attempts(1), old);
        assert_eq!(
            RelaunchService::new(repository)
                .admit(&opened(), Pace::Debounced, now)
                .await
                .unwrap(),
            Decision::Relaunch
        );
    }

    #[tokio::test]
    async fn a_started_relaunch_is_counted() {
        let now = Utc::now();
        let (repository, saved) = stored_attempts(attempts(1), CardActivity::default());
        RelaunchService::new(repository)
            .record_relaunch(&opened(), now)
            .await
            .unwrap();
        let saved = saved.lock().unwrap().clone().unwrap();
        assert_eq!(saved.automatic, 2);
        assert_eq!(saved.last_relaunch_at, Some(now));
    }

    fn check(name: &str, job_id: Option<i64>, summary: Option<&str>) -> FailingCheck {
        FailingCheck {
            name: name.into(),
            job_id,
            summary: summary.map(str::to_owned),
        }
    }

    #[tokio::test]
    async fn a_review_brings_its_inline_comments() {
        let mut source = MockPullRequestFeedbackSource::new();
        source
            .expect_review_comments()
            .withf(|_, installation, repository, number, review| {
                *installation == 42
                    && repository.to_string() == "acme/web"
                    && *number == 12
                    && *review == 7
            })
            .returning(|_, _, _, _, _| {
                Box::pin(async {
                    Ok(vec![ReviewComment {
                        path: "src/lib.rs".into(),
                        line: Some(3),
                        body: "Renomme".into(),
                    }])
                })
            });
        let feedback = FeedbackReader::new(&source, OrganizationId::new(), 42)
            .review(&"acme/web".parse().unwrap(), 12, 7, "Voir ci-dessous")
            .await
            .unwrap();
        let Feedback::Review { body, comments } = feedback else {
            panic!("not a review");
        };
        assert_eq!(body, "Voir ci-dessous");
        assert_eq!(comments.len(), 1);
    }

    #[tokio::test]
    async fn an_inline_comment_of_a_review_handled_as_a_whole_is_skipped() {
        let comment = ReviewComment {
            path: "a.rs".into(),
            line: Some(1),
            body: "x".into(),
        };
        let repository: RepositoryRef = "acme/web".parse().unwrap();
        for (state, body, kept) in [
            ("changes_requested", "", false),
            ("commented", "Résumé", false),
            ("commented", "", true),
        ] {
            let mut source = MockPullRequestFeedbackSource::new();
            source.expect_review().returning(move |_, _, _, _, _| {
                Box::pin(async move {
                    Ok(Some(SubmittedReview {
                        state: state.into(),
                        body: body.into(),
                    }))
                })
            });
            let found = FeedbackReader::new(&source, OrganizationId::new(), 42)
                .comment(&repository, 12, Some(9), &comment)
                .await
                .unwrap();
            assert_eq!(found.is_some(), kept, "{state} {body:?}");
        }
    }

    #[tokio::test]
    async fn the_first_failing_job_log_is_quoted_else_the_check_summary() {
        let repository: RepositoryRef = "acme/web".parse().unwrap();
        let mut source = MockPullRequestFeedbackSource::new();
        source.expect_failing_checks().returning(|_, _, _, _| {
            Box::pin(async {
                Ok(vec![
                    check("external", None, Some("outside")),
                    check("build", Some(5), Some("résumé")),
                ])
            })
        });
        source
            .expect_job_log()
            .withf(|_, _, _, job| *job == 5)
            .returning(|_, _, _, _| {
                Box::pin(async { Ok(Some("compiling\nerror: boom\n".into())) })
            });
        let feedback = FeedbackReader::new(&source, OrganizationId::new(), 42)
            .checks(&repository, "abc")
            .await
            .unwrap();
        assert_eq!(
            feedback,
            Some(Feedback::Check {
                name: "build".into(),
                excerpt: "compiling\nerror: boom".into(),
            })
        );

        let mut source = MockPullRequestFeedbackSource::new();
        source.expect_failing_checks().returning(|_, _, _, _| {
            Box::pin(async { Ok(vec![check("build", Some(5), Some("3 tests échouent"))]) })
        });
        source.expect_job_log().returning(|_, _, _, _| {
            Box::pin(async { Err(CoreError::Internal("410 Gone".into())) })
        });
        let feedback = FeedbackReader::new(&source, OrganizationId::new(), 42)
            .checks(&repository, "abc")
            .await
            .unwrap();
        assert_eq!(
            feedback,
            Some(Feedback::Check {
                name: "build".into(),
                excerpt: "3 tests échouent".into(),
            })
        );
    }

    #[tokio::test]
    async fn without_a_failing_check_there_is_nothing_to_fix() {
        let mut source = MockPullRequestFeedbackSource::new();
        source
            .expect_failing_checks()
            .returning(|_, _, _, _| Box::pin(async { Ok(vec![]) }));
        let feedback = FeedbackReader::new(&source, OrganizationId::new(), 42)
            .checks(&"acme/web".parse().unwrap(), "abc")
            .await
            .unwrap();
        assert_eq!(feedback, None);
    }
}
