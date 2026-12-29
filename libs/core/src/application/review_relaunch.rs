use chrono::{SubsecRound, Utc};
use matos_common::{CardId, CoreError, OrganizationId, RunId};
use matos_events::card::CardHandedBack;
use matos_macros::transactional;

use super::MatosUseCase;
use crate::domain::{
    agent_task::{AgentRunError, AgentRunRefusal, RepositoryTarget, StartAgentRun},
    approval::SYSTEM_ACTOR,
    authorization::{AccessRequest, Action, ResourceKind, Subject, require},
    event::ports::EventEmitter,
    execution::RepositoryRef,
    review_relaunch::{
        DELIVERY_ID_MAX_CHARS, DELIVERY_RETENTION, HAND_BACK_NOTE, OpenedPullRequest,
        instruction::{Feedback, build_instruction},
        ports::{
            PullRequestFeedbackSource, PullRequestRelaunchRepository, WebhookDeliveryRepository,
        },
        service::{Decision, FeedbackReader, Pace, RelaunchService},
        trigger::{Cause, Sender, Trigger, parse_trigger},
    },
    routine::github::ROUTINE_EVENTS,
};

/// What a GitHub delivery did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebhookOutcome {
    /// The delivery was received before.
    Duplicate,
    /// Nothing to do: another event, or a pull request Matos did not open.
    Ignored,
    /// A pull request of a card: its agent was relaunched, or the feedback
    /// noted, or the card handed back.
    Handled,
    /// An issue, comment or pull request event, queued for the routines'
    /// GitHub triggers.
    Queued,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FixCiRefusal {
    #[error("the card has no open pull request")]
    NoPullRequest,
    #[error("no check fails on the pull request of the card")]
    NoFailingCheck,
}

impl FixCiRefusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::NoPullRequest => "no_pull_request",
            Self::NoFailingCheck => "no_failing_check",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartedFix {
    pub run_id: RunId,
    pub model: Option<String>,
    pub pull_request: String,
}

fn system(subject: &Subject) -> Subject {
    Subject {
        id: subject.id.clone(),
        organization_id: subject.organization_id,
        actor: Some(SYSTEM_ACTOR.to_owned()),
        is_admin: false,
    }
}

fn starter_of(opened: &OpenedPullRequest) -> Subject {
    Subject {
        id: opened.initiated_by.clone(),
        organization_id: opened.organization_id,
        actor: None,
        is_admin: false,
    }
}

fn valid_delivery(delivery_id: &str) -> bool {
    !delivery_id.is_empty()
        && delivery_id.len() <= DELIVERY_ID_MAX_CHARS
        && delivery_id.bytes().all(|byte| byte.is_ascii_graphic())
}

impl MatosUseCase {
    /// Handles a signed GitHub delivery once: a review or failing checks on a
    /// pull request a run opened relaunch the card's agent, at most
    /// `MAX_AUTOMATIC_ATTEMPTS` times, then hand the card back to its member.
    pub async fn receive_github_webhook<G: PullRequestFeedbackSource>(
        &self,
        github: &G,
        delivery_id: &str,
        event: &str,
        body: &[u8],
    ) -> Result<WebhookOutcome, CoreError> {
        if !valid_delivery(delivery_id) {
            return Err(CoreError::Invalid("the delivery id is invalid".into()));
        }
        if !self.record_delivery(delivery_id, event).await? {
            return Ok(WebhookOutcome::Duplicate);
        }
        let handled = if ROUTINE_EVENTS.contains(&event) {
            self.queue_github_routine_event(delivery_id, event, body)
                .await
                .map(|queued| {
                    if queued {
                        WebhookOutcome::Queued
                    } else {
                        WebhookOutcome::Ignored
                    }
                })
        } else {
            self.handle_github_event(github, event, body).await
        };
        if handled.is_err()
            && let Err(error) = self.forget_delivery(delivery_id).await
        {
            tracing::warn!(%delivery_id, %error, "a failed delivery was not forgotten");
        }
        handled
    }

