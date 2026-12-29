use chrono::{SubsecRound, Utc};
use matos_common::{AgentId, CardCommentId, CardId, CoreError, OrganizationId, RunId};
use matos_events::card::{CardAuthor, CardMoved};
use matos_macros::transactional;
use serde_json::Value;

use super::{MatosUseCase, execution::COMMENT_ID_FIELD, provider::serve_choices};
use crate::{
    domain::{
        agent::SecretToken,
        agent_identity::{AgentClientId, IdentityStatus, ports::AgentIdentityRepository},
        agent_memory::{AgentMemory, ports::AgentMemoryRepository},
        agent_task::{
            AgentRunError, AgentRunRefusal, AgentTask, ExtraRepositories, RepositoryTarget,
            StartAgentRun, actor_of,
            delegated_access::{Delegator, delegated, delegated_connectors, may_work_on},
            model_choice::ChoiceRefusal,
            ports::AgentTaskRepository,
            run_model::{ModelRequest, RunModel},
        },
        approval::{
            Approval, ApprovalStatus, ApprovedCall, PlannedChange, SYSTEM_ACTOR, ToolGrant,
            ports::ApprovalRepository, service::ApprovalService,
        },
        authorization::{AccessRequest, Action, Decision, ResourceKind, Subject, require},
        budget::{BudgetStatus, month_of, ports::BudgetRepository, spent_budget},
        card::{
            Author, Card, CardComment, Column,
            attributes::TaskModel,
            ports::{CardCommentRepository, CardRepository},
            service::CardService,
        },
        crew::{Autonomy, ConnectorGrants, CrewAgent, ports::CrewRepository},
        delegation::{
            DelegatedToken,
            ports::{DelegationVault, TokenExchanger},
        },
        event::ports::EventEmitter,
        execution::{
            harness::Harness, harness_of_agent, issues::IssueDraft,
            ports::GithubInstallationRepository,
        },
        mcp::{
            McpConnector,
            ports::{McpConnectionRepository, McpConnectorRepository},
        },
        member::ports::MemberRepository,
        provider::{
            KeyScope, KeyUse, ModelRef, ProviderKey, ProviderKind,
            ports::{ModelAssignmentRepository, ProviderKeyRepository},
        },
        run::{
            Run, RunStatus, RunSubject, StepKind,
            ports::{RunRepository, StepRepository},
        },
        skill::{Skill, ports::SkillRepository},
    },
    infrastructure::{
        agent_identity::postgres::PgAgentIdentityRepository,
        agent_task::postgres::PgAgentTaskRepository,
        audit::budget::PgBudgetRepository,
        card::postgres::PgCardRepository,
        crew::postgres::PgCrewRepository,
        delegation::PgDelegationVault,
        execution::postgres::{PgGithubInstallationRepository, executor_status_in},
        mcp::postgres::PgMcpConnectionRepository,
        postgres::SharedTx,
        provider::postgres::PgProviderKeyRepository,
        run::postgres::PgRunRepository,
    },
};

#[derive(Debug, Clone)]
pub struct StartedAgentRun {
    pub run_id: RunId,
    /// The model chosen for this run, when it replaces the agent's.
    pub model: Option<String>,
}

/// The agent an execution runs as, when a person started it from an agent.
#[derive(Debug, Clone)]
pub struct ExecutionAgentSource {
    pub task: AgentTask,
    pub agent: CrewAgent,
    /// The agent's active skills, in the order it lists them.
    pub skills: Vec<Skill>,
    /// The plan a member approved, when the run was started to carry it out.
    pub plan: Option<PlannedChange>,
    /// The agent's notes; empty while nobody wrote to them.
    pub memory: AgentMemory,
}

fn in_agent_order(mut found: Vec<Skill>, agent: &CrewAgent) -> Vec<Skill> {
    let mut skills = Vec::with_capacity(found.len());
    for slug in agent.skills.as_slice() {
        if let Some(index) = found.iter().position(|skill| skill.slug.as_str() == slug) {
            skills.push(found.swap_remove(index));
        }
    }
    skills
}

#[derive(Debug, Clone)]
pub struct AgentTaskSource {
    pub task: AgentTask,
    pub card: Card,
    pub comments: Vec<CardComment>,
    pub agent: CrewAgent,
    pub connectors: Vec<McpConnector>,
    /// The agent's active skills, in the order it lists them.
    pub skills: Vec<Skill>,
    /// The approved call this run was started to carry out, if any.
    pub approved_call: Option<ApprovedCall>,
}

/// What lets the agent of a run act for the person starting it: the
/// person's token, exchanged for one addressed to the agent's own client.
pub struct RunDelegation<'a, X> {
    pub exchanger: &'a X,
    pub issuer: &'a str,
    pub user_token: &'a SecretToken,
}

/// What a member is called in text the system writes.
pub(super) const UNNAMED_MEMBER: &str = "un membre";

type Stored<T> = Result<Result<T, AgentRunRefusal>, CoreError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunAuthority {
    Member,
    DelegatingAgent,
}

#[derive(Debug, Clone, Copy)]
struct Vetting {
    check_version: bool,
    authority: RunAuthority,
    approved: bool,
}

impl RunAuthority {
    fn start_action(self, autonomy: Autonomy, allow_writes: bool) -> Action {
        match self {
            Self::Member => Action::AgentRun {
                autonomy,
                allow_writes,
            },
            Self::DelegatingAgent => Action::CardDelegate,
        }
    }
}

/// The ceiling of the card's agent, read before the policy is asked; `Auto`
/// when no agent is assigned, the run is refused later for that.
pub(super) async fn assignee_autonomy(
    tx: &SharedTx<'_>,
    organization_id: OrganizationId,
    card_id: CardId,
) -> Result<Autonomy, CoreError> {
    let Some(agent_id) = PgCardRepository::new(tx)
        .find(organization_id, card_id)
        .await?
        .and_then(|card| card.attributes.assignee_agent_id)
    else {
        return Ok(Autonomy::Auto);
    };
    Ok(PgCrewRepository::new(tx)
        .find(organization_id, agent_id)
        .await?
        .map_or(Autonomy::Auto, |agent| agent.autonomy()))
}

