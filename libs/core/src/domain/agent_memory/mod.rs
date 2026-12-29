pub mod ports;
pub mod service;

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use matos_common::{AgentId, CoreError, OrganizationId, RunId};

pub const MEMORY_MAX_CHARS: usize = 8000;
pub const FACT_MAX_CHARS: usize = 200;
pub const FACTS_PER_RUN_MAX: usize = 10;
pub const LEARNED_HEADING: &str = "## Appris automatiquement";

/// An agent's notes on the repositories it works on, in Markdown: data its
/// runs consult, never instructions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentMemory(String);

impl AgentMemory {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }

    /// The first line that looks like a secret.
    pub fn secret_line(&self) -> Option<&str> {
        self.0.lines().find(|line| looks_secret(line))
    }

    /// The memory with the facts a run proposed, under the learned heading:
    /// at most ten per run, each new, short, on one line and free of secrets,
    /// in order until the size limit; the rest is dropped.
    pub fn learn(&self, proposals: &[&str]) -> Learned {
        let mut known: HashSet<String> = self.0.lines().map(fact_key).collect();
        let candidates: Vec<&str> = proposals
            .iter()
            .take(FACTS_PER_RUN_MAX)
            .filter_map(|proposal| fact_of(proposal))
            .filter(|fact| known.insert(fact_key(fact)))
            .collect();
        let mut accepted: Vec<&str> = Vec::with_capacity(candidates.len());
        let mut text = None;
        for fact in candidates {
            accepted.push(fact);
            let next = self.with_facts(&accepted);
            if next.chars().count() > MEMORY_MAX_CHARS {
                accepted.pop();
                break;
            }
            text = Some(next);
        }
        let added = accepted.len();
        Learned {
            memory: text.map_or_else(|| self.clone(), AgentMemory),
            added,
            dropped: proposals.len() - added,
        }
    }

    fn with_facts(&self, facts: &[&str]) -> String {
        let items = facts
            .iter()
            .map(|fact| format!("- {fact}"))
            .collect::<Vec<_>>()
            .join("\n");
        let lines: Vec<&str> = self.0.lines().collect();
        let Some(heading) = lines
            .iter()
            .position(|line| line.trim_end() == LEARNED_HEADING)
        else {
            let base = self.0.trim_end();
            return if base.is_empty() {
                format!("{LEARNED_HEADING}\n{items}")
            } else {
                format!("{base}\n\n{LEARNED_HEADING}\n{items}")
            };
        };
        let mut at = lines[heading + 1..]
            .iter()
            .position(|line| line.starts_with('#'))
            .map_or(lines.len(), |offset| heading + 1 + offset);
        while at > heading + 1 && lines[at - 1].trim().is_empty() {
            at -= 1;
        }
        let mut joined = lines[..at]
            .iter()
            .copied()
            .chain(std::iter::once(items.as_str()))
            .chain(lines[at..].iter().copied())
            .collect::<Vec<_>>()
            .join("\n");
        if self.0.ends_with('\n') {
            joined.push('\n');
        }
        joined
    }
}

