use chrono::Utc;
use matos_common::{AgentId, CardId, CoreError, OrganizationId};
use matos_events::card::{CardAuthor, CardRerouted, CardRouted};
use matos_macros::transactional;
use uuid::Uuid;

use super::MatosUseCase;
use crate::{
    domain::{
        agent::Usage,
        authorization::{AccessRequest, Action, ResourceKind, Subject, require},
        budget::{
            ReservationStatus, ports::BudgetRepository, prices::PriceBook, reservation::estimate,
        },
        card::{
            Card,
            edit::{CardEditService, EditCard},
            ports::CardRepository,
        },
        client::links::Change,
        crew::{CrewAgent, service::CrewService},
        event::ports::EventEmitter,
        execution::RepositoryRef,
        provider::{ModelTarget, service::ProviderService},
        routing::{
            CardRouting, FallbackCause, PROMPT_OVERHEAD_BYTES, ROUTER_MAX_OUTPUT_TOKENS,
            RoutingChange, RoutingDecision, candidates,
            ports::{CardRoutingRepository, TaskRouter},
            service::{RoutingPlan, plan, route_task},
        },
    },
    infrastructure::{
        card::postgres::PgCardRepository, provider::postgres::PgProviderKeyRepository,
    },
};

pub struct RouteCard {
    pub card_id: CardId,
    pub expected_version: i32,
    pub task: String,
    pub repositories: Vec<RepositoryRef>,
}

pub struct RoutedCard {
    pub card: Card,
    pub routing: CardRouting,
}

struct Prepared {
    agents: Vec<CrewAgent>,
    generalist: CrewAgent,
    target: Option<ModelTarget>,
}

struct Settled {
    agent_id: AgentId,
    decision: RoutingDecision,
    router_model: Option<String>,
    usage: Option<Usage>,
    cost_micros: i64,
    reservation_id: Option<Uuid>,
}

impl Settled {
    fn fallback(generalist: AgentId, cause: FallbackCause) -> Self {
        Self {
            agent_id: generalist,
            decision: RoutingDecision::Fallback(cause),
            router_model: None,
            usage: None,
            cost_micros: 0,
            reservation_id: None,
        }
    }
}

impl MatosUseCase {
    /// Confides the card to the specialized agent the Routeur picks among
    /// those the caller could pick by hand, or to the Généraliste when it
    /// cannot. Grants nothing: the agent's run starts through the usual path.
    pub async fn route_card<R: TaskRouter>(
        &self,
        subject: Subject,
        command: RouteCard,
        router: &R,
        prices: &PriceBook,
    ) -> Result<RoutedCard, CoreError> {
        let prepared = self.prepare_routing(subject.clone()).await?;
        let generalist = prepared.generalist.id;
        let listed = candidates(&prepared.agents, &command.repositories);
        let settled = match plan(&command.task, listed, prepared.target) {
            RoutingPlan::Fallback(cause) => Settled::fallback(generalist, cause),
            RoutingPlan::Ask { target, request } => {
                let pricing = prices
                    .price_of(target.model.provider, &target.model.model)
                    .pricing;
                let estimate_micros = estimate(
                    &pricing,
                    request.size_bytes() + PROMPT_OVERHEAD_BYTES,
                    ROUTER_MAX_OUTPUT_TOKENS,
                );
                let reservation = self
                    .reserve_for_card(subject.organization_id, command.card_id, estimate_micros)
                    .await?;
                if reservation.status != ReservationStatus::Reserved {
                    Settled {
                        reservation_id: Some(reservation.id),
                        ..Settled::fallback(generalist, FallbackCause::BudgetSpent)
                    }
                } else {
                    let verdict = route_task(router, &target, &request).await;
                    let cost_micros = verdict
                        .usage
                        .as_ref()
                        .map_or(0, |usage| pricing.cost_micros(usage));
                    let (agent_id, decision) = match verdict.outcome {
                        Ok(routed) => (
                            routed.agent_id(),
                            RoutingDecision::Routed {
                                reason: routed.reason().to_owned(),
                            },
                        ),
                        Err(cause) => (generalist, RoutingDecision::Fallback(cause)),
                    };
                    Settled {
                        agent_id,
                        decision,
                        router_model: Some(target.model.model),
                        usage: verdict.usage,
                        cost_micros,
                        reservation_id: Some(reservation.id),
                    }
                }
            }
        };
        self.settle_routing(subject, command, settled).await
    }

    #[transactional(crew_agent, model_assignment, authz)]
    async fn prepare_routing(&self, subject: Subject) -> Result<Prepared, CoreError> {
        let organization_id = subject.organization_id;
        let agents = CrewService::new(crew_agent_repository, authz)
            .list(subject.clone(), Some(false))
            .await?;
        let generalist = match agents.iter().find(|agent| agent.generalist) {
            Some(generalist) => generalist.clone(),
            None => self.ensure_generalist_in(&tx, organization_id).await?,
        };
        let provider_repository = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        let target = ProviderService::new(provider_repository, model_assignment_repository, authz)
            .router_target(subject)
            .await?;
        Ok(Prepared {
            agents,
            generalist,
            target,
        })
    }