    /// Relaunches the card's agent on its pull request with the log of the
    /// failing checks, as `subject`; the automatic attempts start over.
    pub async fn fix_card_ci<G: PullRequestFeedbackSource>(
        &self,
        github: &G,
        subject: Subject,
        card_id: CardId,
    ) -> Result<Result<StartedFix, FixCiRefusal>, AgentRunError> {
        let organization_id = subject.organization_id;
        let Some(opened) = self.card_pull_request(subject.clone(), card_id).await? else {
            return Ok(Err(FixCiRefusal::NoPullRequest));
        };
        let installation = self
            .github_installation_for(organization_id)
            .await?
            .ok_or(AgentRunRefusal::GithubNotConnected)?;
        let Some(head) = github
            .pull_request_head(
                organization_id,
                installation.installation_id,
                &opened.repository,
                opened.number,
            )
            .await?
        else {
            return Ok(Err(FixCiRefusal::NoPullRequest));
        };
        let Some(feedback) =
            FeedbackReader::new(github, organization_id, installation.installation_id)
                .checks(&opened.repository, &head.sha)
                .await?
        else {
            return Ok(Err(FixCiRefusal::NoFailingCheck));
        };
        let started = self
            .relaunch_pull_request(
                subject,
                &opened,
                &head.branch,
                &build_instruction(&feedback),
            )
            .await?;
        self.reset_relaunches(organization_id, card_id).await?;
        Ok(Ok(StartedFix {
            run_id: started.run_id,
            model: started.model,
            pull_request: opened.url,
        }))
    }

    async fn handle_github_event<G: PullRequestFeedbackSource>(
        &self,
        github: &G,
        event: &str,
        body: &[u8],
    ) -> Result<WebhookOutcome, CoreError> {
        let Some(trigger) = parse_trigger(event, body)? else {
            return Ok(WebhookOutcome::Ignored);
        };
        for organization_id in self
            .installation_organizations(trigger.installation_id)
            .await?
        {
            if self
                .handle_trigger(github, organization_id, &trigger)
                .await?
            {
                return Ok(WebhookOutcome::Handled);
            }
        }
        Ok(WebhookOutcome::Ignored)
    }

    async fn handle_trigger<G: PullRequestFeedbackSource>(
        &self,
        github: &G,
        organization_id: OrganizationId,
        trigger: &Trigger,
    ) -> Result<bool, CoreError> {
        let reader = FeedbackReader::new(github, organization_id, trigger.installation_id);
        match &trigger.cause {
            Cause::Review {
                pull,
                review_id,
                body,
            } => {
                if self.sent_by_app(organization_id, &trigger.sender).await? {
                    return Ok(false);
                }
                let Some(opened) = self
                    .opened_pull_request(organization_id, &trigger.repository, pull.number)
                    .await?
                else {
                    return Ok(false);
                };
                let feedback = reader
                    .review(&opened.repository, pull.number, *review_id, body)
                    .await?;
                self.react(&opened, &pull.branch, &feedback, Pace::Immediate)
                    .await?;
                Ok(true)
            }
            Cause::ReviewComment {
                pull,
                review_id,
                comment,
            } => {
                if self.sent_by_app(organization_id, &trigger.sender).await? {
                    return Ok(false);
                }
                let Some(opened) = self
                    .opened_pull_request(organization_id, &trigger.repository, pull.number)
                    .await?
                else {
                    return Ok(false);
                };
                if let Some(feedback) = reader
                    .comment(&opened.repository, pull.number, *review_id, comment)
                    .await?
                {
                    self.react(&opened, &pull.branch, &feedback, Pace::Debounced)
                        .await?;
                }
                Ok(true)
            }
            Cause::FailedChecks { head_sha, pulls } => {
                for pull in pulls {
                    let Some(opened) = self
                        .opened_pull_request(organization_id, &trigger.repository, pull.number)
                        .await?
                    else {
                        continue;
                    };
                    if let Some(feedback) = reader.checks(&opened.repository, head_sha).await? {
                        self.react(&opened, &pull.branch, &feedback, Pace::Immediate)
                            .await?;
                    }
                    return Ok(true);
                }
                Ok(false)
            }
        }
    }