impl TryFrom<String> for AgentMemory {
    type Error = CoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let value = if value.contains('\r') {
            value.replace("\r\n", "\n")
        } else {
            value
        };
        if value.chars().count() > MEMORY_MAX_CHARS {
            return Err(CoreError::Invalid(format!(
                "the memory exceeds {MEMORY_MAX_CHARS} characters"
            )));
        }
        if value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
        {
            return Err(CoreError::Invalid(
                "the memory holds a control character".into(),
            ));
        }
        Ok(Self(value))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Learned {
    pub memory: AgentMemory,
    pub added: usize,
    pub dropped: usize,
}

/// How many of a run's proposals joined the memory, and how many did not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Remembered {
    pub added: usize,
    pub dropped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentMemoryRecord {
    pub agent_id: AgentId,
    pub organization_id: OrganizationId,
    pub content: AgentMemory,
    /// The member's subject, or `agent:<run id>` for the facts of a run.
    pub updated_by: String,
    pub updated_at: DateTime<Utc>,
}

pub fn run_author(run_id: RunId) -> String {
    format!("agent:{run_id}")
}

/// Whether the line holds what may be a credential: a key, a token, a
/// password or a long encoded string.
pub fn looks_secret(line: &str) -> bool {
    line.contains("-----BEGIN")
        || has_aws_key(line)
        || TOKEN_PREFIXES
            .iter()
            .any(|prefix| has_token_prefix(line, prefix))
        || has_jwt(line)
        || has_password(&line.to_lowercase())
        || has_encoded_run(line)
}

const TOKEN_PREFIXES: [&str; 9] = [
    "ghp_",
    "gho_",
    "github_pat_",
    "sk-",
    "sk_live_",
    "xoxa-",
    "xoxb-",
    "xoxp-",
    "mat_",
];
const ENCODED_RUN_MIN: usize = 32;
const AWS_KEY_TAIL: usize = 16;

fn has_token_prefix(line: &str, prefix: &str) -> bool {
    line.match_indices(prefix).any(|(at, _)| {
        let starts_a_word = line[..at]
            .chars()
            .next_back()
            .is_none_or(|before| !before.is_ascii_alphanumeric());
        let continues = line[at + prefix.len()..]
            .chars()
            .next()
            .is_some_and(|after| after.is_ascii_alphanumeric());
        starts_a_word && continues
    })
}

fn has_aws_key(line: &str) -> bool {
    line.match_indices("AKIA").any(|(at, _)| {
        let tail = &line.as_bytes()[at + 4..];
        tail.len() >= AWS_KEY_TAIL
            && tail[..AWS_KEY_TAIL]
                .iter()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
    })
}

fn has_jwt(line: &str) -> bool {
    let url_safe = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-';
    line.match_indices("eyJ").any(|(at, _)| {
        let rest = &line.as_bytes()[at + 3..];
        let header = rest.iter().take_while(|byte| url_safe(byte)).count();
        rest.get(header) == Some(&b'.') && rest.get(header + 1).is_some_and(url_safe)
    })
}

fn has_password(lower: &str) -> bool {
    lower.match_indices("password").any(|(at, word)| {
        lower[at + word.len()..]
            .chars()
            .find(|c| !c.is_whitespace())
            .is_some_and(|c| c == ':' || c == '=')
    })
}

fn has_encoded_run(line: &str) -> bool {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '='))
        .filter(|run| run.len() >= ENCODED_RUN_MIN)
        .any(|run| {
            let hex = run.chars().all(|c| c.is_ascii_hexdigit());
            let mixed = run.chars().any(|c| c.is_ascii_digit())
                && run.chars().any(|c| c.is_ascii_uppercase())
                && run.chars().any(|c| c.is_ascii_lowercase());
            hex || mixed
        })
}

fn without_bullet(line: &str) -> &str {
    let line = line.trim();
    line.strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .unwrap_or(line)
        .trim()
}

fn fact_key(line: &str) -> String {
    without_bullet(line).to_lowercase()
}

