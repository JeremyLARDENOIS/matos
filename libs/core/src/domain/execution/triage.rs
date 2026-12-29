use serde::{Deserialize, Serialize};

use super::issue_context::IssueSummary;

pub const TRIAGE_PATH: &str = "/workspace/.matos/triage.json";
pub const TRIAGE_MAX: usize = 50;
pub const TRIAGE_REASON_MAX_CHARS: usize = 500;
pub const TRIAGE_QUESTIONS_MAX: usize = 5;
pub const TRIAGE_QUESTION_MAX_CHARS: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriageSize {
    S,
    M,
    L,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriageEntry {
    pub issue: u64,
    pub title: String,
    pub html_url: String,
    pub rank: u32,
    pub reason: String,
    pub size: TriageSize,
    pub depends_on: Vec<u64>,
    pub questions: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Triage {
    pub entries: Vec<TriageEntry>,
    pub refused: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawEntry {
    issue: u64,
    rank: i64,
    size: TriageSize,
    #[serde(default)]
    reason: serde_json::Value,
    #[serde(default)]
    depends_on: serde_json::Value,
    #[serde(default)]
    questions: serde_json::Value,
}

pub fn parse_triage(text: &str, known: &[IssueSummary]) -> Triage {
    let mut triage = Triage::default();
    let Ok(elements) = serde_json::from_str::<Vec<serde_json::Value>>(text) else {
        triage
            .refused
            .push("triage.json n'est pas un tableau valide".to_owned());
        return triage;
    };
    if elements.len() > TRIAGE_MAX {
        triage.refused.push(format!(
            "au plus {TRIAGE_MAX} lignes, les suivantes sont ignorées"
        ));
    }
    let mut dependencies: Vec<Vec<u64>> = Vec::new();
    for (index, element) in elements.into_iter().take(TRIAGE_MAX).enumerate() {
        let Ok(raw) = serde_json::from_value::<RawEntry>(element) else {
            triage
                .refused
                .push(format!("ligne {} : format invalide", index + 1));
            continue;
        };
        let issue = raw.issue;
        let Some(summary) = known.iter().find(|summary| summary.number == issue) else {
            triage
                .refused
                .push(format!("#{issue} : issue absente du contexte du run"));
            continue;
        };
        if triage.entries.iter().any(|entry| entry.issue == issue) {
            triage
                .refused
                .push(format!("#{issue} : issue déjà classée"));
            continue;
        }
        let Some(rank) = u32::try_from(raw.rank).ok().filter(|rank| *rank >= 1) else {
            triage.refused.push(format!("#{issue} : rang invalide"));
            continue;
        };
        if triage.entries.iter().any(|entry| entry.rank == rank) {
            triage
                .refused
                .push(format!("#{issue} : rang {rank} déjà utilisé"));
            continue;
        }
        let reason = raw.reason.as_str().unwrap_or_default();
        let questions = raw
            .questions
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|question| !question.is_empty())
            .take(TRIAGE_QUESTIONS_MAX)
            .map(|question| cut(question, TRIAGE_QUESTION_MAX_CHARS))
            .collect();
        dependencies.push(
            raw.depends_on
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_u64)
                .collect(),
        );
        triage.entries.push(TriageEntry {
            issue,
            title: summary.title.clone(),
            html_url: summary.html_url.clone(),
            rank,
            reason: cut(reason.trim(), TRIAGE_REASON_MAX_CHARS),
            size: raw.size,
            depends_on: Vec::new(),
            questions,
        });
    }
    let accepted: Vec<u64> = triage.entries.iter().map(|entry| entry.issue).collect();
    for (entry, wanted) in triage.entries.iter_mut().zip(dependencies) {
        for number in wanted {
            if number != entry.issue
                && accepted.contains(&number)
                && !entry.depends_on.contains(&number)
            {
                entry.depends_on.push(number);
            }
        }
    }
    triage.entries.sort_by_key(|entry| entry.rank);
    triage
}

fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn known() -> Vec<IssueSummary> {
        [(12, "Fix save"), (14, "Add export"), (20, "Slow load")]
            .into_iter()
            .map(|(number, title)| IssueSummary {
                number,
                title: title.to_owned(),
                html_url: format!("https://github.com/acme/web/issues/{number}"),
            })
            .collect()
    }

    #[test]
    fn a_valid_file_is_sorted_by_rank_with_titles_from_the_context() {
        let text = r#"[
            {"issue": 20, "rank": 3, "reason": "c", "size": "L", "title": "forged", "html_url": "https://evil"},
            {"issue": 12, "rank": 1, "reason": "a", "size": "S"},
            {"issue": 14, "rank": 2, "reason": "b", "size": "M"}
        ]"#;

        let triage = parse_triage(text, &known());

        assert!(triage.refused.is_empty());
        let issues: Vec<u64> = triage.entries.iter().map(|entry| entry.issue).collect();
        assert_eq!(issues, [12, 14, 20]);
        assert_eq!(triage.entries[0].title, "Fix save");
        assert_eq!(
            triage.entries[2].html_url,
            "https://github.com/acme/web/issues/20"
        );
        assert_eq!(triage.entries[2].title, "Slow load");
        assert_eq!(triage.entries[2].size, TriageSize::L);
    }

    #[test]
    fn a_text_that_is_not_an_array_is_refused() {
        for text in ["not json", "{}", "null"] {
            let triage = parse_triage(text, &known());
            assert!(triage.entries.is_empty());
            assert_eq!(triage.refused, ["triage.json n'est pas un tableau valide"]);
        }
    }

    #[test]
    fn rows_past_the_maximum_are_ignored_with_a_reason() {
        let rows: Vec<String> = (1..=TRIAGE_MAX + 2)
            .map(|rank| format!(r#"{{"issue": 12, "rank": {rank}, "size": "S"}}"#))
            .collect();
        let text = format!("[{}]", rows.join(","));

        let triage = parse_triage(&text, &known());

        assert_eq!(triage.entries.len(), 1);
        assert_eq!(
            triage.refused[0],
            "au plus 50 lignes, les suivantes sont ignorées"
        );
        assert_eq!(triage.refused.len(), 1 + TRIAGE_MAX - 1);
        assert!(
            !triage
                .refused
                .iter()
                .any(|reason| reason.contains("ligne 51"))
        );
    }

    #[test]
    fn a_malformed_row_is_refused_by_position_and_the_others_kept() {
        let text = r#"[
            {"issue": 12, "rank": 1, "size": "S"},
            "nope",
            {"issue": 14, "rank": 2},
            {"issue": 14, "rank": "x", "size": "S"},
            {"issue": 14, "rank": 2, "size": "XL"},
            {"issue": 20, "rank": 3, "size": "M"}
        ]"#;

        let triage = parse_triage(text, &known());

        let issues: Vec<u64> = triage.entries.iter().map(|entry| entry.issue).collect();
        assert_eq!(issues, [12, 20]);
        assert_eq!(
            triage.refused,
            [
                "ligne 2 : format invalide",
                "ligne 3 : format invalide",
                "ligne 4 : format invalide",
                "ligne 5 : format invalide",
            ]
        );
    }

    #[test]
    fn an_issue_outside_the_context_is_refused() {
        let text = r#"[{"issue": 99, "rank": 1, "size": "S"}]"#;

        let triage = parse_triage(text, &known());

        assert!(triage.entries.is_empty());
        assert_eq!(triage.refused, ["#99 : issue absente du contexte du run"]);
    }

    #[test]
    fn an_issue_ranked_twice_keeps_the_first() {
        let text = r#"[
            {"issue": 12, "rank": 1, "size": "S"},
            {"issue": 12, "rank": 2, "size": "L"}
        ]"#;

        let triage = parse_triage(text, &known());

        assert_eq!(triage.entries.len(), 1);
        assert_eq!(triage.entries[0].size, TriageSize::S);
        assert_eq!(triage.refused, ["#12 : issue déjà classée"]);
    }

    #[test]
    fn a_rank_below_one_is_refused() {
        let text = r#"[
            {"issue": 12, "rank": 0, "size": "S"},
            {"issue": 14, "rank": -3, "size": "S"}
        ]"#;

        let triage = parse_triage(text, &known());

        assert!(triage.entries.is_empty());
        assert_eq!(
            triage.refused,
            ["#12 : rang invalide", "#14 : rang invalide"]
        );
    }

    #[test]
    fn a_rank_already_used_is_refused() {
        let text = r#"[
            {"issue": 12, "rank": 1, "size": "S"},
            {"issue": 14, "rank": 1, "size": "M"}
        ]"#;

        let triage = parse_triage(text, &known());

        assert_eq!(triage.entries.len(), 1);
        assert_eq!(triage.entries[0].issue, 12);
        assert_eq!(triage.refused, ["#14 : rang 1 déjà utilisé"]);
    }

    #[test]
    fn the_reason_is_optional_trimmed_and_cut_in_characters() {
        let long = "é".repeat(TRIAGE_REASON_MAX_CHARS + 10);
        let text = format!(
            r#"[
                {{"issue": 12, "rank": 1, "size": "S"}},
                {{"issue": 14, "rank": 2, "size": "S", "reason": "  utile  "}},
                {{"issue": 20, "rank": 3, "size": "S", "reason": "  {long}  "}}
            ]"#
        );

        let triage = parse_triage(&text, &known());

        assert_eq!(triage.entries[0].reason, "");
        assert_eq!(triage.entries[1].reason, "utile");
        assert_eq!(
            triage.entries[2].reason.chars().count(),
            TRIAGE_REASON_MAX_CHARS
        );
    }

    #[test]
    fn questions_are_trimmed_filtered_cut_and_capped() {
        let long = "q".repeat(TRIAGE_QUESTION_MAX_CHARS + 20);
        let text = format!(
            r#"[
                {{"issue": 12, "rank": 1, "size": "S", "questions": [
                    "  a ?  ", "", "   ", 7, null, "{long}", "b", "c", "d", "e"
                ]}},
                {{"issue": 14, "rank": 2, "size": "S"}}
            ]"#
        );

        let triage = parse_triage(&text, &known());

        let questions = &triage.entries[0].questions;
        assert_eq!(questions.len(), TRIAGE_QUESTIONS_MAX);
        assert_eq!(questions[0], "a ?");
        assert_eq!(questions[1].chars().count(), TRIAGE_QUESTION_MAX_CHARS);
        assert_eq!(questions[4], "d");
        assert!(triage.entries[1].questions.is_empty());
    }

    #[test]
    fn dependencies_keep_only_accepted_other_issues_without_duplicates() {
        let text = r#"[
            {"issue": 12, "rank": 1, "size": "S", "depends_on": [20, 12, 99, 14, 20, "x"]},
            {"issue": 14, "rank": 2, "size": "S"},
            {"issue": 20, "rank": 3, "size": "S", "depends_on": [14, 12]},
            {"issue": 77, "rank": 4, "size": "S"}
        ]"#;

        let triage = parse_triage(text, &known());

        assert_eq!(triage.entries[0].depends_on, [20, 14]);
        assert!(triage.entries[1].depends_on.is_empty());
        assert_eq!(triage.entries[2].depends_on, [14, 12]);
        assert_eq!(triage.refused, ["#77 : issue absente du contexte du run"]);
    }

    #[test]
    fn a_dependency_on_a_refused_row_is_dropped() {
        let text = r#"[
            {"issue": 12, "rank": 1, "size": "S", "depends_on": [14]},
            {"issue": 14, "rank": 1, "size": "S"}
        ]"#;

        let triage = parse_triage(text, &known());

        assert_eq!(triage.entries.len(), 1);
        assert!(triage.entries[0].depends_on.is_empty());
    }

    #[test]
    fn one_bad_entry_among_good_ones_leaves_the_good_ones() {
        let text = r#"[
            {"issue": 12, "rank": 1, "size": "S"},
            {"issue": 99, "rank": 2, "size": "S"},
            {"issue": 14, "rank": 3, "size": "M"}
        ]"#;

        let triage = parse_triage(text, &known());

        let issues: Vec<u64> = triage.entries.iter().map(|entry| entry.issue).collect();
        assert_eq!(issues, [12, 14]);
        assert_eq!(triage.refused.len(), 1);
    }

    #[test]
    fn unknown_extra_fields_are_ignored() {
        let text =
            r#"[{"issue": 12, "rank": 1, "size": "M", "priority": "high", "extra": {"a": 1}}]"#;

        let triage = parse_triage(text, &known());

        assert!(triage.refused.is_empty());
        assert_eq!(triage.entries.len(), 1);
    }
}
