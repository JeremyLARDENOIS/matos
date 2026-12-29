use super::{FallbackCause, RoutedAgent, RoutingCandidate, RoutingRequest, ports::TaskRouter};
use crate::domain::{agent::Usage, provider::ModelTarget};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutingPlan {
    Ask {
        target: ModelTarget,
        request: RoutingRequest,
    },
    Fallback(FallbackCause),
}

pub fn plan(
    task: &str,
    candidates: Vec<RoutingCandidate>,
    target: Option<ModelTarget>,
) -> RoutingPlan {
    if candidates.is_empty() {
        return RoutingPlan::Fallback(FallbackCause::NoCandidates);
    }
    match target {
        Some(target) => RoutingPlan::Ask {
            target,
            request: RoutingRequest::new(task, candidates),
        },
        None => RoutingPlan::Fallback(FallbackCause::NoRouter),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub outcome: Result<RoutedAgent, FallbackCause>,
    pub usage: Option<Usage>,
}

pub async fn route_task<R: TaskRouter>(
    router: &R,
    target: &ModelTarget,
    request: &RoutingRequest,
) -> Verdict {
    match router.route(target, request).await {
        Ok(answer) => Verdict {
            outcome: RoutedAgent::try_from((request.candidates.as_slice(), &answer)),
            usage: Some(answer.usage),
        },
        Err(error) => {
            tracing::warn!(%error, "the router failed, the task goes to the generalist");
            Verdict {
                outcome: Err(FallbackCause::ProviderError),
                usage: None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use matos_common::{AgentId, CoreError};

    use super::*;
    use crate::domain::{
        provider::{ModelRef, ProviderKind},
        routing::{RouterAnswer, ports::MockTaskRouter},
    };

    fn target() -> ModelTarget {
        ModelTarget {
            model: ModelRef {
                provider: ProviderKind::OpenAiCompatible,
                model: "router".into(),
                key: None,
            },
            access: None,
            fallbacks: Vec::new(),
            effort: None,
        }
    }

    fn candidate() -> RoutingCandidate {
        RoutingCandidate {
            id: AgentId::new(),
            name: "Rust".into(),
            role: "Optimisation mémoire".into(),
            description: String::new(),
            skills: vec!["rust".into()],
        }
    }

    fn usage() -> Usage {
        Usage {
            model: "router".into(),
            input_tokens: 40,
            output_tokens: 8,
            ..Default::default()
        }
    }

    #[test]
    fn no_candidate_or_no_router_is_a_fallback_without_a_call() {
        assert_eq!(
            plan("t", Vec::new(), Some(target())),
            RoutingPlan::Fallback(FallbackCause::NoCandidates)
        );
        assert_eq!(
            plan("t", vec![candidate()], None),
            RoutingPlan::Fallback(FallbackCause::NoRouter)
        );
        assert!(matches!(
            plan("t", vec![candidate()], Some(target())),
            RoutingPlan::Ask { .. }
        ));
    }

    #[tokio::test]
    async fn a_valid_answer_routes_and_keeps_the_usage() {
        let chosen = candidate();
        let id = chosen.id;
        let mut router = MockTaskRouter::new();
        router.expect_route().returning(move |_, _| {
            Box::pin(async move {
                Ok(RouterAnswer {
                    agent_id: id.0.to_string(),
                    reason: "Parser Rust.".into(),
                    usage: usage(),
                })
            })
        });
        let verdict = route_task(
            &router,
            &target(),
            &RoutingRequest::new("réduis", vec![chosen]),
        )
        .await;
        assert_eq!(verdict.outcome.unwrap().agent_id(), id);
        assert_eq!(verdict.usage, Some(usage()));
    }

    #[tokio::test]
    async fn an_out_of_list_answer_is_invalid_but_still_billed() {
        let mut router = MockTaskRouter::new();
        router.expect_route().returning(|_, _| {
            Box::pin(async {
                Ok(RouterAnswer {
                    agent_id: AgentId::new().0.to_string(),
                    reason: String::new(),
                    usage: usage(),
                })
            })
        });
        let verdict = route_task(
            &router,
            &target(),
            &RoutingRequest::new("t", vec![candidate()]),
        )
        .await;
        assert_eq!(verdict.outcome, Err(FallbackCause::InvalidAnswer));
        assert_eq!(verdict.usage, Some(usage()));
    }

    #[tokio::test]
    async fn a_provider_error_falls_back() {
        let mut router = MockTaskRouter::new();
        router
            .expect_route()
            .returning(|_, _| Box::pin(async { Err(CoreError::Internal("down".into())) }));
        let verdict = route_task(
            &router,
            &target(),
            &RoutingRequest::new("t", vec![candidate()]),
        )
        .await;
        assert_eq!(verdict.outcome, Err(FallbackCause::ProviderError));
        assert_eq!(verdict.usage, None);
    }
}
