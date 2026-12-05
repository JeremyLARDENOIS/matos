//! matos → runners, on [`crate::JOBS_TOPIC`].

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Harness, RunnerId};

/// Every job names the runner it is for: a session stays on the runner that
/// holds its workspace, so a job is never left for any runner to take. Each
/// runner reads the topic and keeps only its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Job {
    #[serde(rename = "turn.start")]
    TurnStart(TurnStart),
    #[serde(rename = "turn.cancel")]
    TurnCancel(TurnCancel),
    #[serde(rename = "session.integrate")]
    SessionIntegrate(SessionIntegrate),
}

impl Job {
    pub fn runner_id(&self) -> &RunnerId {
        match self {
            Self::TurnStart(start) => &start.runner_id,
            Self::TurnCancel(cancel) => &cancel.runner_id,
            Self::SessionIntegrate(integrate) => &integrate.runner_id,
        }
    }

    /// The partition key: the jobs of one session stay in order.
    pub fn session_id(&self) -> Uuid {
        match self {
            Self::TurnStart(start) => start.session_id,
            Self::TurnCancel(cancel) => cancel.session_id,
            Self::SessionIntegrate(integrate) => integrate.session_id,
        }
    }
}

/// One turn of a session: one prompt, answered by one run of the CLI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TurnStart {
    pub run_id: Uuid,
    pub session_id: Uuid,
    pub runner_id: RunnerId,
    pub harness: Harness,
    /// `None` keeps the CLI's own default model.
    pub model: Option<String>,
    pub workspace: Workspace,
    /// The CLI session to resume, as the runner reported it in
    /// `session.started`. `None` on a session's first turn, or after a
    /// harness change: the CLI then starts a new session. Sent back by matos
    /// so a runner that lost its own record can still resume.
    pub cli_session_id: Option<String>,
    /// What the person asked, as they wrote it.
    pub prompt: String,
    /// matos's standing instructions for the agent, sent apart from the
    /// prompt so the runner can give them to the CLI as such.
    pub instructions: Option<String>,
    pub limits: Limits,
    /// Push the session branch to the forge once the turn added commits,
    /// after the runner's guard checked the branch's changes. Absent from a
    /// message of an older matos: nothing is pushed.
    #[serde(default)]
    pub push: bool,
    /// Who the turn is for. Absent from a message of an older matos: an
    /// author's turn.
    #[serde(default)]
    pub role: TurnRole,
}

/// The part a turn plays in its session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnRole {
    /// The session's agent works: it may change the working copy, commit,
    /// and its CLI session is the one the next turns resume.
    #[default]
    Author,
    /// Another agent reviews what the author committed, in the same working
    /// copy, read-only: a fresh CLI session that is neither resumed nor
    /// recorded, nothing written, committed or pushed. The runner refuses a
    /// working copy with uncommitted changes, and the turn's last message
    /// ends with the verdict, a fenced JSON block.
    Reviewer,
}

/// Where the session works. The runner clones `repository` on the
/// session's first turn and keeps the clone for the next ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    /// A URL the runner's own git credentials can clone.
    pub repository: String,
    pub base_branch: String,
    /// The session's branch, created from `base_branch` on the first turn.
    pub branch: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// The turn is stopped once it runs longer than this.
    pub deadline_secs: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnCancel {
    pub run_id: Uuid,
    pub session_id: Uuid,
    pub runner_id: RunnerId,
}

