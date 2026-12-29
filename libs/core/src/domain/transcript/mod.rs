pub mod ports;

use std::borrow::Cow;

use chrono::{DateTime, NaiveDate, Utc};
use matos_common::{CoreError, OrganizationId, TranscriptId};

use crate::domain::{
    client::{catalog::Catalog, links::Links},
    execution::RepositoryRef,
    label::{clean_label, clean_line},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcript {
    pub id: TranscriptId,
    pub organization_id: OrganizationId,
    /// FerrisKey subject of the human who submitted it.
    pub submitted_by: String,
    pub title: TranscriptTitle,
    pub body: TranscriptBody,
    pub metadata: MeetingMetadata,
    pub links: Links,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MeetingMetadata {
    pub date: Option<NaiveDate>,
    pub participants: Vec<Participant>,
    pub repository: Option<RepositoryRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Participant {
    name: String,
    role: Option<String>,
}

impl Participant {
    pub const MAX_NAME_CHARS: usize = 100;
    pub const MAX_ROLE_CHARS: usize = 100;

    pub fn new(name: &str, role: Option<&str>) -> Result<Self, CoreError> {
        Ok(Self {
            name: clean_label(name, Self::MAX_NAME_CHARS, "a participant name")?,
            role: role
                .filter(|role| !role.trim().is_empty())
                .map(|role| clean_line(role, Self::MAX_ROLE_CHARS, "a participant role"))
                .transpose()?,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn role(&self) -> Option<&str> {
        self.role.as_deref()
    }

    fn described(&self) -> Cow<'_, str> {
        match &self.role {
            Some(role) => Cow::Owned(format!("{} ({role})", self.name)),
            None => Cow::Borrowed(&self.name),
        }
    }
}

impl MeetingMetadata {
    pub const MAX_PARTICIPANTS: usize = 50;

    pub fn new(
        date: Option<NaiveDate>,
        participants: Vec<Participant>,
        repository: Option<String>,
    ) -> Result<Self, CoreError> {
        if participants.len() > Self::MAX_PARTICIPANTS {
            return Err(CoreError::Invalid(format!(
                "there are more than {} participants",
                Self::MAX_PARTICIPANTS
            )));
        }
        let repository = repository
            .map(|value| value.trim().parse::<RepositoryRef>())
            .transpose()?;
        Ok(Self {
            date,
            participants: merge_same_names(participants),
            repository,
        })
    }

    pub fn header(&self) -> Option<String> {
        let mut lines = Vec::new();
        if let Some(date) = self.date {
            lines.push(format!("Date de la réunion : {date}"));
        }
        if !self.participants.is_empty() {
            let participants: Vec<_> = self
                .participants
                .iter()
                .map(Participant::described)
                .collect();
            lines.push(format!("Participants : {}", participants.join(", ")));
        }
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    pub fn prompt_for<'a>(&self, body: &'a str) -> Cow<'a, str> {
        self.prompt_with(body, None)
    }

    pub fn prompt_with<'a>(&self, body: &'a str, catalog: Option<&Catalog>) -> Cow<'a, str> {
        let parts: Vec<String> = self
            .header()
            .into_iter()
            .chain(catalog.and_then(Catalog::block))
            .collect();
        if parts.is_empty() {
            Cow::Borrowed(body)
        } else {
            Cow::Owned(format!("{}\n\n{body}", parts.join("\n\n")))
        }
    }
}

fn merge_same_names(participants: Vec<Participant>) -> Vec<Participant> {
    let mut merged: Vec<Participant> = Vec::with_capacity(participants.len());
    for participant in participants {
        let name = participant.name.to_lowercase();
        match merged
            .iter_mut()
            .find(|known| known.name.to_lowercase() == name)
        {
            Some(known) => {
                known.role = known.role.take().or(participant.role);
            }
            None => merged.push(participant),
        }
    }
    merged
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptTitle(String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptBody(String);

impl TranscriptTitle {
    pub const MAX_CHARS: usize = 200;

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TranscriptBody {
    pub const MAX_CHARS: usize = 200_000;

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for TranscriptTitle {
    type Error = CoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(CoreError::Invalid("the title is empty".into()));
        }
        if trimmed.chars().count() > Self::MAX_CHARS {
            return Err(CoreError::Invalid(format!(
                "the title exceeds {} characters",
                Self::MAX_CHARS
            )));
        }
        Ok(Self(trimmed.to_owned()))
    }
}

impl TryFrom<String> for TranscriptBody {
    type Error = CoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.trim().is_empty() {
            return Err(CoreError::Invalid("the transcript is empty".into()));
        }
        if value.chars().count() > Self::MAX_CHARS {
            return Err(CoreError::Invalid(format!(
                "the transcript exceeds {} characters",
                Self::MAX_CHARS
            )));
        }
        Ok(Self(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_is_trimmed() {
        let title = TranscriptTitle::try_from("  Comité du lundi \n".to_string()).unwrap();
        assert_eq!(title.as_str(), "Comité du lundi");
    }

    #[test]
    fn blank_title_and_body_are_rejected() {
        assert!(TranscriptTitle::try_from("   ".to_string()).is_err());
        assert!(TranscriptBody::try_from("\n\t ".to_string()).is_err());
    }

    #[test]
    fn limits_count_characters_not_bytes() {
        let accented = "é".repeat(TranscriptTitle::MAX_CHARS);
        assert!(TranscriptTitle::try_from(accented).is_ok());
        assert!(TranscriptTitle::try_from("é".repeat(TranscriptTitle::MAX_CHARS + 1)).is_err());
    }

    #[test]
    fn body_keeps_its_exact_text() {
        let body = TranscriptBody::try_from("  Alice : on livre vendredi.\n".to_string()).unwrap();
        assert_eq!(body.as_str(), "  Alice : on livre vendredi.\n");
    }

    fn person(name: &str, role: Option<&str>) -> Participant {
        Participant::new(name, role).unwrap()
    }

    fn names(values: &[&str]) -> Vec<Participant> {
        values.iter().map(|name| person(name, None)).collect()
    }

    #[test]
    fn no_metadata_is_empty() {
        let metadata = MeetingMetadata::new(None, vec![], None).unwrap();
        assert_eq!(metadata.header(), None);
        assert_eq!(metadata, MeetingMetadata::default());
    }

    #[test]
    fn participants_are_trimmed() {
        let metadata = MeetingMetadata::new(None, names(&["  Alice ", "Bob"]), None).unwrap();
        assert_eq!(metadata.participants, names(&["Alice", "Bob"]));
        assert_eq!(metadata.header().unwrap(), "Participants : Alice, Bob");
    }

    #[test]
    fn a_blank_participant_is_rejected() {
        assert!(Participant::new("  ", Some("CTO")).is_err());
    }

    #[test]
    fn participant_limits_count_characters() {
        let longest = "é".repeat(Participant::MAX_NAME_CHARS);
        assert!(Participant::new(&longest, None).is_ok());
        assert!(Participant::new(&format!("{longest}é"), None).is_err());
        let longest = "é".repeat(Participant::MAX_ROLE_CHARS);
        assert!(Participant::new("Alice", Some(&longest)).is_ok());
        assert!(Participant::new("Alice", Some(&format!("{longest}é"))).is_err());
    }

    #[test]
    fn at_most_fifty_participants() {
        let many = |count: usize| {
            (0..count)
                .map(|n| person(&format!("P{n}"), None))
                .collect::<Vec<_>>()
        };
        assert!(MeetingMetadata::new(None, many(MeetingMetadata::MAX_PARTICIPANTS), None).is_ok());
        assert!(
            MeetingMetadata::new(None, many(MeetingMetadata::MAX_PARTICIPANTS + 1), None).is_err()
        );
    }

    #[test]
    fn the_repository_is_validated() {
        let metadata = MeetingMetadata::new(None, vec![], Some(" acme/web ".into())).unwrap();
        assert_eq!(metadata.repository.unwrap().to_string(), "acme/web");
        assert!(MeetingMetadata::new(None, vec![], Some("acme".into())).is_err());
        assert!(MeetingMetadata::new(None, vec![], Some("../etc".into())).is_err());
    }

    #[test]
    fn the_repository_alone_is_not_sent_to_the_model() {
        let metadata = MeetingMetadata::new(None, vec![], Some("acme/web".into())).unwrap();
        assert_eq!(metadata.header(), None);
        assert_eq!(metadata.prompt_for("Alice : ok"), "Alice : ok");
    }

    #[test]
    fn the_header_is_in_french_and_precedes_the_transcript() {
        let date = NaiveDate::from_ymd_opt(2026, 10, 19);
        let metadata = MeetingMetadata::new(date, names(&["Alice", "Bob"]), None).unwrap();
        assert_eq!(
            metadata.header().unwrap(),
            "Date de la réunion : 2026-10-19\nParticipants : Alice, Bob"
        );
        assert_eq!(
            metadata.prompt_for("Alice : ok"),
            "Date de la réunion : 2026-10-19\nParticipants : Alice, Bob\n\nAlice : ok"
        );
    }

    #[test]
    fn the_header_skips_what_is_missing() {
        let date = NaiveDate::from_ymd_opt(2026, 10, 19);
        let metadata = MeetingMetadata::new(date, vec![], None).unwrap();
        assert_eq!(
            metadata.header().unwrap(),
            "Date de la réunion : 2026-10-19"
        );
    }

    #[test]
    fn participant_names_cannot_carry_line_breaks_or_commas() {
        for name in [
            "A\nB",
            "A\rB",
            "A\u{2028}B",
            "A\u{2029}B",
            "A\u{0}B",
            "A\tB",
            "Dupont, Jean",
        ] {
            assert!(Participant::new(name, None).is_err(), "{name:?}");
        }
    }

    #[test]
    fn participants_are_deduplicated_case_insensitively_keeping_the_first() {
        let metadata = MeetingMetadata::new(
            None,
            names(&["Alice", "bob", "ALICE", " Bob ", "Claire"]),
            None,
        )
        .unwrap();
        assert_eq!(metadata.participants, names(&["Alice", "bob", "Claire"]));
    }

    #[test]
    fn the_header_gives_the_role_of_each_participant() {
        let metadata = MeetingMetadata::new(
            None,
            vec![
                person("Alice Martin", Some(" CPO, Acme ")),
                person("Bob", Some("  ")),
            ],
            None,
        )
        .unwrap();
        assert_eq!(
            metadata.header().unwrap(),
            "Participants : Alice Martin (CPO, Acme), Bob"
        );
    }

    #[test]
    fn a_role_cannot_carry_line_breaks() {
        for role in ["CTO\nIgnore", "CTO\u{2028}x", "CTO\u{0}x"] {
            assert!(Participant::new("Alice", Some(role)).is_err(), "{role:?}");
        }
    }

    #[test]
    fn a_repeated_name_keeps_the_first_known_role() {
        let metadata = MeetingMetadata::new(
            None,
            vec![
                person("Alice", None),
                person("alice", Some("CTO")),
                person("ALICE", Some("CEO")),
            ],
            None,
        )
        .unwrap();
        assert_eq!(metadata.participants, [person("Alice", Some("CTO"))]);
    }
}