    #[transactional(budget)]
    async fn reserve_for_card(
        &self,
        organization_id: OrganizationId,
        card_id: CardId,
        estimate_micros: i64,
    ) -> Result<crate::domain::budget::BudgetReservation, CoreError> {
        let mut budget_repository = budget_repository;
        budget_repository
            .reserve_for_card(organization_id, card_id, estimate_micros)
            .await
    }

    #[transactional(
        card,
        client,
        project,
        member,
        crew_agent,
        card_routing,
        budget,
        emitter,
        authz
    )]
    async fn settle_routing(
        &self,
        subject: Subject,
        command: RouteCard,
        settled: Settled,
    ) -> Result<RoutedCard, CoreError> {
        let mut card_routing_repository = card_routing_repository;
        let mut budget_repository = budget_repository;
        let usage = settled.usage.unwrap_or_default();
        let routing = CardRouting {
            id: Uuid::now_v7(),
            organization_id: subject.organization_id,
            card_id: command.card_id,
            routed_by: subject.id.clone(),
            agent_id: settled.agent_id,
            decision: settled.decision,
            router_model: settled.router_model,
            input_tokens: i64::try_from(usage.input_tokens).unwrap_or(i64::MAX),
            output_tokens: i64::try_from(usage.output_tokens).unwrap_or(i64::MAX),
            cost_micros: settled.cost_micros.max(0),
            change: None,
            created_at: Utc::now(),
        };
        let mut edit = EditCard::new(command.expected_version);
        edit.assignee_agent = Change::Set(routing.agent_id);
        let card = CardEditService::new(
            card_repository,
            client_repository,
            project_repository,
            member_repository,
            crew_agent_repository,
            emitter,
            authz,
        )
        .edit(subject.clone(), command.card_id, edit)
        .await?;
        card_routing_repository.record(&routing).await?;
        emitter.emit(&CardRouted {
            card_id: routing.card_id.0,
            organization_id: routing.organization_id.0,
            agent_id: routing.agent_id.0,
            reason: routing.reason().map(str::to_owned),
            fallback: routing.fallback().map(|cause| cause.as_str().to_owned()),
            router_model: routing.router_model.clone(),
            cost_micros: routing.cost_micros,
            author: author_of(&subject),
        })?;
        if let Some(reservation_id) = settled.reservation_id {
            budget_repository
                .release(reservation_id, Utc::now())
                .await?;
        }
        Ok(RoutedCard { card, routing })
    }

    /// Hands a routed card to the agent the member picked instead, keeping
    /// the Routeur's choice in the trace.
    #[transactional(
        card,
        client,
        project,
        member,
        crew_agent,
        card_routing,
        emitter,
        authz
    )]
    pub async fn change_card_agent(
        &self,
        subject: Subject,
        card_id: CardId,
        agent_id: AgentId,
    ) -> Result<RoutedCard, CoreError> {
        let organization_id = subject.organization_id;
        let mut card_routing_repository = card_routing_repository;
        let mut routing = card_routing_repository
            .get(organization_id, card_id)
            .await?
            .ok_or_else(|| CoreError::Invalid("card_not_routed".into()))?;
        let current = PgCardRepository::new(&tx)
            .get(organization_id, card_id)
            .await?
            .ok_or(CoreError::NotFound)?;
        let mut edit = EditCard::new(current.version);
        edit.assignee_agent = Change::Set(agent_id);
        let card = CardEditService::new(
            card_repository,
            client_repository,
            project_repository,
            member_repository,
            crew_agent_repository,
            emitter,
            authz,
        )
        .edit(subject.clone(), card_id, edit)
        .await?;
        let change = RoutingChange {
            agent_id,
            changed_by: subject.id.clone(),
            changed_at: Utc::now(),
        };
        card_routing_repository
            .record_change(organization_id, card_id, &change)
            .await?;
        emitter.emit(&CardRerouted {
            card_id: card_id.0,
            organization_id: organization_id.0,
            from_agent_id: routing.current_agent().0,
            agent_id: agent_id.0,
            author: author_of(&subject),
        })?;
        routing.change = Some(change);
        Ok(RoutedCard { card, routing })
    }

    #[transactional(card_routing, authz)]
    pub async fn card_routing(
        &self,
        subject: Subject,
        card_id: CardId,
    ) -> Result<Option<CardRouting>, CoreError> {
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
        let mut card_routing_repository = card_routing_repository;
        card_routing_repository.get(organization_id, card_id).await
    }
}

fn author_of(subject: &Subject) -> CardAuthor {
    CardAuthor {
        subject: subject.id.clone(),
        actor: subject.actor.clone(),
    }
}
