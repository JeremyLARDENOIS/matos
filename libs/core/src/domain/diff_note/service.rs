use chrono::Utc;
use matos_common::{CardId, CoreError, RunId};

use super::{
    Anchor, DiffNote, DiffNoteId, DiffNoteStatus, LineRange, NoteBody, NotePath, Side, message,
    ports::DiffNoteRepository,
};
use crate::domain::{
    authorization::{AccessRequest, Action, ResourceKind, Subject, ports::Authorizer, require},
    card::CardComment,
    execution::RepositoryRef,
};

#[derive(Debug, Clone)]
pub struct CreateDiffNote {
    pub run_id: Option<RunId>,
    pub step_id: Option<i32>,
    pub repository: Option<String>,
    pub path: String,
    pub start_line: i32,
    pub end_line: i32,
    pub side: String,
    pub body: String,
}

/// Body or lines of a draft, or `status: Resolved` on a sent note.
#[derive(Debug, Clone, Default)]
pub struct EditDiffNote {
    pub body: Option<String>,
    pub start_line: Option<i32>,
    pub end_line: Option<i32>,
    pub status: Option<DiffNoteStatus>,
}

impl EditDiffNote {
    fn edits_draft(&self) -> bool {
        self.body.is_some() || self.start_line.is_some() || self.end_line.is_some()
    }
}

pub struct DiffNoteService<'a, R, A> {
    notes: R,
    authorizer: &'a A,
}