fn fact_of(proposal: &str) -> Option<&str> {
    let fact = without_bullet(proposal);
    let usable = !fact.is_empty()
        && fact.chars().count() <= FACT_MAX_CHARS
        && !fact.chars().any(char::is_control)
        && !looks_secret(fact);
    usable.then_some(fact)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory(text: &str) -> AgentMemory {
        AgentMemory::try_from(text.to_owned()).unwrap()
    }

    fn facts<'a>(lines: &[&'a str]) -> Vec<&'a str> {
        lines.to_vec()
    }

    #[test]
    fn a_memory_is_bounded_and_free_of_control_characters() {
        assert!(AgentMemory::try_from("a".repeat(MEMORY_MAX_CHARS)).is_ok());
        assert!(AgentMemory::try_from("é".repeat(MEMORY_MAX_CHARS)).is_ok());
        assert!(AgentMemory::try_from("a".repeat(MEMORY_MAX_CHARS + 1)).is_err());
        assert!(AgentMemory::try_from("a\n\tb".to_owned()).is_ok());
        assert!(AgentMemory::try_from("a\u{0}b".to_owned()).is_err());
        assert!(AgentMemory::try_from("a\u{1b}[31mb".to_owned()).is_err());
        assert_eq!(memory("a\r\nb").as_str(), "a\nb");
        assert!(memory("  \n").is_empty());
    }

    #[test]
    fn likely_secrets_are_detected() {
        for secret in [
            "-----BEGIN OPENSSH PRIVATE KEY-----",
            "la clé AKIAIOSFODNN7EXAMPLE sert au bucket",
            "token ghp_abcdef123456",
            "gho_abc",
            "github_pat_11ABC",
            "OPENAI=sk-proj-abc",
            "stripe sk_live_abc",
            "slack xoxb-123-456",
            "xoxp-1",
            "jeton mat_abc123",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.sig",
            "password: hunter2",
            "DB_PASSWORD = x",
            "Password=x",
            "deadbeefdeadbeefdeadbeefdeadbeef",
            "secret dGhpcyBpcyBhIHZlcnkgbG9uZyBzZWNyZXQ=",
        ] {
            assert!(looks_secret(secret), "{secret}");
        }
        for fact in [
            "Les tests se lancent avec `cargo test -p matos-core`.",
            "Les messages de commit suivent Conventional Commits.",
            "Ne pas oublier `task-runner` avant un risk-free deploy.",
            "Le format_date de utils.ts gère les fuseaux.",
            "AKIA seul n'est pas une clé",
            "Le mot de passe est lu depuis la variable PGPASSWORD",
            "deadbeefdeadbeefdeadbeefdeadbee",
            "Les routes sont dans apps/console/src/routes/team/agents/detail",
            "",
        ] {
            assert!(!looks_secret(fact), "{fact}");
        }
    }

    #[test]
    fn a_secret_line_of_a_memory_is_found() {
        assert_eq!(
            memory("- a\n- token ghp_x1\n").secret_line(),
            Some("- token ghp_x1")
        );
        assert_eq!(memory("- a\n- b").secret_line(), None);
    }

    #[test]
    fn facts_go_under_a_new_heading_at_the_end() {
        let learned = memory("").learn(&facts(&["Tests : `make test`."]));
        assert_eq!(
            learned.memory.as_str(),
            "## Appris automatiquement\n- Tests : `make test`."
        );
        assert_eq!((learned.added, learned.dropped), (1, 0));

        let learned = memory("# Notes\nÉcrire en français.\n\n").learn(&facts(&["a", "b"]));
        assert_eq!(
            learned.memory.as_str(),
            "# Notes\nÉcrire en français.\n\n## Appris automatiquement\n- a\n- b"
        );
    }

    #[test]
    fn facts_join_the_existing_heading_before_the_next_section() {
        let current =
            memory("## Appris automatiquement\n- a\n\n## Pièges\n- ne pas pousser sur main\n");
        let learned = current.learn(&facts(&["b"]));
        assert_eq!(
            learned.memory.as_str(),
            "## Appris automatiquement\n- a\n- b\n\n## Pièges\n- ne pas pousser sur main\n"
        );
        let learned = memory("intro\n## Appris automatiquement\n- a").learn(&facts(&["b"]));
        assert_eq!(
            learned.memory.as_str(),
            "intro\n## Appris automatiquement\n- a\n- b"
        );
    }

    #[test]
    fn proposals_are_trimmed_and_their_bullet_dropped() {
        let learned = memory("").learn(&facts(&["  - a  ", "* b", "   ", ""]));
        assert_eq!(
            learned.memory.as_str(),
            "## Appris automatiquement\n- a\n- b"
        );
        assert_eq!((learned.added, learned.dropped), (2, 2));
    }

    #[test]
    fn duplicates_are_dropped_whatever_their_case() {
        let current = memory("Utiliser PNPM 9.\n## Appris automatiquement\n- Lancer `make test`.");
        let learned = current.learn(&facts(&[
            "lancer `MAKE test`.",
            "utiliser pnpm 9.",
            "Nouveau",
            " nouveau ",
        ]));
        assert_eq!(
            learned.memory.as_str(),
            "Utiliser PNPM 9.\n## Appris automatiquement\n- Lancer `make test`.\n- Nouveau"
        );
        assert_eq!((learned.added, learned.dropped), (1, 3));
    }

    #[test]
    fn long_secret_or_multiline_facts_are_dropped() {
        let long = "x ".repeat(FACT_MAX_CHARS);
        let exact = "ab ".repeat(FACT_MAX_CHARS / 3 + 1);
        let learned = memory("").learn(&facts(&[&long, "token ghp_abc", "a\nb", "c\u{7}", &exact]));
        assert_eq!(
            learned.memory.as_str(),
            format!("## Appris automatiquement\n- {}", exact.trim())
        );
        assert_eq!((learned.added, learned.dropped), (1, 4));
    }

    #[test]
    fn at_most_ten_facts_are_taken_from_a_run() {
        let proposals: Vec<String> = (0..12).map(|index| format!("fait {index}")).collect();
        let proposals: Vec<&str> = proposals.iter().map(String::as_str).collect();
        let learned = memory("").learn(&proposals);
        assert_eq!((learned.added, learned.dropped), (10, 2));
        assert!(learned.memory.as_str().ends_with("- fait 9"));
        assert!(!learned.memory.as_str().contains("fait 10"));
    }

    #[test]
    fn facts_stop_at_the_size_limit_and_the_rest_is_dropped() {
        let filler = "z".repeat(MEMORY_MAX_CHARS - "\n\n## Appris automatiquement\n- a".len() - 6);
        let current = memory(&filler);
        let learned = current.learn(&facts(&["a", "bbbbbb", "c"]));
        assert_eq!(
            learned.memory.as_str(),
            format!("{filler}\n\n## Appris automatiquement\n- a")
        );
        assert_eq!((learned.added, learned.dropped), (1, 2));
        assert!(learned.memory.as_str().chars().count() <= MEMORY_MAX_CHARS);

        let full = memory(&"z".repeat(MEMORY_MAX_CHARS));
        let learned = full.learn(&facts(&["a"]));
        assert_eq!(learned.memory, full);
        assert_eq!((learned.added, learned.dropped), (0, 1));
    }

    #[test]
    fn a_run_is_the_author_of_its_facts() {
        let run_id = RunId::new();
        assert_eq!(run_author(run_id), format!("agent:{}", run_id.0));
    }
}
