//! What a runner's report of a turn becomes in matos: the run's thread
//! (`run_events`), its live text, and the comment on the card.

use matos_runner_protocol::{CommitRef, LimitKind, PushReport, TurnEventKind};

use crate::domain::run::event::{RunEventDraft, TEXT_MAX_CHARS, TOOL_FIELD_MAX_CHARS};

/// Commits listed in the card comment; the rest are counted.
const COMMITS_LISTED_MAX: usize = 20;

/// What to do with one `turn.event`.
#[derive(Debug, Clone, PartialEq)]
pub enum TurnEventEffect {
    /// Kept in the run's thread.
    Store(RunEventDraft),
    /// Shown live, never stored: the complete text follows.
    Live(String),
    Skip,
}

pub fn effect_of(event: &TurnEventKind) -> TurnEventEffect {
    match event {
        TurnEventKind::Text { text } => TurnEventEffect::Store(RunEventDraft::AssistantText {
            text: truncate_chars(text, TEXT_MAX_CHARS),
            truncated: text.chars().count() > TEXT_MAX_CHARS,
            parent: None,
        }),
        TurnEventKind::Delta { text } if text.is_empty() => TurnEventEffect::Skip,
        TurnEventKind::Delta { text } => TurnEventEffect::Live(text.clone()),
        // The thread has no place for the agent's reasoning, as on the
        // executor's path.
        TurnEventKind::Thinking { .. } => TurnEventEffect::Skip,
        TurnEventKind::ToolUse { id, name, input } => {
            let input = match input {
                serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            TurnEventEffect::Store(RunEventDraft::ToolUse {
                id: id.clone(),
                tool: name.clone(),
                input: truncate_chars(&input, TOOL_FIELD_MAX_CHARS),
                parent: None,
            })
        }
        TurnEventKind::ToolResult { id, ok, output } => {
            TurnEventEffect::Store(RunEventDraft::ToolResult {
                id: id.clone(),
                succeeded: *ok,
                output: truncate_chars(output, TOOL_FIELD_MAX_CHARS),
                parent: None,
            })
        }
        TurnEventKind::Usage {
            input_tokens,
            output_tokens,
            cost_usd,
        } => TurnEventEffect::Store(RunEventDraft::System {
            text: usage_text(*input_tokens, *output_tokens, *cost_usd),
        }),
    }
}

fn usage_text(input_tokens: u64, output_tokens: u64, cost_usd: Option<f64>) -> String {
    let mut text = format!(
        "Consommation rapportée par le CLI : {input_tokens} tokens en entrée, {output_tokens} en sortie"
    );
    if let Some(cost) = cost_usd {
        text.push_str(&format!(
            ", {cost:.4} $ (estimation du CLI, pas une facture)"
        ));
    }
    text
}

/// The system event a provider's refusal leaves in the thread.
pub fn limited_text(kind: LimitKind, resets_at: Option<chrono::DateTime<chrono::Utc>>) -> String {
    let what = match kind {
        LimitKind::Rate => "trop de requêtes pour le moment",
        LimitKind::Quota => "le quota de l'abonnement est épuisé",
        LimitKind::Credits => "il n'y a plus de crédits sur le compte",
        LimitKind::Auth => "le CLI n'est pas connecté sur le runner, ou sa connexion est refusée",
    };
    match resets_at {
        Some(at) => format!(
            "Le fournisseur a refusé le tour : {what} (levée prévue le {}).",
            at.format("%Y-%m-%d à %H:%M UTC")
        ),
        None => format!("Le fournisseur a refusé le tour : {what}."),
    }
}

/// Whether the session branch reached the forge after the turn.
pub fn push_text(push: &PushReport) -> String {
    if push.pushed {
        format!("Branche `{}` poussée sur la forge.", push.branch)
    } else {
        let reason = push
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|reason| !reason.is_empty())
            .unwrap_or("raison inconnue");
        format!(
            "Branche `{}` non poussée : {}",
            push.branch,
            truncate_chars(reason, TOOL_FIELD_MAX_CHARS)
        )
    }
}