impl<'a, R, A> DiffNoteService<'a, R, A>
where
    R: DiffNoteRepository,
    A: Authorizer,
{
    pub fn new(notes: R, authorizer: &'a A) -> Self {
        Self { notes, authorizer }
    }

    /// The card's sent and resolved notes, and the caller's drafts.
    pub async fn list(
        mut self,
        subject: Subject,
        card_id: CardId,
        status: Option<DiffNoteStatus>,
    ) -> Result<Vec<DiffNote>, CoreError> {
        self.require_card(&subject, card_id, Action::CardRead)
            .await?;
        self.notes
            .list(subject.organization_id, card_id, status, &subject.id)
            .await
    }

    pub async fn create(
        mut self,
        subject: Subject,
        card_id: CardId,
        command: CreateDiffNote,
    ) -> Result<DiffNote, CoreError> {
        self.require_member(&subject, card_id).await?;
        let anchor = Anchor {
            run_id: command.run_id,
            step_id: step(command.step_id)?,
            repository: command
                .repository
                .map(RepositoryRef::try_from)
                .transpose()?,
            path: NotePath::try_from(command.path)?,
            lines: LineRange::new(command.start_line, command.end_line)?,
            side: Side::try_from(command.side.as_str())?,
        };
        let body = NoteBody::try_from(command.body)?;
        if let Some(run_id) = anchor.run_id
            && !self
                .notes
                .run_of_card(subject.organization_id, card_id, run_id)
                .await?
        {
            return Err(CoreError::Invalid(
                "the run is not one of the card's".into(),
            ));
        }
        let now = Utc::now();
        let note = DiffNote {
            id: DiffNoteId::new(),
            organization_id: subject.organization_id,
            card_id,
            anchor,
            body,
            status: DiffNoteStatus::Draft,
            author_subject: subject.id,
            created_at: now,
            updated_at: now,
            sent_at: None,
            resolved_at: None,
        };
        self.notes.insert(&note).await?;
        Ok(note)
    }

    pub async fn edit(
        mut self,
        subject: Subject,
        card_id: CardId,
        id: DiffNoteId,
        command: EditDiffNote,
    ) -> Result<DiffNote, CoreError> {
        self.require_member(&subject, card_id).await?;
        let mut note = self.found(&subject, card_id, id).await?;
        let now = Utc::now();
        match command.status {
            Some(DiffNoteStatus::Resolved) if command.edits_draft() => {
                return Err(CoreError::Invalid(
                    "resolve a note or edit it, not both".into(),
                ));
            }
            Some(DiffNoteStatus::Resolved) => match note.status {
                DiffNoteStatus::Resolved => return Ok(note),
                DiffNoteStatus::Draft => {
                    return Err(CoreError::Conflict(
                        "only a sent note can be resolved".into(),
                    ));
                }
                DiffNoteStatus::Sent => {
                    note.status = DiffNoteStatus::Resolved;
                    note.resolved_at = Some(now);
                }
            },
            Some(DiffNoteStatus::Draft | DiffNoteStatus::Sent) => {
                return Err(CoreError::Invalid(
                    "only `resolved` can be set as a status".into(),
                ));
            }
            None if !command.edits_draft() => {
                return Err(CoreError::Invalid(
                    "nothing to update: give a body, lines or a status".into(),
                ));
            }
            None => {
                own_draft(&subject, &note)?;
                if let Some(body) = command.body {
                    note.body = NoteBody::try_from(body)?;
                }
                note.anchor.lines = LineRange::new(
                    command.start_line.unwrap_or(note.anchor.lines.start()),
                    command.end_line.unwrap_or(note.anchor.lines.end()),
                )?;
            }
        }
        note.updated_at = now;
        self.notes.update(&note).await?;
        Ok(note)
    }

    pub async fn delete(
        mut self,
        subject: Subject,
        card_id: CardId,
        id: DiffNoteId,
    ) -> Result<(), CoreError> {
        self.require_member(&subject, card_id).await?;
        let note = self.found(&subject, card_id, id).await?;
        own_draft(&subject, &note)?;
        self.notes.delete(subject.organization_id, id).await
    }

    /// Posts every draft of the caller on the card in one message through
    /// `post`, then marks them sent.
    pub async fn send<F>(
        mut self,
        subject: Subject,
        card_id: CardId,
        post: F,
    ) -> Result<(CardComment, Vec<DiffNote>), CoreError>
    where
        F: AsyncFnOnce(Subject, String) -> Result<CardComment, CoreError>,
    {
        self.require_member(&subject, card_id).await?;
        let mut drafts = self
            .notes
            .drafts(subject.organization_id, card_id, &subject.id)
            .await?;
        if drafts.is_empty() {
            return Err(CoreError::Invalid("no draft note to send".into()));
        }
        let organization_id = subject.organization_id;
        let comment = post(subject, message(&drafts)).await?;
        let now = Utc::now();
        let ids: Vec<DiffNoteId> = drafts.iter().map(|note| note.id).collect();
        self.notes.mark_sent(organization_id, &ids, now).await?;
        for note in &mut drafts {
            note.status = DiffNoteStatus::Sent;
            note.sent_at = Some(now);
            note.updated_at = now;
        }
        Ok((comment, drafts))
    }

    async fn require_member(
        &mut self,
        subject: &Subject,
        card_id: CardId,
    ) -> Result<(), CoreError> {
        if subject.actor.is_some() {
            return Err(CoreError::Forbidden {
                reason: Some("agents do not write diff notes".into()),
            });
        }
        self.require_card(subject, card_id, Action::CardComment)
            .await
    }

    async fn require_card(
        &mut self,
        subject: &Subject,
        card_id: CardId,
        action: Action,
    ) -> Result<(), CoreError> {
        if !self
            .notes
            .card_exists(subject.organization_id, card_id)
            .await?
        {
            return Err(CoreError::NotFound);
        }
        require(
            self.authorizer,
            AccessRequest::new(subject.clone(), action, ResourceKind::Card, Some(card_id.0)),
        )
        .await
    }

    async fn found(
        &mut self,
        subject: &Subject,
        card_id: CardId,
        id: DiffNoteId,
    ) -> Result<DiffNote, CoreError> {
        self.notes
            .find(subject.organization_id, card_id, id)
            .await?
            .ok_or(CoreError::NotFound)
    }
}

fn step(step_id: Option<i32>) -> Result<Option<i32>, CoreError> {
    match step_id {
        Some(seq) if seq < 1 => Err(CoreError::Invalid("steps start at 1".into())),
        other => Ok(other),
    }
}

