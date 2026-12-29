pub mod ports;
pub mod service;

use chrono::{DateTime, Utc};
use matos_common::{CardId, CoreError, OrganizationId, RunId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::execution::RepositoryRef;

pub const PATH_MAX_CHARS: usize = 1024;
pub const BODY_MAX_CHARS: usize = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DiffNoteId(pub Uuid);

impl DiffNoteId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
}

impl Default for DiffNoteId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for DiffNoteId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// The file a note is about, as the diff names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotePath(String);

impl NotePath {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for NotePath {
    type Error = CoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let count = value.chars().count();
        if value.trim().is_empty() || count > PATH_MAX_CHARS {
            return Err(CoreError::Invalid(format!(
                "the path must hold 1 to {PATH_MAX_CHARS} characters"
            )));
        }
        if value.chars().any(char::is_control) {
            return Err(CoreError::Invalid(
                "the path holds a control character".into(),
            ));
        }
        Ok(Self(value))
    }
}

/// What the member writes, trimmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteBody(String);

impl NoteBody {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for NoteBody {
    type Error = CoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(CoreError::Invalid("the note is empty".into()));
        }
        if trimmed.chars().count() > BODY_MAX_CHARS {
            return Err(CoreError::Invalid(format!(
                "the note exceeds {BODY_MAX_CHARS} characters"
            )));
        }
        Ok(Self(trimmed.to_owned()))
    }
}

/// Lines `start..=end` of one side of the diff, from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineRange {
    start: i32,
    end: i32,
}

impl LineRange {
    pub fn new(start: i32, end: i32) -> Result<Self, CoreError> {
        if start < 1 || end < 1 {
            return Err(CoreError::Invalid("lines start at 1".into()));
        }
        if start > end {
            return Err(CoreError::Invalid(
                "the first line comes after the last".into(),
            ));
        }
        Ok(Self { start, end })
    }

    pub fn start(self) -> i32 {
        self.start
    }

    pub fn end(self) -> i32 {
        self.end
    }
}

impl std::fmt::Display for LineRange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.start == self.end {
            write!(f, "ligne {}", self.start)
        } else {
            write!(f, "lignes {}-{}", self.start, self.end)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    New,
    Old,
}

impl Side {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Old => "old",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::New => "côté nouveau",
            Self::Old => "côté ancien",
        }
    }
}

impl TryFrom<&str> for Side {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "new" => Ok(Self::New),
            "old" => Ok(Self::Old),
            other => Err(CoreError::Invalid(format!(
                "unknown side `{other}`, expected `new` or `old`"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffNoteStatus {
    Draft,
    Sent,
    Resolved,
}

impl DiffNoteStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Sent => "sent",
            Self::Resolved => "resolved",
        }
    }
}

impl TryFrom<&str> for DiffNoteStatus {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "draft" => Ok(Self::Draft),
            "sent" => Ok(Self::Sent),
            "resolved" => Ok(Self::Resolved),
            other => Err(CoreError::Invalid(format!(
                "unknown status `{other}`, expected `draft`, `sent` or `resolved`"
            ))),
        }
    }
}

/// Where a note points in a diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    /// The run whose diff was commented.
    pub run_id: Option<RunId>,
    /// The step of that run, its checkpoint number.
    pub step_id: Option<i32>,
    /// For a run over several repositories.
    pub repository: Option<RepositoryRef>,
    pub path: NotePath,
    pub lines: LineRange,
    pub side: Side,
}

/// A member's remark on lines of a diff, kept as a draft until sent to the
/// card's agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffNote {
    pub id: DiffNoteId,
    pub organization_id: OrganizationId,
    pub card_id: CardId,
    pub anchor: Anchor,
    pub body: NoteBody,
    pub status: DiffNoteStatus,
    pub author_subject: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub sent_at: Option<DateTime<Utc>>,
    pub resolved_at: Option<DateTime<Utc>>,
}

const INTRO: &str = "Voici mes remarques sur le diff, ligne par ligne. Applique-les puis dis-moi ce que tu as changé.";