pub(super) async fn delegating_parents(
    tx: &SharedTx<'_>,
    organization_id: OrganizationId,
    card: &Card,
) -> Result<Vec<(Card, CrewAgent)>, CoreError> {
    let mut cards = PgCardRepository::new(tx);
    let mut crew = PgCrewRepository::new(tx);
    let mut parents = Vec::new();
    for id in cards.ancestors(organization_id, card.id).await? {
        let Some(parent) = cards.find(organization_id, id).await? else {
            break;
        };
        let Some(agent_id) = parent.attributes.assignee_agent_id else {
            break;
        };
        let Some(agent) = crew.find(organization_id, agent_id).await? else {
            break;
        };
        parents.push((parent, agent));
    }
    Ok(parents)
}

async fn usable_connectors<'a>(
    tx: &SharedTx<'_>,
    organization_id: OrganizationId,
    card: &Card,
    own: &'a ConnectorGrants,
) -> Result<Vec<&'a str>, CoreError> {
    if card.attributes.parent_id.is_none() {
        return Ok(own.as_slice().iter().map(String::as_str).collect());
    }
    let parents = delegating_parents(tx, organization_id, card).await?;
    let chain: Vec<Delegator<'_>> = parents
        .iter()
        .map(|(card, agent)| Delegator { card, agent })
        .collect();
    Ok(delegated_connectors(own, card, &chain))
}

/// The providers whose key, the member's or the organization's, is enabled.
async fn enabled_keys(
    keys: &mut PgProviderKeyRepository<'_, '_>,
    organization_id: OrganizationId,
    member: &str,
) -> Result<Vec<ProviderKey>, CoreError> {
    let mut enabled = keys
        .list(
            organization_id,
            &KeyScope::Member {
                subject: member.to_owned(),
            },
            None,
        )
        .await?;
    let shared = keys
        .list(organization_id, &KeyScope::Organization, None)
        .await?;
    enabled.extend(shared);
    enabled.retain(|key| key.enabled);
    Ok(enabled)
}

fn kinds_for(keys: &[ProviderKey], key_use: KeyUse) -> Vec<ProviderKind> {
    let mut kinds: Vec<ProviderKind> = keys
        .iter()
        .filter(|key| key_use.accepts(key.auth()))
        .map(|key| key.kind)
        .collect();
    kinds.sort_by_key(|kind| kind.as_str());
    kinds.dedup();
    kinds
}

fn repository_only(keys: &[ProviderKey], wanted: Option<ProviderKind>) -> Option<AgentRunRefusal> {
    keys.iter()
        .find(|key| {
            wanted.is_none_or(|kind| key.kind == kind) && !KeyUse::Direct.accepts(key.auth())
        })
        .map(|key| ChoiceRefusal::RepositoryOnly(key.name()).into())
}

pub(super) fn asked_model<'a>(for_run: Option<&'a str>, card: &'a Card) -> Option<&'a str> {
    for_run.or(card.attributes.model.as_ref().map(TaskModel::as_str))
}

fn run_model_of(
    requested: Option<&str>,
    connected: &[ProviderKind],
) -> Result<Option<RunModel>, AgentRunRefusal> {
    requested
        .map(|model| RunModel::try_from(ModelRequest { model, connected }))
        .transpose()
}

fn chooses_provider(agent: &CrewAgent, requested: Option<&RunModel>) -> bool {
    requested.is_none() && !agent.model_choices().is_empty()
}

struct VettedRun {
    agent: CrewAgent,
    model: Option<RunModel>,
}

pub(super) fn holder_of(spent: &BudgetStatus, agent: &CrewAgent) -> String {
    match spent.budget.agent_id {
        None => "the organization".to_owned(),
        Some(_) => format!("agent {}", agent.name),
    }
}

impl MatosUseCase {
    /// The monthly budget that forbids starting a run of `agent` now, if any.
    pub(super) async fn spent_budget_of(
        &self,
        tx: &SharedTx<'_>,
        agent: &CrewAgent,
    ) -> Result<Option<BudgetStatus>, CoreError> {
        let mut budgets = PgBudgetRepository::new(tx);
        let (month, _) = month_of(Utc::now());
        let spend = budgets.spend(agent.organization_id, month).await?;
        let listed = budgets.list(agent.organization_id).await?;
        Ok(spent_budget(listed, &spend, agent.id))
    }

    /// The model a member asks for a run, refused unless a harness serves it
    /// with a provider connected for them.
    #[transactional()]
    pub async fn check_run_model(
        &self,
        subject: Subject,
        model: &str,
    ) -> Result<Result<RunModel, AgentRunRefusal>, CoreError> {
        let mut keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        let enabled = enabled_keys(&mut keys, subject.organization_id, &subject.id).await?;
        let connected = kinds_for(&enabled, KeyUse::Harness);
        Ok(RunModel::try_from(ModelRequest {
            model,
            connected: &connected,
        }))
    }

    pub async fn start_agent_run(
        &self,
        subject: Subject,
        card_id: CardId,
        command: StartAgentRun,
    ) -> Result<StartedAgentRun, AgentRunError> {
        Ok(self
            .store_agent_run(subject, card_id, command, None, None, RunAuthority::Member)
            .await??)
    }

