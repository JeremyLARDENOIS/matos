use matos_common::CoreError;
use serde::Deserialize;

use super::RepositoryRef;

/// Where an audit writes the issues it proposes, when the card asks for them:
/// outside the checkout, a JSON array of `{repository, title, body}`.
pub const ISSUES_PATH: &str = "/workspace/.matos/issues.json";

pub const ISSUES_MAX: usize = 20;
pub const ISSUE_TITLE_MAX_CHARS: usize = 256;
pub const ISSUE_BODY_MAX_CHARS: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueDraft {
    pub repository: RepositoryRef,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Deserialize)]
struct RawIssue {
    repository: String,
    title: String,
    #[serde(default)]
    body: String,
}

/// The issues a run proposed, and why each refused one was. An issue is
/// opened only on a repository the run worked on, so a text from a
/// repository cannot send one elsewhere.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ProposedIssues {
    pub drafts: Vec<IssueDraft>,
    pub refused: Vec<String>,
}

pub fn parse_issues(text: &str, allowed: &[RepositoryRef]) -> ProposedIssues {
    let mut proposed = ProposedIssues::default();
    let Ok(raw) = serde_json::from_str::<Vec<RawIssue>>(text) else {
        proposed
            .refused
            .push("issues.json n'est pas un tableau d'issues valide".to_owned());
        return proposed;
    };
    if raw.len() > ISSUES_MAX {
        proposed.refused.push(format!(
            "au plus {ISSUES_MAX} issues, les suivantes sont ignorées"
        ));
    }
    for issue in raw.into_iter().take(ISSUES_MAX) {
        let title = issue.title.trim();
        let Ok(repository) = issue.repository.trim().parse::<RepositoryRef>() else {
            proposed
                .refused
                .push(format!("dépôt invalide : {}", cut(&issue.repository, 80)));
            continue;
        };
        let granted = allowed.iter().any(|candidate| {
            candidate.owner().eq_ignore_ascii_case(repository.owner())
                && candidate.name().eq_ignore_ascii_case(repository.name())
        });
        if !granted {
            proposed
                .refused
                .push(format!("{repository} : dépôt hors du périmètre du run"));
        } else if title.is_empty() {
            proposed.refused.push(format!("{repository} : titre vide"));
        } else {
            proposed.drafts.push(IssueDraft {
                repository,
                title: cut(title, ISSUE_TITLE_MAX_CHARS),
                body: cut(issue.body.trim(), ISSUE_BODY_MAX_CHARS),
            });
        }
    }
    proposed
}

const ISSUES_PERMISSION_MISSING: &str = "github_app_issues_permission_missing";

pub fn escape_markdown(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('_', "\\_")
        .replace('*', "\\*")
        .replace('`', "\\`")
}

pub fn issue_reason(error: &CoreError) -> String {
    let reason = match error {
        CoreError::Internal(message) | CoreError::Invalid(message) => message.clone(),
        other => other.to_string(),
    };
    if reason.contains(ISSUES_PERMISSION_MISSING) {
        "l'installation GitHub n'a pas la permission Issues en écriture : un propriétaire de l'organisation doit accepter la mise à jour de l'application".to_owned()
    } else {
        reason
    }
}

#[derive(Debug, Default)]
pub struct IssueReport {
    opened: Vec<String>,
    failed: Vec<(String, String, usize)>,
}

impl IssueReport {
    pub fn opened(&mut self, repository: &RepositoryRef, url: &str) {
        self.opened.push(format!("{repository} : {url}"));
    }

    pub fn failed(&mut self, repository: &RepositoryRef, reason: String) {
        let repository = repository.to_string();
        match self
            .failed
            .iter_mut()
            .find(|(seen, why, _)| *seen == repository && *why == reason)
        {
            Some((_, _, count)) => *count += 1,
            None => self.failed.push((repository, reason, 1)),
        }
    }

    pub fn lines(self) -> Vec<String> {
        let failed = self.failed.into_iter().map(|(repository, reason, count)| {
            let reason = escape_markdown(&reason);
            if count == 1 {
                format!("{repository} : non créée ({reason})")
            } else {
                format!("{repository} : {count} issues non créées ({reason})")
            }
        });
        self.opened.into_iter().chain(failed).collect()
    }
}

fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repository(name: &str) -> RepositoryRef {
        name.parse().unwrap()
    }

    #[test]
    fn issues_on_the_runs_repositories_are_kept() {
        let text = r#"[{"repository":"Acme/Web","title":" Fix it ","body":"details"}]"#;
        let proposed = parse_issues(text, &[repository("acme/web")]);
        assert_eq!(proposed.refused, Vec::<String>::new());
        assert_eq!(proposed.drafts.len(), 1);
        assert_eq!(proposed.drafts[0].title, "Fix it");
        assert_eq!(proposed.drafts[0].body, "details");
    }

    #[test]
    fn an_issue_elsewhere_or_without_a_title_is_refused() {
        let text = r#"[
            {"repository":"acme/other","title":"x"},
            {"repository":"acme/web","title":"  "},
            {"repository":"nope","title":"x"}
        ]"#;
        let proposed = parse_issues(text, &[repository("acme/web")]);
        assert!(proposed.drafts.is_empty());
        assert_eq!(proposed.refused.len(), 3);
    }

    #[test]
    fn a_text_that_is_not_an_array_proposes_nothing() {
        let proposed = parse_issues("not json", &[repository("acme/web")]);
        assert!(proposed.drafts.is_empty());
        assert_eq!(proposed.refused.len(), 1);
    }

    #[test]
    fn at_most_twenty_issues_are_kept() {
        let one = r#"{"repository":"acme/web","title":"t"}"#;
        let text = format!("[{}]", vec![one; 25].join(","));
        let proposed = parse_issues(&text, &[repository("acme/web")]);
        assert_eq!(proposed.drafts.len(), ISSUES_MAX);
        assert_eq!(proposed.refused.len(), 1);
    }

    #[test]
    fn an_error_code_in_a_card_is_not_read_as_markdown() {
        assert_eq!(
            escape_markdown("github_app_issues_permission_missing"),
            "github\\_app\\_issues\\_permission\\_missing"
        );
    }

    #[test]
    fn the_report_lists_opened_urls_then_failures_grouped() {
        let web = repository("acme/web");
        let mut report = IssueReport::default();
        report.failed(&web, "down".into());
        report.opened(&web, "https://github.com/acme/web/issues/1");
        report.failed(&web, "down".into());
        report.failed(&web, "autre".into());
        assert_eq!(
            report.lines(),
            vec![
                "acme/web : https://github.com/acme/web/issues/1".to_owned(),
                "acme/web : 2 issues non créées (down)".to_owned(),
                "acme/web : non créée (autre)".to_owned(),
            ]
        );
    }
}
