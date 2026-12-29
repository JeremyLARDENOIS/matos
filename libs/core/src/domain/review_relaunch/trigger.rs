use matos_common::CoreError;
use serde::Deserialize;

use super::ReviewComment;
use crate::domain::execution::RepositoryRef;

pub const REVIEW_EVENT: &str = "pull_request_review";
pub const REVIEW_COMMENT_EVENT: &str = "pull_request_review_comment";
pub const CHECK_SUITE_EVENT: &str = "check_suite";

/// Who caused the event on GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sender {
    pub login: String,
    pub bot: bool,
}

impl Sender {
    /// Whether it is the bot of the App whose slug is `app_slug`.
    pub fn is_app(&self, app_slug: &str) -> bool {
        self.bot && self.login.eq_ignore_ascii_case(&format!("{app_slug}[bot]"))
    }
}

/// The head of a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullHead {
    pub number: i64,
    pub branch: String,
    pub sha: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cause {
    /// A review asks for changes, or comments with a body.
    Review {
        pull: PullHead,
        review_id: i64,
        body: String,
    },
    /// One inline comment; it may belong to a review handled as such.
    ReviewComment {
        pull: PullHead,
        review_id: Option<i64>,
        comment: ReviewComment,
    },
    /// The checks of `head_sha` failed; `pulls` are the pull requests whose
    /// head it is.
    FailedChecks {
        head_sha: String,
        pulls: Vec<PullHead>,
    },
}

/// A webhook delivery that may relaunch an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trigger {
    pub installation_id: i64,
    pub repository: RepositoryRef,
    pub sender: Sender,
    pub cause: Cause,
}

/// Whether a review is handled as a whole: changes requested, or a comment
/// with a body.
pub fn relaunching_review(state: &str, body: &str) -> bool {
    match state.to_ascii_lowercase().as_str() {
        "changes_requested" => true,
        "commented" => !body.trim().is_empty(),
        _ => false,
    }
}

#[derive(Deserialize)]
struct Installation {
    id: i64,
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
}

#[derive(Deserialize)]
struct Account {
    login: String,
    #[serde(rename = "type", default)]
    kind: String,
}

#[derive(Deserialize)]
struct Head {
    #[serde(rename = "ref")]
    branch: String,
    sha: String,
}

#[derive(Deserialize)]
struct PullRequest {
    number: i64,
    head: Head,
}

#[derive(Deserialize)]
struct Review {
    id: i64,
    state: String,
    #[serde(default)]
    body: Option<String>,
}

#[derive(Deserialize)]
struct Comment {
    path: String,
    #[serde(default)]
    line: Option<i64>,
    #[serde(default)]
    original_line: Option<i64>,
    #[serde(default)]
    body: String,
    #[serde(default)]
    pull_request_review_id: Option<i64>,
}

#[derive(Deserialize)]
struct CheckSuite {
    head_sha: String,
    #[serde(default)]
    conclusion: Option<String>,
    #[serde(default)]
    pull_requests: Vec<PullRequest>,
}

#[derive(Deserialize)]
struct Envelope {
    action: String,
    installation: Option<Installation>,
    repository: Repository,
    sender: Account,
}

#[derive(Deserialize)]
struct ReviewPayload {
    review: Review,
    pull_request: PullRequest,
}

#[derive(Deserialize)]
struct CommentPayload {
    comment: Comment,
    pull_request: PullRequest,
}

#[derive(Deserialize)]
struct CheckSuitePayload {
    check_suite: CheckSuite,
}

fn decode<'a, T: Deserialize<'a>>(body: &'a [u8]) -> Result<T, CoreError> {
    serde_json::from_slice(body).map_err(|error| {
        CoreError::Invalid(format!("the webhook payload does not decode: {error}"))
    })
}

fn head_of(pull: PullRequest) -> PullHead {
    PullHead {
        number: pull.number,
        branch: pull.head.branch,
        sha: pull.head.sha,
    }
}