    /// Starts the run of a subtask for the agent acting in `subject`, which
    /// delegated it: decided as `card.delegate`, not as a member's start.
    pub(super) async fn start_subtask_run(
        &self,
        subject: Subject,
        card_id: CardId,
        command: StartAgentRun,
    ) -> Result<StartedAgentRun, AgentRunError> {
        Ok(self
            .store_agent_run(
                subject,
                card_id,
                command,
                None,
                None,
                RunAuthority::DelegatingAgent,
            )
            .await??)
    }

    /// Starts the run like `start_agent_run`, and stores the person's token
    /// exchanged for the agent's client, so the run can act for them. The
    /// exchange comes first: an identity provider outage refuses the start
    /// instead of queueing a run without its delegation.
    pub async fn start_agent_run_delegated<X: TokenExchanger>(
        &self,
        subject: Subject,
        card_id: CardId,
        command: StartAgentRun,
        delegation: RunDelegation<'_, X>,
    ) -> Result<StartedAgentRun, AgentRunError> {
        let delegated = match self
            .assigned_agent_client(subject.organization_id, card_id)
            .await?
        {
            Some(client) => {
                let token = delegation
                    .exchanger
                    .for_agent(delegation.issuer, delegation.user_token, client.as_str())
                    .await?;
                Some((client, token))
            }
            None => None,
        };
        Ok(self
            .store_agent_run(
                subject,
                card_id,
                command,
                None,
                delegated,
                RunAuthority::Member,
            )
            .await??)
    }