/// The one message that hands every note to the agent: an intro, then each
/// note under its file and lines, its body quoted.
pub fn message(notes: &[DiffNote]) -> String {
    let mut text = INTRO.to_owned();
    for note in notes {
        let anchor = &note.anchor;
        text.push_str("\n\n`");
        text.push_str(anchor.path.as_str());
        text.push('`');
        if let Some(repository) = &anchor.repository {
            text.push_str(&format!(" ({repository})"));
        }
        text.push_str(&format!(" {} ({})", anchor.lines, anchor.side.label()));
        for line in note.body.as_str().lines() {
            text.push_str("\n>");
            if !line.is_empty() {
                text.push(' ');
                text.push_str(line);
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(path: &str, start: i32, end: i32, side: Side, body: &str) -> DiffNote {
        let now = Utc::now();
        DiffNote {
            id: DiffNoteId::new(),
            organization_id: OrganizationId::new(),
            card_id: CardId::new(),
            anchor: Anchor {
                run_id: None,
                step_id: None,
                repository: None,
                path: NotePath::try_from(path.to_owned()).unwrap(),
                lines: LineRange::new(start, end).unwrap(),
                side,
            },
            body: NoteBody::try_from(body.to_owned()).unwrap(),
            status: DiffNoteStatus::Draft,
            author_subject: "user-1".into(),
            created_at: now,
            updated_at: now,
            sent_at: None,
            resolved_at: None,
        }
    }

    #[test]
    fn a_range_starts_at_one_and_never_runs_backwards() {
        assert!(LineRange::new(1, 1).is_ok());
        assert!(LineRange::new(10, 12).is_ok());
        for (start, end) in [(0, 3), (3, 0), (-1, 2), (5, 4)] {
            assert!(
                matches!(LineRange::new(start, end), Err(CoreError::Invalid(_))),
                "{start}-{end}"
            );
        }
    }

    #[test]
    fn a_body_is_trimmed_and_bounded() {
        assert_eq!(
            NoteBody::try_from("  Renomme  ".to_owned())
                .unwrap()
                .as_str(),
            "Renomme"
        );
        assert!(NoteBody::try_from("   ".to_owned()).is_err());
        assert!(NoteBody::try_from("é".repeat(BODY_MAX_CHARS)).is_ok());
        assert!(NoteBody::try_from("é".repeat(BODY_MAX_CHARS + 1)).is_err());
    }

    #[test]
    fn a_path_is_bounded_and_printable() {
        assert!(NotePath::try_from("src/lib.rs".to_owned()).is_ok());
        assert!(NotePath::try_from(String::new()).is_err());
        assert!(NotePath::try_from("a".repeat(PATH_MAX_CHARS + 1)).is_err());
        assert!(NotePath::try_from("a\nb".to_owned()).is_err());
    }

    #[test]
    fn sides_and_statuses_round_trip() {
        for side in [Side::New, Side::Old] {
            assert_eq!(Side::try_from(side.as_str()).unwrap(), side);
        }
        for status in [
            DiffNoteStatus::Draft,
            DiffNoteStatus::Sent,
            DiffNoteStatus::Resolved,
        ] {
            assert_eq!(DiffNoteStatus::try_from(status.as_str()).unwrap(), status);
        }
        assert!(Side::try_from("both").is_err());
        assert!(DiffNoteStatus::try_from("open").is_err());
    }

    #[test]
    fn the_message_anchors_each_note_to_its_file_and_lines() {
        let mut other = note("README.md", 3, 3, Side::Old, "Garde ce titre");
        other.anchor.repository = Some("acme/api".parse().unwrap());
        let text = message(&[
            note(
                "src/lib.rs",
                10,
                12,
                Side::New,
                "Renomme `x`.\n\nPuis teste.",
            ),
            other,
        ]);
        assert_eq!(
            text,
            format!(
                "{INTRO}\n\n`src/lib.rs` lignes 10-12 (côté nouveau)\n> Renomme `x`.\n>\n> Puis teste.\n\n`README.md` (acme/api) ligne 3 (côté ancien)\n> Garde ce titre"
            )
        );
    }
}