/// The comment the agent leaves on the card when its turn ends: its last
/// words, what it committed on the session's branch, and whether the branch
/// was pushed.
pub fn finished_comment(
    summary: Option<&str>,
    branch: &str,
    commits: &[CommitRef],
    push: Option<&PushReport>,
) -> Option<String> {
    let mut body = summary
        .map(str::trim)
        .filter(|summary| !summary.is_empty())
        .map(|summary| truncate_chars(summary, TEXT_MAX_CHARS))
        .unwrap_or_default();
    if !commits.is_empty() {
        if !body.is_empty() {
            body.push_str("\n\n");
        }
        body.push_str(&format!("Commits sur `{branch}` :"));
        for commit in commits.iter().take(COMMITS_LISTED_MAX) {
            let short = commit.sha.get(..7).unwrap_or(&commit.sha);
            body.push_str(&format!(
                "\n- `{short}` {}",
                commit.subject.replace(['\n', '\r'], " ")
            ));
        }
        if commits.len() > COMMITS_LISTED_MAX {
            body.push_str(&format!(
                "\n- … et {} autres",
                commits.len() - COMMITS_LISTED_MAX
            ));
        }
    }
    if let Some(push) = push {
        if !body.is_empty() {
            body.push_str("\n\n");
        }
        body.push_str(&push_text(push));
    }
    (!body.is_empty()).then_some(body)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    match text.char_indices().nth(max_chars) {
        Some((index, _)) => text[..index].to_owned(),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn text_tools_and_usage_are_stored_deltas_shown_and_thinking_skipped() {
        assert_eq!(
            effect_of(&TurnEventKind::Text {
                text: "Fait.".into()
            }),
            TurnEventEffect::Store(RunEventDraft::AssistantText {
                text: "Fait.".into(),
                truncated: false,
                parent: None
            })
        );
        assert_eq!(
            effect_of(&TurnEventKind::Delta { text: "Fa".into() }),
            TurnEventEffect::Live("Fa".into())
        );
        assert_eq!(
            effect_of(&TurnEventKind::Delta {
                text: String::new()
            }),
            TurnEventEffect::Skip
        );
        assert_eq!(
            effect_of(&TurnEventKind::Thinking { text: "hmm".into() }),
            TurnEventEffect::Skip
        );
        assert_eq!(
            effect_of(&TurnEventKind::ToolUse {
                id: "t1".into(),
                name: "Bash".into(),
                input: json!({"command": "ls"}),
            }),
            TurnEventEffect::Store(RunEventDraft::ToolUse {
                id: "t1".into(),
                tool: "Bash".into(),
                input: r#"{"command":"ls"}"#.into(),
                parent: None
            })
        );
        assert_eq!(
            effect_of(&TurnEventKind::ToolResult {
                id: "t1".into(),
                ok: false,
                output: "boom".into(),
            }),
            TurnEventEffect::Store(RunEventDraft::ToolResult {
                id: "t1".into(),
                succeeded: false,
                output: "boom".into(),
                parent: None
            })
        );
        let TurnEventEffect::Store(RunEventDraft::System { text }) =
            effect_of(&TurnEventKind::Usage {
                input_tokens: 10,
                output_tokens: 3,
                cost_usd: Some(0.5),
            })
        else {
            panic!("usage is a system event");
        };
        assert!(text.contains("10 tokens en entrée") && text.contains("0.5000 $"));
    }

    #[test]
    fn long_fields_are_cut_like_the_executors() {
        let TurnEventEffect::Store(RunEventDraft::AssistantText {
            text, truncated, ..
        }) = effect_of(&TurnEventKind::Text {
            text: "é".repeat(TEXT_MAX_CHARS + 5),
        })
        else {
            panic!("text is stored");
        };
        assert!(truncated);
        assert_eq!(text.chars().count(), TEXT_MAX_CHARS);
        let TurnEventEffect::Store(RunEventDraft::ToolResult { output, .. }) =
            effect_of(&TurnEventKind::ToolResult {
                id: "t".into(),
                ok: true,
                output: "x".repeat(TOOL_FIELD_MAX_CHARS * 2),
            })
        else {
            panic!("a tool result is stored");
        };
        assert_eq!(output.chars().count(), TOOL_FIELD_MAX_CHARS);
    }

    #[test]
    fn the_comment_lists_the_commits_after_the_summary() {
        let commits = vec![CommitRef {
            sha: "abcdef0123".into(),
            subject: "feat: hello".into(),
        }];
        assert_eq!(
            finished_comment(Some(" Fait. "), "matos/x", &commits, None).as_deref(),
            Some("Fait.\n\nCommits sur `matos/x` :\n- `abcdef0` feat: hello")
        );
        assert_eq!(
            finished_comment(None, "matos/x", &commits, None).as_deref(),
            Some("Commits sur `matos/x` :\n- `abcdef0` feat: hello")
        );
        assert_eq!(finished_comment(Some("  "), "matos/x", &[], None), None);
    }

    #[test]
    fn the_comment_ends_with_the_push() {
        let commits = vec![CommitRef {
            sha: "abcdef0123".into(),
            subject: "feat: hello".into(),
        }];
        let pushed = PushReport {
            branch: "matos/x".into(),
            pushed: true,
            reason: None,
        };
        assert_eq!(
            finished_comment(Some("Fait."), "matos/x", &commits, Some(&pushed)).as_deref(),
            Some(
                "Fait.\n\nCommits sur `matos/x` :\n- `abcdef0` feat: hello\n\nBranche `matos/x` poussée sur la forge."
            )
        );
        let blocked = PushReport {
            branch: "matos/x".into(),
            pushed: false,
            reason: Some("bloqué par le garde-fou : chemin sensible : deploy/x".into()),
        };
        assert_eq!(
            push_text(&blocked),
            "Branche `matos/x` non poussée : bloqué par le garde-fou : chemin sensible : deploy/x"
        );
    }

    #[test]
    fn a_limit_says_what_and_when() {
        let at = "2026-12-05T15:00:00Z".parse().unwrap();
        assert!(limited_text(LimitKind::Quota, Some(at)).contains("quota"));
        assert!(limited_text(LimitKind::Quota, Some(at)).contains("2026-12-05 à 15:00 UTC"));
    }
}