    /// The client of the card's agent when its identity is active. Anything
    /// else is refused by `store_agent_run`, which checks it again.
    #[transactional(card)]
    async fn assigned_agent_client(
        &self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> Result<Option<AgentClientId>, CoreError> {
        let mut card_repository = card_repository;
        let Some(agent_id) = card_repository
            .find(organization_id, card_id)
            .await?
            .and_then(|card| card.attributes.assignee_agent_id)
        else {
            return Ok(None);
        };
        let active = PgAgentIdentityRepository::new(&tx, None)
            .summary(organization_id, agent_id)
            .await?
            .is_some_and(|identity| identity.status == IdentityStatus::Active);
        Ok(active.then(|| AgentClientId::of(agent_id)))
    }

    /// Starts a run of the card's agent for `subject`, the approved call of
    /// `resume` granted once; the card version is not checked.
    pub(super) async fn start_resumed_agent_run(
        &self,
        subject: Subject,
        card_id: CardId,
        resume: Approval,
    ) -> Result<StartedAgentRun, AgentRunError> {
        let command = StartAgentRun {
            expected_version: 0,
            allow_writes: false,
            model: None,
        };
        Ok(self
            .store_agent_run(
                subject,
                card_id,
                command,
                Some(resume),
                None,
                RunAuthority::Member,
            )
            .await??)
    }

    #[transactional(
        card,
        run,
        model_assignment,
        emitter,
        authz,
        crew_agent,
        mcp_connector,
        approval
    )]
    async fn store_agent_run(
        &self,
        subject: Subject,
        card_id: CardId,
        command: StartAgentRun,
        resume: Option<Approval>,
        delegation: Option<(AgentClientId, DelegatedToken)>,
        authority: RunAuthority,
    ) -> Stored<StartedAgentRun> {
        let mut card_repository = card_repository;
        let mut run_repository = run_repository;
        let mut model_assignment_repository = model_assignment_repository;
        let mut crew_agent_repository = crew_agent_repository;
        let mut mcp_connector_repository = mcp_connector_repository;
        let organization_id = subject.organization_id;
        let ceiling = assignee_autonomy(&tx, organization_id, card_id).await?;
        require(
            authz,
            AccessRequest::new(
                subject.clone(),
                authority.start_action(ceiling, command.allow_writes),
                ResourceKind::Card,
                Some(card_id.0),
            ),
        )
        .await?;
        let card = card_repository
            .find(organization_id, card_id)
            .await?
            .ok_or(CoreError::NotFound)?;
        if resume.is_none() {
            card.ensure_version(command.expected_version)?;
        }
        let Some(agent_id) = card.attributes.assignee_agent_id else {
            return Ok(Err(AgentRunRefusal::NoAssignee));
        };
        let Some(agent) = crew_agent_repository
            .find(organization_id, agent_id)
            .await?
        else {
            return Ok(Err(AgentRunRefusal::NoAssignee));
        };
        if agent.archived {
            return Ok(Err(AgentRunRefusal::AgentArchived));
        }
        if agent.paused {
            return Ok(Err(AgentRunRefusal::AgentPaused));
        }
        if resume.is_some() && !agent.autonomy().permits_approved_writes() {
            return Ok(Err(AgentRunRefusal::AgentReadOnly));
        }
        if let Some(spent) = self.spent_budget_of(&tx, &agent).await? {
            return Ok(Err(AgentRunRefusal::BudgetSpent(holder_of(&spent, &agent))));
        }
        let active = PgAgentIdentityRepository::new(&tx, None)
            .summary(organization_id, agent.id)
            .await?
            .is_some_and(|identity| identity.status == IdentityStatus::Active);
        if !active {
            return Ok(Err(AgentRunRefusal::IdentityNotActive));
        }
        if delegation
            .as_ref()
            .is_some_and(|(client, _)| *client != AgentClientId::of(agent.id))
        {
            return Err(CoreError::Conflict("the card's agent changed".into()));
        }
        let mut keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        let enabled = enabled_keys(&mut keys, organization_id, &subject.id).await?;
        let connected = kinds_for(&enabled, KeyUse::Direct);
        let asked = asked_model(command.model.as_deref(), &card);
        let model = match run_model_of(asked, &connected) {
            Ok(model) => model,
            Err(refusal) => {
                let wanted = asked.and_then(Harness::of_model).map(Harness::provider);
                return Ok(Err(wanted
                    .and_then(|kind| repository_only(&enabled, Some(kind)))
                    .unwrap_or(refusal)));
            }
        };
        if chooses_provider(&agent, model.as_ref()) {
            if let Err(refusal) = serve_choices(
                &mut keys,
                organization_id,
                &subject.id,
                &agent,
                KeyUse::Direct,
            )
            .await?
            {
                return Ok(Err(refusal.into()));
            }
        } else if connected.is_empty() {
            return Ok(Err(
                repository_only(&enabled, None).unwrap_or(AgentRunRefusal::NoProvider)
            ));
        }
        let usable = mcp_connector_repository
            .list(organization_id, Some(false))
            .await?;
        let effective =
            usable_connectors(&tx, organization_id, &card, &agent.connector_grants).await?;
        let granted: Vec<&McpConnector> = effective
            .iter()
            .filter_map(|slug| {
                usable
                    .iter()
                    .find(|connector| connector.slug.as_str() == *slug)
            })
            .collect();
        let connected = PgMcpConnectionRepository::new(&tx, self.secrets.as_deref())
            .expiries(organization_id, &subject.id)
            .await?;
        if let Some(missing) = granted
            .iter()
            .find(|connector| !connected.iter().any(|(id, _)| *id == connector.id))
        {
            return Ok(Err(AgentRunRefusal::NotConnected(
                missing.slug.as_str().to_owned(),
            )));
        }
        if run_repository.has_active_execution(card_id).await? {
            return Err(CoreError::Conflict("execution_already_active".into()));
        }
        let now = Utc::now().trunc_subsecs(6);
        let (mut run, queued) =
            Run::queue_agent_task(organization_id, card_id, subject.id.clone(), now);
        run.models = model_assignment_repository.get(organization_id).await?;
        run_repository.insert(&run).await?;
        emitter.emit(&queued)?;
        PgAgentTaskRepository::new(&tx)
            .insert(&AgentTask {
                run_id: run.id,
                organization_id,
                card_id,
                agent_id: agent.id,
                allow_writes: command.allow_writes,
                model: model.as_ref().map(RunModel::model_ref),
                created_by: subject.id.clone(),
                created_at: now,
            })
            .await?;
        if let Some((client, token)) = &delegation {
            PgDelegationVault::new(&tx, self.cipher()?)
                .store(run.id, client.as_str(), token)
                .await?;
        }
        if let Some(approval) = resume {
            ApprovalService::new(approval_repository, emitter, authz)
                .link_resumed(&approval, run.id, subject.id, now)
                .await?;
        }
        Ok(Ok(StartedAgentRun {
            run_id: run.id,
            model: model.map(|model| model.as_str().to_owned()),
        }))
    }

    /// The read-only half of `start_agent_repository_run`, so a handler can
    /// refuse before it calls GitHub; the run checks everything again.
    pub async fn check_agent_repository_run(
        &self,
        subject: Subject,
        card_id: CardId,
        command: StartAgentRun,
        target: &RepositoryTarget,
    ) -> Result<(), AgentRunError> {
        self.vetted_repository_run(subject, card_id, command, target)
            .await??;
        Ok(())
    }

    #[transactional()]
    async fn vetted_repository_run(
        &self,
        subject: Subject,
        card_id: CardId,
        command: StartAgentRun,
        target: &RepositoryTarget,
    ) -> Stored<()> {
        Ok(self
            .vet_repository_run(
                &tx,
                &subject,
                card_id,
                command,
                target,
                Vetting {
                    check_version: true,
                    authority: RunAuthority::Member,
                    approved: false,
                },
            )
            .await?
            .map(|_| ()))
    }

    /// Starts an execution of the card's agent on `target`: read-only audit
    /// unless writes are allowed, then the usual branch and draft pull request.
    pub async fn start_agent_repository_run(
        &self,
        subject: Subject,
        card_id: CardId,
        command: StartAgentRun,
        target: RepositoryTarget,
    ) -> Result<StartedAgentRun, AgentRunError> {
        Ok(self
            .store_agent_repository_run(
                subject,
                card_id,
                command,
                target,
                None,
                RunAuthority::Member,
            )
            .await??)
    }

    /// The repository run of a subtask, started for the agent acting in
    /// `subject`: `card.delegate` stands for the member's start and execute.
    pub(super) async fn start_subtask_repository_run(
        &self,
        subject: Subject,
        card_id: CardId,
        command: StartAgentRun,
        target: RepositoryTarget,
    ) -> Result<StartedAgentRun, AgentRunError> {
        Ok(self
            .store_agent_repository_run(
                subject,
                card_id,
                command,
                target,
                None,
                RunAuthority::DelegatingAgent,
            )
            .await??)
    }

    /// Starts the change run that carries out an approved plan, for
    /// `subject`, on the repository and base branch the plan was written on.
    /// The card version is not checked; its agent must still be the one
    /// that wrote the plan.
    pub(super) async fn start_applied_repository_run(
        &self,
        subject: Subject,
        card_id: CardId,
        target: RepositoryTarget,
        approval: Approval,
    ) -> Result<StartedAgentRun, AgentRunError> {
        let command = StartAgentRun {
            expected_version: 0,
            allow_writes: true,
            model: None,
        };
        Ok(self
            .store_agent_repository_run(
                subject,
                card_id,
                command,
                target,
                Some(approval),
                RunAuthority::Member,
            )
            .await??)
    }

    #[transactional(run, model_assignment, emitter, approval, authz)]
    async fn store_agent_repository_run(
        &self,
        subject: Subject,
        card_id: CardId,
        command: StartAgentRun,
        target: RepositoryTarget,
        applied: Option<Approval>,
        authority: RunAuthority,
    ) -> Stored<StartedAgentRun> {
        let mut run_repository = run_repository;
        let mut model_assignment_repository = model_assignment_repository;
        let base_branch = target
            .base_branch
            .clone()
            .ok_or_else(|| CoreError::Invalid("the base branch is unknown".into()))?;
        let allow_writes = command.allow_writes;
        let VettedRun { agent, model } = match self
            .vet_repository_run(
                &tx,
                &subject,
                card_id,
                command,
                &target,
                Vetting {
                    check_version: applied.is_none(),
                    authority,
                    approved: applied.is_some(),
                },
            )
            .await?
        {
            Ok(vetted) => vetted,
            Err(refusal) => return Ok(Err(refusal)),
        };
        if applied
            .as_ref()
            .is_some_and(|approval| approval.requested_by_agent_id != Some(agent.id))
        {
            return Err(CoreError::Conflict(
                "l'agent de la carte a changé depuis le plan : relancez-le pour un nouveau plan"
                    .into(),
            ));
        }
        let organization_id = subject.organization_id;
        let now = Utc::now().trunc_subsecs(6);
        let (mut run, queued) = Run::queue_execution(
            organization_id,
            card_id,
            target.repository,
            base_branch,
            target.extra_repositories.into_vec(),
            subject.id.clone(),
            now,
        );
        run.models = model_assignment_repository.get(organization_id).await?;
        run_repository.insert(&run).await?;
        emitter.emit(&queued)?;
        PgAgentTaskRepository::new(&tx)
            .insert(&AgentTask {
                run_id: run.id,
                organization_id,
                card_id,
                agent_id: agent.id,
                allow_writes,
                model: model.as_ref().map(RunModel::model_ref),
                created_by: subject.id.clone(),
                created_at: now,
            })
            .await?;
        if let Some(approval) = applied {
            ApprovalService::new(approval_repository, emitter, authz)
                .link_applied(&approval, run.id, subject.id)
                .await?;
        }
        Ok(Ok(StartedAgentRun {
            run_id: run.id,
            model: model.map(|model| model.as_str().to_owned()),
        }))
    }

    /// Everything a repository run of the card's agent needs, in the order a
    /// person can fix it.
    async fn vet_repository_run(
        &self,
        tx: &SharedTx<'_>,
        subject: &Subject,
        card_id: CardId,
        command: StartAgentRun,
        target: &RepositoryTarget,
        vetting: Vetting,
    ) -> Stored<VettedRun> {
        let Vetting {
            check_version,
            authority,
            approved,
        } = vetting;
        let organization_id = subject.organization_id;
        let ceiling = assignee_autonomy(tx, organization_id, card_id).await?;
        let unapproved_writes = command.allow_writes && !approved;
        require(
            &self.authz,
            AccessRequest::new(
                subject.clone(),
                authority.start_action(ceiling, unapproved_writes),
                ResourceKind::Card,
                Some(card_id.0),
            ),
        )
        .await?;
        if command.allow_writes && authority == RunAuthority::Member {
            require(
                &self.authz,
                AccessRequest::new(
                    subject.clone(),
                    Action::CardExecute {
                        autonomy: ceiling,
                        allow_writes: unapproved_writes,
                    },
                    ResourceKind::Card,
                    Some(card_id.0),
                ),
            )
            .await?;
        }
        let card = PgCardRepository::new(tx)
            .find(organization_id, card_id)
            .await?
            .ok_or(CoreError::NotFound)?;
        if check_version {
            card.ensure_version(command.expected_version)?;
        }
        let Some(agent_id) = card.attributes.assignee_agent_id else {
            return Ok(Err(AgentRunRefusal::NoAssignee));
        };
        let Some(agent) = PgCrewRepository::new(tx)
            .find(organization_id, agent_id)
            .await?
        else {
            return Ok(Err(AgentRunRefusal::NoAssignee));
        };
        if agent.archived {
            return Ok(Err(AgentRunRefusal::AgentArchived));
        }
        if agent.paused {
            return Ok(Err(AgentRunRefusal::AgentPaused));
        }
        if approved && !agent.autonomy().permits_approved_writes() {
            return Ok(Err(AgentRunRefusal::AgentReadOnly));
        }
        let mut keys = PgProviderKeyRepository::new(tx, self.secrets.as_deref());
        let enabled = enabled_keys(&mut keys, organization_id, &subject.id).await?;
        let connected = kinds_for(&enabled, KeyUse::Harness);
        let model = match run_model_of(asked_model(command.model.as_deref(), &card), &connected) {
            Ok(model) => model,
            Err(refusal) => return Ok(Err(refusal)),
        };
        if let Some(spent) = self.spent_budget_of(tx, &agent).await? {
            return Ok(Err(AgentRunRefusal::BudgetSpent(holder_of(&spent, &agent))));
        }
        let mut parents: Option<Vec<(Card, CrewAgent)>> = None;
        for repository in
            std::iter::once(&target.repository).chain(target.extra_repositories.as_slice())
        {
            if may_work_on(&agent, repository, &card) {
                continue;
            }
            if parents.is_none() {
                parents = Some(delegating_parents(tx, organization_id, &card).await?);
            }
            let chain: Vec<Delegator<'_>> = parents
                .iter()
                .flatten()
                .map(|(card, agent)| Delegator { card, agent })
                .collect();
            if !delegated(repository, &card, &chain) {
                return Ok(Err(AgentRunRefusal::RepositoryNotGranted(
                    repository.to_string(),
                )));
            }
        }
        if PgGithubInstallationRepository::new(tx)
            .get(organization_id)
            .await?
            .is_none()
        {
            return Ok(Err(AgentRunRefusal::GithubNotConnected));
        }
        if let Some(status) = executor_status_in(tx).await?
            && !status.enabled
        {
            return Ok(Err(AgentRunRefusal::ExecutorDisabled(
                status
                    .reason
                    .unwrap_or_else(|| "no executor is available".into()),
            )));
        }
        if chooses_provider(&agent, model.as_ref()) {
            if let Err(refusal) = serve_choices(
                &mut keys,
                organization_id,
                &subject.id,
                &agent,
                KeyUse::Harness,
            )
            .await?
            {
                return Ok(Err(refusal.into()));
            }
        } else {
            // The executor's default harness is Claude Code: an agent whose
            // model no harness accepts runs there.
            let needed = model.as_ref().map_or_else(
                || {
                    harness_of_agent(&agent.model)
                        .map_or(ProviderKind::Anthropic, Harness::provider)
                },
                |model| model.harness().provider(),
            );
            if !connected.contains(&needed) {
                return Ok(Err(AgentRunRefusal::NoProvider));
            }
        }
        if PgRunRepository::new(tx)
            .has_active_execution(card_id)
            .await?
        {
            return Err(CoreError::Conflict("execution_already_active".into()));
        }
        Ok(Ok(VettedRun { agent, model }))
    }

    #[transactional()]
    pub(super) async fn freeze_agent_task_model(
        &self,
        organization_id: OrganizationId,
        run_id: RunId,
        model: &ModelRef,
    ) -> Result<ModelRef, CoreError> {
        PgAgentTaskRepository::new(&tx)
            .freeze_model(organization_id, run_id, model)
            .await
    }

    pub async fn is_agent_task_run(&self, id: RunId) -> Result<bool, CoreError> {
        sqlx::query_scalar::<_, bool>("SELECT 'agent_task' = ANY(pipeline) FROM runs WHERE id = $1")
            .bind(id.0)
            .fetch_optional(&self.pool)
            .await
            .map(|found| found.unwrap_or(false))
            .map_err(|error| CoreError::Database(error.to_string()))
    }

    /// `None` for an execution no agent was asked to run (a worksite). An
    /// execution whose agent vanished is refused rather than run without it.
    #[transactional(crew_agent, skill, approval, agent_memory)]
    pub async fn execution_agent_source(
        &self,
        organization_id: OrganizationId,
        run_id: RunId,
    ) -> Result<Option<ExecutionAgentSource>, CoreError> {
        let mut crew_agent_repository = crew_agent_repository;
        let mut skill_repository = skill_repository;
        let Some(task) = PgAgentTaskRepository::new(&tx)
            .find(organization_id, run_id)
            .await?
        else {
            return Ok(None);
        };
        let agent = crew_agent_repository
            .find(organization_id, task.agent_id)
            .await?
            .ok_or_else(|| CoreError::Invalid("the agent of the run is not found".into()))?;
        let skills = in_agent_order(
            skill_repository
                .active_by_slugs(organization_id, agent.skills.as_slice())
                .await?,
            &agent,
        );
        let mut approval_repository = approval_repository;
        let plan = approval_repository
            .applied_change(organization_id, run_id)
            .await?
            .and_then(|approval| approval.planned_change());
        let mut agent_memory_repository = agent_memory_repository;
        let memory = agent_memory_repository
            .find(organization_id, agent.id)
            .await?
            .map(|record| record.content)
            .unwrap_or_default();
        Ok(Some(ExecutionAgentSource {
            task,
            agent,
            skills,
            plan,
            memory,
        }))
    }

    /// What members wrote on the card, oldest first: the replies an execution
    /// reads beside the card. The system's notes on a decision count, since
    /// they carry the member's note; agents' comments are left out.
    #[transactional(card_comment)]
    pub async fn card_replies(
        &self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> Result<Vec<CardComment>, CoreError> {
        let mut card_comment_repository = card_comment_repository;
        Ok(card_comment_repository
            .list(organization_id, card_id)
            .await?
            .into_iter()
            .filter(|comment| {
                comment
                    .author
                    .actor
                    .as_deref()
                    .is_none_or(|actor| actor == SYSTEM_ACTOR)
            })
            .collect())
    }

    /// Files the plan a read-only run of `agent` wrote, as an approval on the
    /// card; it replaces a plan still waiting there.
    #[transactional(approval, emitter, authz)]
    pub async fn request_repository_change(
        &self,
        organization_id: OrganizationId,
        agent: (AgentId, &str),
        card_id: CardId,
        run_id: RunId,
        change: PlannedChange,
    ) -> Result<Approval, CoreError> {
        let approval = Approval::repository_change(
            organization_id,
            agent,
            card_id,
            run_id,
            &change,
            Utc::now().trunc_subsecs(6),
        );
        ApprovalService::new(approval_repository, emitter, authz)
            .request(approval)
            .await
    }

    #[transactional(approval, emitter, authz)]
    pub async fn request_issue_proposal(
        &self,
        organization_id: OrganizationId,
        agent: Option<(AgentId, &str)>,
        card_id: CardId,
        run_id: RunId,
        installation_id: i64,
        drafts: Vec<IssueDraft>,
    ) -> Result<Approval, CoreError> {
        let approval = Approval::issue_proposal(
            organization_id,
            agent,
            card_id,
            run_id,
            installation_id,
            &drafts,
            Utc::now().trunc_subsecs(6),
        )?;
        ApprovalService::new(approval_repository, emitter, authz)
            .request(approval)
            .await
    }

    #[transactional(card, card_comment, crew_agent, mcp_connector, skill, approval, member)]
    pub async fn agent_task_source(
        &self,
        organization_id: OrganizationId,
        run_id: RunId,
    ) -> Result<Option<AgentTaskSource>, CoreError> {
        let mut card_repository = card_repository;
        let mut card_comment_repository = card_comment_repository;
        let mut crew_agent_repository = crew_agent_repository;
        let mut mcp_connector_repository = mcp_connector_repository;
        let mut skill_repository = skill_repository;
        let mut approval_repository = approval_repository;
        let mut member_repository = member_repository;
        let Some(task) = PgAgentTaskRepository::new(&tx)
            .find(organization_id, run_id)
            .await?
        else {
            return Ok(None);
        };
        let Some(card) = card_repository.find(organization_id, task.card_id).await? else {
            return Ok(None);
        };
        let Some(agent) = crew_agent_repository
            .find(organization_id, task.agent_id)
            .await?
        else {
            return Ok(None);
        };
        let comments = card_comment_repository
            .list(organization_id, task.card_id)
            .await?;
        let usable = mcp_connector_repository
            .list(organization_id, Some(false))
            .await?;
        let connectors = usable_connectors(&tx, organization_id, &card, &agent.connector_grants)
            .await?
            .into_iter()
            .filter_map(|slug| {
                usable
                    .iter()
                    .find(|connector| connector.slug.as_str() == slug)
                    .cloned()
            })
            .collect();
        let skills = in_agent_order(
            skill_repository
                .active_by_slugs(organization_id, agent.skills.as_slice())
                .await?,
            &agent,
        );
        let mut approved_call = None;
        if let Some(grant) = approval_repository
            .grant_for_run(organization_id, run_id)
            .await?
            && let Some(approval) = approval_repository
                .find(organization_id, grant.approval_id)
                .await?
        {
            let decided_by = match approval.decided_by.as_deref() {
                Some(subject) => member_repository
                    .find(organization_id, subject)
                    .await?
                    .map(|member| member.name)
                    .filter(|name| !name.trim().is_empty()),
                None => None,
            };
            approved_call = Some(ApprovedCall {
                arguments: approval.shown_arguments(),
                decided_by: decided_by.unwrap_or_else(|| UNNAMED_MEMBER.to_owned()),
                note: approval.decision_note,
                grant,
            });
        }
        Ok(Some(AgentTaskSource {
            task,
            card,
            comments,
            agent,
            connectors,
            skills,
            approved_call,
        }))
    }

    /// Spends the run's grant when it covers this call.
    #[transactional(approval, emitter, authz)]
    pub(super) async fn use_tool_grant(
        &self,
        organization_id: OrganizationId,
        grant: &ToolGrant,
        tool: &str,
        arguments: &Value,
    ) -> Result<bool, CoreError> {
        ApprovalService::new(approval_repository, emitter, authz)
            .use_grant(organization_id, grant, tool, arguments, Utc::now())
            .await
    }

    /// The display name of a member, if known.
    #[transactional(member)]
    pub(super) async fn member_name(
        &self,
        organization_id: OrganizationId,
        subject: &str,
    ) -> Result<Option<String>, CoreError> {
        let mut member_repository = member_repository;
        Ok(member_repository
            .find(organization_id, subject)
            .await?
            .map(|member| member.name)
            .filter(|name| !name.trim().is_empty()))
    }

    pub async fn authorize_mcp_call(
        &self,
        subject: Subject,
        run_id: RunId,
        connector: &McpConnector,
        initiated: bool,
        granted: bool,
    ) -> Result<Decision, CoreError> {
        use crate::domain::authorization::ports::Authorizer;
        self.authz
            .evaluate(
                &AccessRequest::new(
                    subject,
                    Action::McpCall { initiated, granted },
                    ResourceKind::McpConnector,
                    Some(connector.id.0),
                )
                .in_run(Some(run_id)),
            )
            .await
    }

    #[transactional(card, card_comment, transcript, run, step, emitter, authz)]
    pub async fn comment_card_as_agent(
        &self,
        run_id: RunId,
        card_id: CardId,
        agent_slug: &str,
        body: String,
    ) -> Result<CardCommentId, CoreError> {
        let mut run_repository = run_repository;
        let mut step_repository = step_repository;
        let run = run_repository
            .lock(run_id)
            .await?
            .ok_or(CoreError::NotFound)?;
        if !matches!(run.subject, RunSubject::AgentTask { card_id: owner } if owner == card_id) {
            return Err(CoreError::Invalid(
                "the run does not belong to this card".into(),
            ));
        }
        let mut task_step = step_repository
            .list(run_id)
            .await?
            .into_iter()
            .find(|step| step.kind == StepKind::AgentTask);
        if let Some(posted) = task_step
            .as_ref()
            .and_then(|step| step.output.as_ref())
            .and_then(|output| output[COMMENT_ID_FIELD].as_str())
            .and_then(|id| id.parse::<uuid::Uuid>().ok())
        {
            return Ok(CardCommentId(posted));
        }
        let comment = CardService::new(
            card_repository,
            card_comment_repository,
            transcript_repository,
            emitter,
            authz,
        )
        .comment(
            Subject {
                id: run.initiated_by.clone(),
                organization_id: run.organization_id,
                actor: Some(actor_of(agent_slug)),
                is_admin: false,
            },
            card_id,
            body,
            Some(run_id),
        )
        .await?;
        if let Some(step) = task_step.as_mut() {
            let mut output = step.output.take().unwrap_or_else(|| serde_json::json!({}));
            output[COMMENT_ID_FIELD] = serde_json::json!(comment.id.0.to_string());
            step.output = Some(output);
            step_repository.save(step).await?;
        }
        Ok(comment.id)
    }
}

