use chrono::{DateTime, Utc};
use matos_common::CoreError;

use super::{Session, SessionOwner, SessionStatus, ports::SessionRepository};
use crate::domain::{
    crew::CrewAgent,
    runner::{NoRunner, RunnerHarness, choose_runner, ports::RunnerRepository},
};

/// The session a turn belongs to, and whether this turn opened it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTurn {
    pub session: Session,
    pub opened: bool,
}

pub struct SessionService<S, R> {
    sessions: S,
    runners: R,
}

impl<S: SessionRepository, R: RunnerRepository> SessionService<S, R> {
    pub fn new(sessions: S, runners: R) -> Self {
        Self { sessions, runners }
    }

    /// The active session of the card for the agent, or a new one on the
    /// runner `choose_runner` picks. A session stays on its runner, which
    /// must be online to take the turn. A session of another CLI is closed:
    /// its CLI session cannot be resumed by this one.
    pub async fn find_or_open(
        &mut self,
        owner: SessionOwner,
        agent: &CrewAgent,
        harness: RunnerHarness,
        now: DateTime<Utc>,
    ) -> Result<Result<SessionTurn, NoRunner>, CoreError> {
        let runners = self.runners.list().await?;
        if let Some(session) = self
            .sessions
            .find_active(owner.organization_id, owner.card_id, owner.agent_id)
            .await?
        {
            if session.harness == harness {
                let online = runners
                    .iter()
                    .any(|runner| runner.id == session.runner_id && runner.is_online(now));
                if !online {
                    return Ok(Err(NoRunner::Offline(
                        session.runner_id.as_str().to_owned(),
                    )));
                }
                return Ok(Ok(SessionTurn {
                    session,
                    opened: false,
                }));
            }
            self.sessions
                .set_status(session.id, SessionStatus::Closed)
                .await?;
        }
        let runner_id = match choose_runner(agent, &runners, now) {
            Ok(runner_id) => runner_id,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let session = Session::open(owner, runner_id, harness, now);
        self.sessions.insert(&session).await?;
        Ok(Ok(SessionTurn {
            session,
            opened: true,
        }))
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;
    use matos_common::{CardId, OrganizationId};
    use mockall::predicate::eq;

    use super::*;
    use crate::domain::{
        runner::{Runner, RunnerId, ports::MockRunnerRepository},
        session::ports::MockSessionRepository,
    };

    fn runner(id: &str, now: DateTime<Utc>, seen_secs_ago: i64) -> Runner {
        Runner {
            id: RunnerId::try_from(id.to_owned()).unwrap(),
            name: id.into(),
            harnesses: vec![],
            labels: vec![],
            heartbeat_secs: 10,
            last_seen_at: now - Duration::seconds(seen_secs_ago),
        }
    }

    fn owner(agent: &CrewAgent) -> SessionOwner {
        SessionOwner {
            organization_id: agent.organization_id,
            card_id: CardId::new(),
            agent_id: agent.id,
        }
    }

    fn agent() -> CrewAgent {
        crate::domain::crew::tests::agent(OrganizationId::new(), "dev")
    }

    fn runners(list: Vec<Runner>) -> MockRunnerRepository {
        let mut runners = MockRunnerRepository::new();
        runners
            .expect_list()
            .returning(move || Box::pin(std::future::ready(Ok(list.clone()))));
        runners
    }

    #[tokio::test]
    async fn the_active_session_is_kept_on_its_runner() {
        let now = Utc::now();
        let agent = agent();
        let owner = owner(&agent);
        let existing = Session::open(
            owner,
            RunnerId::try_from("vm2".to_owned()).unwrap(),
            RunnerHarness::Claude,
            now,
        );
        let mut sessions = MockSessionRepository::new();
        let found = existing.clone();
        sessions
            .expect_find_active()
            .returning(move |_, _, _| Box::pin(std::future::ready(Ok(Some(found.clone())))));
        sessions.expect_insert().never();
        let mut service = SessionService::new(
            sessions,
            runners(vec![runner("poste", now, 1), runner("vm2", now, 1)]),
        );

        let turn = service
            .find_or_open(owner, &agent, RunnerHarness::Claude, now)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(
            turn,
            SessionTurn {
                session: existing,
                opened: false
            }
        );
    }

    #[tokio::test]
    async fn a_session_whose_runner_is_gone_refuses_the_turn() {
        let now = Utc::now();
        let agent = agent();
        let owner = owner(&agent);
        let existing = Session::open(
            owner,
            RunnerId::try_from("vm2".to_owned()).unwrap(),
            RunnerHarness::Claude,
            now,
        );
        let mut sessions = MockSessionRepository::new();
        sessions
            .expect_find_active()
            .returning(move |_, _, _| Box::pin(std::future::ready(Ok(Some(existing.clone())))));
        let mut service = SessionService::new(
            sessions,
            runners(vec![runner("poste", now, 1), runner("vm2", now, 600)]),
        );

        let refused = service
            .find_or_open(owner, &agent, RunnerHarness::Claude, now)
            .await
            .unwrap();

        assert_eq!(refused, Err(NoRunner::Offline("vm2".into())));
    }

    #[tokio::test]
    async fn a_first_turn_opens_a_session_on_the_only_online_runner() {
        let now = Utc::now();
        let agent = agent();
        let owner = owner(&agent);
        let mut sessions = MockSessionRepository::new();
        sessions
            .expect_find_active()
            .returning(|_, _, _| Box::pin(std::future::ready(Ok(None))));
        sessions
            .expect_insert()
            .times(1)
            .returning(|_| Box::pin(std::future::ready(Ok(()))));
        let mut service = SessionService::new(
            sessions,
            runners(vec![runner("poste", now, 1), runner("vieux", now, 3600)]),
        );

        let turn = service
            .find_or_open(owner, &agent, RunnerHarness::Claude, now)
            .await
            .unwrap()
            .unwrap();

        assert!(turn.opened);
        assert_eq!(turn.session.runner_id.as_str(), "poste");
        assert_eq!(turn.session.card_id, owner.card_id);
        assert_eq!(turn.session.agent_id, owner.agent_id);
    }

    #[tokio::test]
    async fn another_cli_closes_the_session_and_opens_a_new_one() {
        let now = Utc::now();
        let agent = agent();
        let owner = owner(&agent);
        let existing = Session::open(
            owner,
            RunnerId::try_from("poste".to_owned()).unwrap(),
            RunnerHarness::Claude,
            now,
        );
        let closed = existing.id;
        let mut sessions = MockSessionRepository::new();
        sessions
            .expect_find_active()
            .returning(move |_, _, _| Box::pin(std::future::ready(Ok(Some(existing.clone())))));
        sessions
            .expect_set_status()
            .with(eq(closed), eq(SessionStatus::Closed))
            .times(1)
            .returning(|_, _| Box::pin(std::future::ready(Ok(()))));
        sessions
            .expect_insert()
            .times(1)
            .returning(|_| Box::pin(std::future::ready(Ok(()))));
        let mut service = SessionService::new(sessions, runners(vec![runner("poste", now, 1)]));

        let turn = service
            .find_or_open(owner, &agent, RunnerHarness::Codex, now)
            .await
            .unwrap()
            .unwrap();

        assert!(turn.opened);
        assert_ne!(turn.session.id, closed);
        assert_eq!(turn.session.harness, RunnerHarness::Codex);
    }
}