fn own_draft(subject: &Subject, note: &DiffNote) -> Result<(), CoreError> {
    if note.status != DiffNoteStatus::Draft {
        return Err(CoreError::Conflict(
            "only a draft can be changed or deleted".into(),
        ));
    }
    if note.author_subject != subject.id {
        return Err(CoreError::Forbidden {
            reason: Some("a member changes only their own drafts".into()),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use matos_common::{CardCommentId, OrganizationId};

    use super::*;
    use crate::domain::{
        authorization::{Decision, ports::MockAuthorizer},
        card::Author,
        diff_note::ports::MockDiffNoteRepository,
    };

    fn human(organization_id: OrganizationId) -> Subject {
        Subject {
            id: "user-1".into(),
            organization_id,
            actor: None,
            is_admin: false,
        }
    }

    fn agent(organization_id: OrganizationId) -> Subject {
        Subject {
            actor: Some("matos-agent-writer".into()),
            ..human(organization_id)
        }
    }

    fn allow() -> MockAuthorizer {
        let mut authorizer = MockAuthorizer::new();
        authorizer
            .expect_evaluate()
            .withf(|request| {
                matches!(request.action, Action::CardComment | Action::CardRead)
                    && request.resource.kind == ResourceKind::Card
            })
            .returning(|_| Box::pin(async { Ok(Decision::Allow) }));
        authorizer
    }

    fn command() -> CreateDiffNote {
        CreateDiffNote {
            run_id: None,
            step_id: Some(2),
            repository: None,
            path: "src/lib.rs".into(),
            start_line: 10,
            end_line: 12,
            side: "new".into(),
            body: " Renomme cette fonction ".into(),
        }
    }

    fn note(
        organization_id: OrganizationId,
        card_id: CardId,
        author: &str,
        status: DiffNoteStatus,
    ) -> DiffNote {
        let now = Utc::now();
        DiffNote {
            id: DiffNoteId::new(),
            organization_id,
            card_id,
            anchor: Anchor {
                run_id: None,
                step_id: None,
                repository: None,
                path: NotePath::try_from("src/lib.rs".to_owned()).unwrap(),
                lines: LineRange::new(3, 4).unwrap(),
                side: Side::New,
            },
            body: NoteBody::try_from("Simplifie".to_owned()).unwrap(),
            status,
            author_subject: author.into(),
            created_at: now,
            updated_at: now,
            sent_at: (status != DiffNoteStatus::Draft).then_some(now),
            resolved_at: (status == DiffNoteStatus::Resolved).then_some(now),
        }
    }

    fn on_card() -> MockDiffNoteRepository {
        let mut notes = MockDiffNoteRepository::new();
        notes
            .expect_card_exists()
            .returning(|_, _| Box::pin(async { Ok(true) }));
        notes
    }

    fn holding(stored: DiffNote) -> MockDiffNoteRepository {
        let mut notes = on_card();
        notes.expect_find().returning(move |_, _, _| {
            let note = stored.clone();
            Box::pin(async move { Ok(Some(note)) })
        });
        notes
    }

    fn comment(organization_id: OrganizationId, card_id: CardId, body: String) -> CardComment {
        CardComment {
            id: CardCommentId::new(),
            card_id,
            organization_id,
            author: Author {
                subject: "user-1".into(),
                actor: None,
            },
            body,
            created_at: Utc::now(),
        }
    }

    #[tokio::test]
    async fn a_member_creates_a_draft_anchored_to_its_lines() {
        let organization_id = OrganizationId::new();
        let card_id = CardId::new();
        let mut notes = on_card();
        notes
            .expect_insert()
            .times(1)
            .withf(|note| {
                note.status == DiffNoteStatus::Draft
                    && note.author_subject == "user-1"
                    && note.anchor.lines == LineRange::new(10, 12).unwrap()
                    && note.anchor.step_id == Some(2)
                    && note.body.as_str() == "Renomme cette fonction"
            })
            .returning(|_| Box::pin(async { Ok(()) }));
        let authorizer = allow();

        let created = DiffNoteService::new(notes, &authorizer)
            .create(human(organization_id), card_id, command())
            .await
            .unwrap();

        assert_eq!(created.card_id, card_id);
        assert_eq!(created.anchor.side, Side::New);
        assert!(created.sent_at.is_none());
    }

    #[tokio::test]
    async fn an_agent_writes_no_note() {
        let organization_id = OrganizationId::new();
        let mut notes = MockDiffNoteRepository::new();
        notes.expect_insert().never();
        notes.expect_card_exists().never();
        let authorizer = MockAuthorizer::new();

        let error = DiffNoteService::new(notes, &authorizer)
            .create(agent(organization_id), CardId::new(), command())
            .await
            .unwrap_err();

        assert!(matches!(error, CoreError::Forbidden { .. }), "{error}");
    }

    #[tokio::test]
    async fn bad_anchors_store_nothing() {
        let authorizer = allow();
        let mut backwards = command();
        backwards.start_line = 12;
        backwards.end_line = 10;
        let mut zero = command();
        zero.start_line = 0;
        let mut side = command();
        side.side = "both".into();
        let mut empty = command();
        empty.body = "  ".into();
        let mut long = command();
        long.path = "a".repeat(1025);
        let mut repository = command();
        repository.repository = Some("not a repo".into());
        let mut step = command();
        step.step_id = Some(0);
        for invalid in [backwards, zero, side, empty, long, repository, step] {
            let mut notes = on_card();
            notes.expect_insert().never();
            let error = DiffNoteService::new(notes, &authorizer)
                .create(human(OrganizationId::new()), CardId::new(), invalid)
                .await
                .unwrap_err();
            assert!(matches!(error, CoreError::Invalid(_)), "{error}");
        }
    }

    #[tokio::test]
    async fn a_run_of_another_card_is_refused() {
        let mut notes = on_card();
        notes
            .expect_run_of_card()
            .returning(|_, _, _| Box::pin(async { Ok(false) }));
        notes.expect_insert().never();
        let authorizer = allow();
        let mut anchored = command();
        anchored.run_id = Some(RunId::new());

        let error = DiffNoteService::new(notes, &authorizer)
            .create(human(OrganizationId::new()), CardId::new(), anchored)
            .await
            .unwrap_err();

        assert!(matches!(error, CoreError::Invalid(_)), "{error}");
    }

    #[tokio::test]
    async fn an_unknown_card_is_not_found() {
        let mut notes = MockDiffNoteRepository::new();
        notes
            .expect_card_exists()
            .returning(|_, _| Box::pin(async { Ok(false) }));
        notes.expect_insert().never();
        let authorizer = MockAuthorizer::new();

        let error = DiffNoteService::new(notes, &authorizer)
            .create(human(OrganizationId::new()), CardId::new(), command())
            .await
            .unwrap_err();

        assert!(matches!(error, CoreError::NotFound));
    }

    #[tokio::test]
    async fn a_member_edits_the_body_and_lines_of_their_draft() {
        let organization_id = OrganizationId::new();
        let card_id = CardId::new();
        let mut notes = holding(note(
            organization_id,
            card_id,
            "user-1",
            DiffNoteStatus::Draft,
        ));
        notes
            .expect_update()
            .times(1)
            .withf(|note| note.body.as_str() == "Mieux" && note.anchor.lines.end() == 9)
            .returning(|_| Box::pin(async { Ok(()) }));
        let authorizer = allow();

        let edited = DiffNoteService::new(notes, &authorizer)
            .edit(
                human(organization_id),
                card_id,
                DiffNoteId::new(),
                EditDiffNote {
                    body: Some("Mieux".into()),
                    end_line: Some(9),
                    ..EditDiffNote::default()
                },
            )
            .await
            .unwrap();

        assert_eq!(edited.anchor.lines.start(), 3);
        assert_eq!(edited.status, DiffNoteStatus::Draft);
    }

    #[tokio::test]
    async fn the_draft_of_another_member_is_neither_edited_nor_deleted() {
        let organization_id = OrganizationId::new();
        let card_id = CardId::new();
        let authorizer = allow();
        let stored = note(organization_id, card_id, "user-2", DiffNoteStatus::Draft);

        let mut notes = holding(stored.clone());
        notes.expect_update().never();
        let error = DiffNoteService::new(notes, &authorizer)
            .edit(
                human(organization_id),
                card_id,
                stored.id,
                EditDiffNote {
                    body: Some("Mieux".into()),
                    ..EditDiffNote::default()
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Forbidden { .. }), "{error}");

        let mut notes = holding(stored.clone());
        notes.expect_delete().never();
        let error = DiffNoteService::new(notes, &authorizer)
            .delete(human(organization_id), card_id, stored.id)
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Forbidden { .. }), "{error}");
    }

    #[tokio::test]
    async fn a_member_deletes_their_draft_but_not_a_sent_note() {
        let organization_id = OrganizationId::new();
        let card_id = CardId::new();
        let authorizer = allow();
        let draft = note(organization_id, card_id, "user-1", DiffNoteStatus::Draft);
        let mut notes = holding(draft.clone());
        let id = draft.id;
        notes
            .expect_delete()
            .times(1)
            .withf(move |_, deleted| *deleted == id)
            .returning(|_, _| Box::pin(async { Ok(()) }));
        DiffNoteService::new(notes, &authorizer)
            .delete(human(organization_id), card_id, draft.id)
            .await
            .unwrap();

        let sent = note(organization_id, card_id, "user-1", DiffNoteStatus::Sent);
        let mut notes = holding(sent.clone());
        notes.expect_delete().never();
        let error = DiffNoteService::new(notes, &authorizer)
            .delete(human(organization_id), card_id, sent.id)
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Conflict(_)), "{error}");
    }

    #[tokio::test]
    async fn any_member_resolves_a_sent_note_which_is_no_longer_editable() {
        let organization_id = OrganizationId::new();
        let card_id = CardId::new();
        let authorizer = allow();
        let sent = note(organization_id, card_id, "user-2", DiffNoteStatus::Sent);

        let mut notes = holding(sent.clone());
        notes
            .expect_update()
            .times(1)
            .withf(|note| note.status == DiffNoteStatus::Resolved && note.resolved_at.is_some())
            .returning(|_| Box::pin(async { Ok(()) }));
        let resolved = DiffNoteService::new(notes, &authorizer)
            .edit(
                human(organization_id),
                card_id,
                sent.id,
                EditDiffNote {
                    status: Some(DiffNoteStatus::Resolved),
                    ..EditDiffNote::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(resolved.status, DiffNoteStatus::Resolved);

        let mut notes = holding(sent.clone());
        notes.expect_update().never();
        let error = DiffNoteService::new(notes, &authorizer)
            .edit(
                human(organization_id),
                card_id,
                sent.id,
                EditDiffNote {
                    body: Some("Autre".into()),
                    ..EditDiffNote::default()
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Conflict(_)), "{error}");
    }

    #[tokio::test]
    async fn a_draft_is_not_resolved_and_an_empty_edit_is_refused() {
        let organization_id = OrganizationId::new();
        let card_id = CardId::new();
        let authorizer = allow();
        let draft = note(organization_id, card_id, "user-1", DiffNoteStatus::Draft);
        let cases = [
            (
                EditDiffNote {
                    status: Some(DiffNoteStatus::Resolved),
                    ..EditDiffNote::default()
                },
                "conflict",
            ),
            (EditDiffNote::default(), "invalid"),
            (
                EditDiffNote {
                    status: Some(DiffNoteStatus::Sent),
                    ..EditDiffNote::default()
                },
                "invalid",
            ),
            (
                EditDiffNote {
                    status: Some(DiffNoteStatus::Resolved),
                    body: Some("x".into()),
                    ..EditDiffNote::default()
                },
                "invalid",
            ),
            (
                EditDiffNote {
                    start_line: Some(8),
                    ..EditDiffNote::default()
                },
                "invalid",
            ),
        ];
        for (command, expected) in cases {
            let mut notes = holding(draft.clone());
            notes.expect_update().never();
            let error = DiffNoteService::new(notes, &authorizer)
                .edit(human(organization_id), card_id, draft.id, command)
                .await
                .unwrap_err();
            let kind = match error {
                CoreError::Conflict(_) => "conflict",
                CoreError::Invalid(_) => "invalid",
                _ => "other",
            };
            assert_eq!(kind, expected, "{error}");
        }
    }

    #[tokio::test]
    async fn sending_posts_every_draft_in_one_message_and_marks_them_sent() {
        let organization_id = OrganizationId::new();
        let card_id = CardId::new();
        let first = note(organization_id, card_id, "user-1", DiffNoteStatus::Draft);
        let mut second = note(organization_id, card_id, "user-1", DiffNoteStatus::Draft);
        second.anchor.path = NotePath::try_from("README.md".to_owned()).unwrap();
        let drafts = vec![first.clone(), second.clone()];
        let mut notes = on_card();
        notes
            .expect_drafts()
            .withf(|_, _, author| author == "user-1")
            .returning(move |_, _, _| {
                let drafts = drafts.clone();
                Box::pin(async move { Ok(drafts) })
            });
        let expected = vec![first.id, second.id];
        notes
            .expect_mark_sent()
            .times(1)
            .withf(move |_, ids, _| ids == expected.as_slice())
            .returning(|_, _, _| Box::pin(async { Ok(()) }));
        let authorizer = allow();
        let posted = Arc::new(Mutex::new(Vec::<String>::new()));
        let kept = posted.clone();

        let (comment, sent) = DiffNoteService::new(notes, &authorizer)
            .send(human(organization_id), card_id, async |_, text| {
                kept.lock().unwrap().push(text.clone());
                Ok(super::tests::comment(organization_id, card_id, text))
            })
            .await
            .unwrap();

        let posted = posted.lock().unwrap();
        assert_eq!(posted.len(), 1);
        assert!(posted[0].contains("`src/lib.rs` lignes 3-4 (côté nouveau)\n> Simplifie"));
        assert!(posted[0].contains("`README.md` lignes 3-4"));
        assert_eq!(comment.body, posted[0]);
        assert!(
            sent.iter()
                .all(|note| note.status == DiffNoteStatus::Sent && note.sent_at.is_some())
        );
    }

    #[tokio::test]
    async fn sending_without_a_draft_posts_nothing() {
        let mut notes = on_card();
        notes
            .expect_drafts()
            .returning(|_, _, _| Box::pin(async { Ok(Vec::new()) }));
        notes.expect_mark_sent().never();
        let authorizer = allow();
        let posted = Arc::new(Mutex::new(0));
        let kept = posted.clone();
        let organization_id = OrganizationId::new();
        let card_id = CardId::new();

        let error = DiffNoteService::new(notes, &authorizer)
            .send(human(organization_id), card_id, async |_, text| {
                *kept.lock().unwrap() += 1;
                Ok(comment(organization_id, card_id, text))
            })
            .await
            .unwrap_err();

        assert!(matches!(error, CoreError::Invalid(_)), "{error}");
        assert_eq!(*posted.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn a_failed_post_marks_nothing_sent() {
        let organization_id = OrganizationId::new();
        let card_id = CardId::new();
        let draft = note(organization_id, card_id, "user-1", DiffNoteStatus::Draft);
        let mut notes = on_card();
        notes.expect_drafts().returning(move |_, _, _| {
            let draft = draft.clone();
            Box::pin(async move { Ok(vec![draft]) })
        });
        notes.expect_mark_sent().never();
        let authorizer = allow();

        let error = DiffNoteService::new(notes, &authorizer)
            .send(human(organization_id), card_id, async |_, _| {
                Err(CoreError::Invalid(
                    "the comment exceeds 10000 characters".into(),
                ))
            })
            .await
            .unwrap_err();

        assert!(matches!(error, CoreError::Invalid(_)));
    }

    #[tokio::test]
    async fn a_denied_member_changes_nothing() {
        let mut authorizer = MockAuthorizer::new();
        authorizer.expect_evaluate().returning(|_| {
            Box::pin(async {
                Ok(Decision::Deny {
                    reason: "not on this card".into(),
                })
            })
        });
        let mut notes = on_card();
        notes.expect_insert().never();

        let error = DiffNoteService::new(notes, &authorizer)
            .create(human(OrganizationId::new()), CardId::new(), command())
            .await
            .unwrap_err();

        assert!(matches!(error, CoreError::Forbidden { .. }));
    }
}