/// Where an agent task run stands, as the board shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStage {
    Started,
    Succeeded,
    Failed,
    Cancelled,
}

impl MatosUseCase {
    /// Keeps the card's column in step with the run. The board is a view of
    /// the run: a failed move is logged and never fails the run.
    pub async fn follow_run(&self, run: &Run, stage: TaskStage) {
        let (RunSubject::Card { card_id, .. } | RunSubject::AgentTask { card_id }) = run.subject
        else {
            return;
        };
        if let Err(error) = self.track_task_card(run, card_id, stage).await {
            tracing::warn!(run_id = %run.id, %error, "the card did not follow the run");
        }
    }

    pub(super) async fn follow_decision(&self, organization_id: OrganizationId, run_id: RunId) {
        match self.succeeded_run(organization_id, run_id).await {
            Ok(Some(run)) => self.follow_run(&run, TaskStage::Succeeded).await,
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(%run_id, %error, "the card did not follow the decision");
            }
        }
    }

    #[transactional(run)]
    async fn succeeded_run(
        &self,
        organization_id: OrganizationId,
        run_id: RunId,
    ) -> Result<Option<Run>, CoreError> {
        let mut run_repository = run_repository;
        Ok(run_repository
            .find(organization_id, run_id)
            .await?
            .map(|overview| overview.run)
            .filter(|run| run.status == RunStatus::Succeeded))
    }

    /// Moves the card of a run along with it: in progress when the run starts
    /// (a done card reopens: someone replied), done when it succeeds, back to
    /// todo when it fails or is cancelled. A run that stops on a pending
    /// approval leaves the card in progress, and a card another run took over
    /// follows that one. The run lifecycle drives the move, not an actor's
    /// choice, so the PDP is not asked; a card a human has settled, proposed
    /// or moved elsewhere is left where it is.
    #[transactional(card, approval, run, emitter)]
    pub async fn track_task_card(
        &self,
        run: &Run,
        card_id: CardId,
        stage: TaskStage,
    ) -> Result<(), CoreError> {
        let (organization_id, run_id) = (run.organization_id, run.id);
        let mut card_repository = card_repository;
        let mut approval_repository = approval_repository;
        let mut run_repository = run_repository;
        let Some(mut card) = card_repository.find(organization_id, card_id).await? else {
            return Ok(());
        };
        if run_repository.has_active_execution(card_id).await? != (stage == TaskStage::Started) {
            return Ok(());
        }
        let waiting = stage == TaskStage::Succeeded
            && approval_repository
                .list(organization_id, Some(ApprovalStatus::Pending))
                .await?
                .iter()
                .any(|approval| approval.run_id == Some(run_id));
        let to = match (stage, card.column) {
            _ if waiting => return Ok(()),
            (TaskStage::Started, Column::Todo | Column::Done) => Column::InProgress,
            (TaskStage::Succeeded, Column::Todo | Column::InProgress) => Column::Done,
            (TaskStage::Failed | TaskStage::Cancelled, Column::InProgress) => Column::Todo,
            _ => return Ok(()),
        };
        let from = card.column;
        card.column = to;
        card.touch(Utc::now());
        card_repository.update(&card).await?;
        let author = Author {
            subject: run.initiated_by.clone(),
            actor: None,
        };
        emitter.emit(&CardMoved {
            card_id: card.id.0,
            organization_id: organization_id.0,
            from: from.as_str().to_owned(),
            to: to.as_str().to_owned(),
            version: card.version,
            run_id: Some(run_id.0),
            author: CardAuthor::from(&author),
        })?;
        Ok(())
    }
}