/// Integrates a session's branch into a target branch of the forge, with
/// the runner's own credentials. Not a turn: no CLI runs, and matos matches
/// the answer, `session.integrated`, by `integration_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionIntegrate {
    /// Chosen by matos for this request: an answer with another id is stale.
    pub integration_id: Uuid,
    pub session_id: Uuid,
    pub runner_id: RunnerId,
    /// The URL the runner fetches from and pushes to: the session's
    /// repository, as `turn.start` sent it. The working copy's own remote is
    /// not trusted, since the agent can change it.
    pub repository: String,
    /// The session's branch.
    pub branch: String,
    pub mode: IntegrationMode,
    /// The branch the work lands on, such as `main`.
    pub target_branch: String,
    /// The pull request's title and body; unused by a direct push.
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationMode {
    /// Push the session branch and open a pull request into the target.
    PullRequest,
    /// Rebase the session branch on the target and push it there, fast
    /// forward only.
    Direct,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::Envelope;

    fn start() -> TurnStart {
        TurnStart {
            run_id: Uuid::nil(),
            session_id: Uuid::max(),
            runner_id: RunnerId::try_from("poste-local".to_owned()).unwrap(),
            harness: Harness::Claude,
            model: None,
            workspace: Workspace {
                repository: "git@forge.example:jerem/matos.git".into(),
                base_branch: "main".into(),
                branch: "matos/12-parser".into(),
            },
            cli_session_id: None,
            prompt: "Implémente le parser".into(),
            instructions: None,
            limits: Limits {
                deadline_secs: 3600,
            },
            push: true,
            role: TurnRole::Author,
        }
    }

    /// The wire format is the contract: this test freezes it.
    #[test]
    fn a_turn_start_has_a_stable_wire_format() {
        let mut envelope = Envelope::new(Job::TurnStart(start()));
        envelope.message_id = Uuid::nil();
        envelope.sent_at = "2026-12-05T10:00:00Z".parse().unwrap();

        let wire: serde_json::Value = serde_json::from_slice(&envelope.encode().unwrap()).unwrap();

        assert_eq!(
            wire,
            json!({
                "version": 1,
                "message_id": "00000000-0000-0000-0000-000000000000",
                "sent_at": "2026-12-05T10:00:00Z",
                "type": "turn.start",
                "run_id": "00000000-0000-0000-0000-000000000000",
                "session_id": "ffffffff-ffff-ffff-ffff-ffffffffffff",
                "runner_id": "poste-local",
                "harness": "claude",
                "model": null,
                "workspace": {
                    "repository": "git@forge.example:jerem/matos.git",
                    "base_branch": "main",
                    "branch": "matos/12-parser",
                },
                "cli_session_id": null,
                "prompt": "Implémente le parser",
                "instructions": null,
                "limits": { "deadline_secs": 3600 },
                "push": true,
                "role": "author",
            })
        );
        assert_eq!(
            serde_json::to_value(TurnRole::Reviewer).unwrap(),
            json!("reviewer")
        );
    }

    #[test]
    fn a_turn_start_of_an_older_matos_pushes_nothing() {
        let mut wire = serde_json::to_value(Envelope::new(Job::TurnStart(start()))).unwrap();
        wire.as_object_mut().unwrap().remove("push");

        let decoded = Envelope::<Job>::decode(&serde_json::to_vec(&wire).unwrap()).unwrap();

        let Job::TurnStart(decoded) = decoded.body else {
            panic!("a turn start");
        };
        assert!(!decoded.push);
    }

    #[test]
    fn a_turn_start_of_an_older_matos_is_an_authors_turn() {
        let mut wire = serde_json::to_value(Envelope::new(Job::TurnStart(start()))).unwrap();
        wire.as_object_mut().unwrap().remove("role");

        let decoded = Envelope::<Job>::decode(&serde_json::to_vec(&wire).unwrap()).unwrap();

        let Job::TurnStart(decoded) = decoded.body else {
            panic!("a turn start");
        };
        assert_eq!(decoded.role, TurnRole::Author);
    }

    fn integrate() -> SessionIntegrate {
        SessionIntegrate {
            integration_id: Uuid::nil(),
            session_id: Uuid::max(),
            runner_id: RunnerId::try_from("poste-local".to_owned()).unwrap(),
            repository: "git@forge.example:jerem/matos.git".into(),
            branch: "matos/12-parser".into(),
            mode: IntegrationMode::PullRequest,
            target_branch: "main".into(),
            title: "Implémente le parser".into(),
            body: "Tâche matos".into(),
        }
    }

    /// The wire format is the contract: this test freezes it.
    #[test]
    fn a_session_integrate_has_a_stable_wire_format() {
        assert_eq!(
            serde_json::to_value(Job::SessionIntegrate(integrate())).unwrap(),
            json!({
                "type": "session.integrate",
                "integration_id": "00000000-0000-0000-0000-000000000000",
                "session_id": "ffffffff-ffff-ffff-ffff-ffffffffffff",
                "runner_id": "poste-local",
                "repository": "git@forge.example:jerem/matos.git",
                "branch": "matos/12-parser",
                "mode": "pull_request",
                "target_branch": "main",
                "title": "Implémente le parser",
                "body": "Tâche matos",
            })
        );
        assert_eq!(
            serde_json::to_value(IntegrationMode::Direct).unwrap(),
            json!("direct")
        );
    }

    #[test]
    fn jobs_round_trip_and_name_their_runner_and_session() {
        let cancel = Job::TurnCancel(TurnCancel {
            run_id: Uuid::now_v7(),
            session_id: Uuid::now_v7(),
            runner_id: RunnerId::try_from("vm2".to_owned()).unwrap(),
        });
        let mut review = start();
        review.role = TurnRole::Reviewer;
        review.push = false;
        for job in [
            Job::TurnStart(start()),
            Job::TurnStart(review),
            cancel,
            Job::SessionIntegrate(integrate()),
        ] {
            let envelope = Envelope::new(job.clone());
            let decoded = Envelope::<Job>::decode(&envelope.encode().unwrap()).unwrap();
            assert_eq!(decoded, envelope);
            assert_eq!(decoded.body.runner_id(), job.runner_id());
            assert_eq!(decoded.body.session_id(), job.session_id());
        }
    }
}