    async fn sent_by_app(
        &self,
        organization_id: OrganizationId,
        sender: &Sender,
    ) -> Result<bool, CoreError> {
        if !sender.bot {
            return Ok(false);
        }
        Ok(self
            .github_app_summary_for(organization_id)
            .await?
            .is_some_and(|app| sender.is_app(&app.slug)))
    }

    async fn react(
        &self,
        opened: &OpenedPullRequest,
        head_branch: &str,
        feedback: &Feedback,
        pace: Pace,
    ) -> Result<(), CoreError> {
        let card_id = opened.card_id;
        match self.admit_relaunch(opened, pace).await? {
            Decision::Ignore => {
                tracing::info!(%card_id, "the card was handed back, the feedback is ignored");
            }
            Decision::Defer => {
                self.comment_card(
                    system(&starter_of(opened)),
                    card_id,
                    build_instruction(feedback),
                    None,
                )
                .await?;
            }
            Decision::HandBack => self.hand_back(opened).await?,
            Decision::Relaunch => {
                let started = self
                    .relaunch_pull_request(
                        starter_of(opened),
                        opened,
                        head_branch,
                        &build_instruction(feedback),
                    )
                    .await;
                match started {
                    Ok(started) => {
                        self.count_relaunch(opened).await?;
                        tracing::info!(%card_id, run_id = %started.run_id, "the agent is relaunched on its pull request");
                    }
                    Err(AgentRunError::Core(CoreError::Conflict(reason))) => {
                        tracing::info!(%card_id, %reason, "a run is going, the feedback is noted on the card");
                    }
                    Err(AgentRunError::Refused(refusal)) => {
                        tracing::warn!(%card_id, code = refusal.code(), %refusal, "the agent was not relaunched");
                    }
                    Err(AgentRunError::Core(
                        error @ (CoreError::Forbidden { .. }
                        | CoreError::Invalid(_)
                        | CoreError::NotFound),
                    )) => {
                        tracing::warn!(%card_id, %error, "the agent was not relaunched");
                    }
                    Err(AgentRunError::Core(error)) => return Err(error),
                }
            }
        }
        Ok(())
    }

    /// Notes the feedback on the card, then starts the card's agent as
    /// `subject` on the pull request's branch, as a member's run would: the
    /// same grants, budget and approvals apply. The run reads the card's
    /// thread, the note included.
    async fn relaunch_pull_request(
        &self,
        subject: Subject,
        opened: &OpenedPullRequest,
        head_branch: &str,
        instruction: &str,
    ) -> Result<crate::application::StartedAgentRun, AgentRunError> {
        let card_id = opened.card_id;
        let target =
            RepositoryTarget::new(opened.repository.clone(), Some(head_branch.to_owned()))?;
        let version = self.card_version(opened).await?;
        let command = StartAgentRun {
            expected_version: version,
            allow_writes: true,
            model: None,
        };
        self.check_agent_repository_run(subject.clone(), card_id, command, &target)
            .await?;
        self.comment_card(system(&subject), card_id, instruction.to_owned(), None)
            .await?;
        let command = StartAgentRun {
            expected_version: self.card_version(opened).await?,
            allow_writes: true,
            model: None,
        };
        self.start_agent_repository_run(subject, card_id, command, target)
            .await
    }

    async fn card_version(&self, opened: &OpenedPullRequest) -> Result<i32, CoreError> {
        Ok(self
            .card_for_index(opened.organization_id, opened.card_id)
            .await?
            .ok_or(CoreError::NotFound)?
            .version)
    }