/// The trigger a GitHub delivery carries; `None` for an event that relaunches
/// nothing.
pub fn parse_trigger(event: &str, body: &[u8]) -> Result<Option<Trigger>, CoreError> {
    if ![REVIEW_EVENT, REVIEW_COMMENT_EVENT, CHECK_SUITE_EVENT].contains(&event) {
        return Ok(None);
    }
    let envelope: Envelope = decode(body)?;
    let Some(installation) = envelope.installation else {
        return Ok(None);
    };
    let Ok(repository) = envelope.repository.full_name.parse::<RepositoryRef>() else {
        return Ok(None);
    };
    let cause = match (event, envelope.action.as_str()) {
        (REVIEW_EVENT, "submitted") => {
            let payload: ReviewPayload = decode(body)?;
            let review_body = payload.review.body.unwrap_or_default();
            if !relaunching_review(&payload.review.state, &review_body) {
                return Ok(None);
            }
            Cause::Review {
                pull: head_of(payload.pull_request),
                review_id: payload.review.id,
                body: review_body,
            }
        }
        (REVIEW_COMMENT_EVENT, "created") => {
            let payload: CommentPayload = decode(body)?;
            if payload.comment.body.trim().is_empty() {
                return Ok(None);
            }
            Cause::ReviewComment {
                pull: head_of(payload.pull_request),
                review_id: payload.comment.pull_request_review_id,
                comment: ReviewComment {
                    path: payload.comment.path,
                    line: payload.comment.line.or(payload.comment.original_line),
                    body: payload.comment.body,
                },
            }
        }
        (CHECK_SUITE_EVENT, "completed") => {
            let payload: CheckSuitePayload = decode(body)?;
            let suite = payload.check_suite;
            if !matches!(suite.conclusion.as_deref(), Some("failure" | "timed_out")) {
                return Ok(None);
            }
            let pulls: Vec<PullHead> = suite
                .pull_requests
                .into_iter()
                .filter(|pull| pull.head.sha == suite.head_sha)
                .map(head_of)
                .collect();
            if pulls.is_empty() {
                return Ok(None);
            }
            Cause::FailedChecks {
                head_sha: suite.head_sha,
                pulls,
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(Trigger {
        installation_id: installation.id,
        repository,
        sender: Sender {
            bot: envelope.sender.kind.eq_ignore_ascii_case("Bot"),
            login: envelope.sender.login,
        },
        cause,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn envelope(action: &str, extra: Value) -> Vec<u8> {
        let mut payload = json!({
            "action": action,
            "installation": {"id": 42},
            "repository": {"full_name": "acme/web"},
            "sender": {"login": "octocat", "type": "User"},
        });
        for (key, value) in extra.as_object().unwrap() {
            payload[key] = value.clone();
        }
        serde_json::to_vec(&payload).unwrap()
    }

    fn pull() -> Value {
        json!({"number": 12, "head": {"ref": "change/fix-abc", "sha": "abc123"}})
    }

    fn review(action: &str, state: &str, body: Option<&str>) -> Vec<u8> {
        envelope(
            action,
            json!({"review": {"id": 7, "state": state, "body": body}, "pull_request": pull()}),
        )
    }

    fn suite(conclusion: Option<&str>, head_sha: &str) -> Vec<u8> {
        envelope(
            "completed",
            json!({"check_suite": {
                "head_sha": head_sha,
                "conclusion": conclusion,
                "pull_requests": [pull()],
            }}),
        )
    }

    #[test]
    fn a_review_asking_for_changes_triggers_even_without_a_body() {
        let trigger = parse_trigger(
            REVIEW_EVENT,
            &review("submitted", "changes_requested", None),
        )
        .unwrap()
        .unwrap();
        assert_eq!(trigger.installation_id, 42);
        assert_eq!(trigger.repository.to_string(), "acme/web");
        assert_eq!(
            trigger.sender,
            Sender {
                login: "octocat".into(),
                bot: false
            }
        );
        assert_eq!(
            trigger.cause,
            Cause::Review {
                pull: PullHead {
                    number: 12,
                    branch: "change/fix-abc".into(),
                    sha: "abc123".into(),
                },
                review_id: 7,
                body: String::new(),
            }
        );
    }

    #[test]
    fn a_commented_review_triggers_only_with_a_body() {
        assert!(
            parse_trigger(
                REVIEW_EVENT,
                &review("submitted", "commented", Some("Renomme ça"))
            )
            .unwrap()
            .is_some()
        );
        for body in [None, Some(""), Some("  \n")] {
            assert!(
                parse_trigger(REVIEW_EVENT, &review("submitted", "commented", body))
                    .unwrap()
                    .is_none()
            );
        }
    }

    #[test]
    fn an_approval_an_edit_or_a_dismissal_triggers_nothing() {
        for (action, state) in [
            ("submitted", "approved"),
            ("edited", "changes_requested"),
            ("dismissed", "dismissed"),
        ] {
            assert!(
                parse_trigger(REVIEW_EVENT, &review(action, state, Some("x")))
                    .unwrap()
                    .is_none(),
                "{action} {state}"
            );
        }
    }

    #[test]
    fn a_created_inline_comment_triggers_with_its_anchor() {
        let body = envelope(
            "created",
            json!({
                "comment": {
                    "path": "src/main.rs",
                    "line": null,
                    "original_line": 18,
                    "body": "Pas de unwrap ici",
                    "pull_request_review_id": 99,
                },
                "pull_request": pull(),
            }),
        );
        let trigger = parse_trigger(REVIEW_COMMENT_EVENT, &body).unwrap().unwrap();
        let Cause::ReviewComment {
            review_id, comment, ..
        } = trigger.cause
        else {
            panic!("not a review comment");
        };
        assert_eq!(review_id, Some(99));
        assert_eq!(
            comment,
            ReviewComment {
                path: "src/main.rs".into(),
                line: Some(18),
                body: "Pas de unwrap ici".into(),
            }
        );
        let edited = envelope(
            "edited",
            json!({"comment": {"path": "a", "body": "b"}, "pull_request": pull()}),
        );
        assert!(
            parse_trigger(REVIEW_COMMENT_EVENT, &edited)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_failed_or_timed_out_suite_on_the_head_of_a_pull_request_triggers() {
        for conclusion in ["failure", "timed_out"] {
            let trigger = parse_trigger(CHECK_SUITE_EVENT, &suite(Some(conclusion), "abc123"))
                .unwrap()
                .unwrap();
            assert_eq!(
                trigger.cause,
                Cause::FailedChecks {
                    head_sha: "abc123".into(),
                    pulls: vec![PullHead {
                        number: 12,
                        branch: "change/fix-abc".into(),
                        sha: "abc123".into(),
                    }],
                }
            );
        }
    }

    #[test]
    fn a_passing_suite_or_one_on_an_older_commit_triggers_nothing() {
        for (conclusion, sha) in [
            (Some("success"), "abc123"),
            (Some("cancelled"), "abc123"),
            (None, "abc123"),
            (Some("failure"), "old456"),
        ] {
            assert!(
                parse_trigger(CHECK_SUITE_EVENT, &suite(conclusion, sha))
                    .unwrap()
                    .is_none()
            );
        }
    }

    #[test]
    fn other_events_are_ignored_without_reading_them() {
        assert!(parse_trigger("push", b"not json").unwrap().is_none());
        assert!(parse_trigger("workflow_run", b"{}").unwrap().is_none());
        assert!(parse_trigger(REVIEW_EVENT, b"not json").is_err());
    }

    #[test]
    fn the_app_bot_is_recognised_by_its_slug() {
        let bot = Sender {
            login: "matos-acme[bot]".into(),
            bot: true,
        };
        assert!(bot.is_app("matos-acme"));
        assert!(!bot.is_app("other"));
        let user = Sender {
            login: "matos-acme[bot]".into(),
            bot: false,
        };
        assert!(!user.is_app("matos-acme"));
    }
}