impl MatosUseCase {
    /// The person who answered on the card while `run` was going, the latest
    /// one, with the card's version: their reply has not been read by an agent
    /// yet. Agent comments never count, so an agent never relaunches itself.
    #[transactional(card, card_comment)]
    pub(super) async fn unread_reply(
        &self,
        run: &Run,
        card_id: CardId,
    ) -> Result<Option<(Subject, i32)>, CoreError> {
        let mut card_repository = card_repository;
        let mut card_comment_repository = card_comment_repository;
        let Some(card) = card_repository.get(run.organization_id, card_id).await? else {
            return Ok(None);
        };
        if matches!(card.column, Column::Proposed | Column::Rejected) {
            return Ok(None);
        }
        let comments = card_comment_repository
            .list(run.organization_id, card_id)
            .await?;
        Ok(comments
            .into_iter()
            .rev()
            .find(|comment| comment.author.actor.is_none() && comment.created_at > run.created_at)
            .map(|comment| {
                (
                    Subject {
                        id: comment.author.subject,
                        organization_id: run.organization_id,
                        actor: None,
                        is_admin: false,
                    },
                    card.version,
                )
            }))
    }

    /// Starts the card's agent again when someone replied while `run` was
    /// going: the reply would otherwise wait for a click. The new run reads
    /// the whole thread, the reply included, as the person who wrote it.
    pub async fn relaunch_on_reply(
        &self,
        run: &Run,
        card_id: CardId,
    ) -> Result<Option<StartedAgentRun>, AgentRunError> {
        let Some((subject, version)) = self.unread_reply(run, card_id).await? else {
            return Ok(None);
        };
        let command = StartAgentRun {
            expected_version: version,
            allow_writes: false,
            model: None,
        };
        match self.start_agent_run(subject, card_id, command).await {
            Ok(started) => Ok(Some(started)),
            Err(AgentRunError::Core(CoreError::Conflict(_))) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub async fn relaunch_repository_on_reply(
        &self,
        run: &Run,
    ) -> Result<Option<StartedAgentRun>, AgentRunError> {
        let RunSubject::Card {
            card_id,
            repository,
            base_branch,
            extra_repositories,
        } = &run.subject
        else {
            return Ok(None);
        };
        let Some((subject, version)) = self.unread_reply(run, *card_id).await? else {
            return Ok(None);
        };
        let target = RepositoryTarget {
            repository: repository.clone(),
            base_branch: Some(base_branch.clone()),
            extra_repositories: ExtraRepositories::new(repository, extra_repositories.clone())?,
        };
        let command = StartAgentRun {
            expected_version: version,
            allow_writes: false,
            model: None,
        };
        let started = match self
            .check_agent_repository_run(subject.clone(), *card_id, command.clone(), &target)
            .await
        {
            Ok(()) => {
                self.start_agent_repository_run(subject, *card_id, command, target)
                    .await
            }
            Err(error) => Err(error),
        };
        match started {
            Ok(started) => Ok(Some(started)),
            Err(AgentRunError::Core(CoreError::Conflict(_))) => Ok(None),
            Err(error) => Err(error),
        }
    }
}