    async fn hand_back(&self, opened: &OpenedPullRequest) -> Result<(), CoreError> {
        self.comment_card(
            system(&starter_of(opened)),
            opened.card_id,
            HAND_BACK_NOTE.to_owned(),
            None,
        )
        .await?;
        self.announce_hand_back(opened).await
    }

    #[transactional(emitter)]
    async fn announce_hand_back(&self, opened: &OpenedPullRequest) -> Result<(), CoreError> {
        emitter.emit(&CardHandedBack {
            card_id: opened.card_id.0,
            organization_id: opened.organization_id.0,
            member_subject: opened.initiated_by.clone(),
            reason: HAND_BACK_NOTE.to_owned(),
        })
    }

    #[transactional(webhook_delivery)]
    async fn record_delivery(&self, delivery_id: &str, event: &str) -> Result<bool, CoreError> {
        let mut webhook_delivery_repository = webhook_delivery_repository;
        let now = Utc::now().trunc_subsecs(6);
        webhook_delivery_repository
            .record(delivery_id, event, now, now - DELIVERY_RETENTION)
            .await
    }

    #[transactional(webhook_delivery)]
    async fn forget_delivery(&self, delivery_id: &str) -> Result<(), CoreError> {
        let mut webhook_delivery_repository = webhook_delivery_repository;
        webhook_delivery_repository.forget(delivery_id).await
    }

    #[transactional(pull_request_relaunch)]
    pub(super) async fn installation_organizations(
        &self,
        installation_id: i64,
    ) -> Result<Vec<OrganizationId>, CoreError> {
        let mut pull_request_relaunch_repository = pull_request_relaunch_repository;
        pull_request_relaunch_repository
            .organizations_of_installation(installation_id)
            .await
    }

    #[transactional(pull_request_relaunch)]
    async fn opened_pull_request(
        &self,
        organization_id: OrganizationId,
        repository: &RepositoryRef,
        number: i64,
    ) -> Result<Option<OpenedPullRequest>, CoreError> {
        let mut pull_request_relaunch_repository = pull_request_relaunch_repository;
        pull_request_relaunch_repository
            .opened(organization_id, repository, number)
            .await
    }

    #[transactional(pull_request_relaunch, authz)]
    async fn card_pull_request(
        &self,
        subject: Subject,
        card_id: CardId,
    ) -> Result<Option<OpenedPullRequest>, CoreError> {
        let mut pull_request_relaunch_repository = pull_request_relaunch_repository;
        let organization_id = subject.organization_id;
        require(
            authz,
            AccessRequest::new(
                subject,
                Action::CardRead,
                ResourceKind::Card,
                Some(card_id.0),
            ),
        )
        .await?;
        pull_request_relaunch_repository
            .opened_for_card(organization_id, card_id)
            .await
    }

    #[transactional(pull_request_relaunch)]
    async fn admit_relaunch(
        &self,
        opened: &OpenedPullRequest,
        pace: Pace,
    ) -> Result<Decision, CoreError> {
        RelaunchService::new(pull_request_relaunch_repository)
            .admit(opened, pace, Utc::now().trunc_subsecs(6))
            .await
    }

    #[transactional(pull_request_relaunch)]
    async fn count_relaunch(&self, opened: &OpenedPullRequest) -> Result<(), CoreError> {
        RelaunchService::new(pull_request_relaunch_repository)
            .record_relaunch(opened, Utc::now().trunc_subsecs(6))
            .await
    }

    #[transactional(pull_request_relaunch)]
    async fn reset_relaunches(
        &self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> Result<(), CoreError> {
        let mut pull_request_relaunch_repository = pull_request_relaunch_repository;
        pull_request_relaunch_repository
            .reset_card(organization_id, card_id, Utc::now().trunc_subsecs(6))
            .await
    }
}
