use chrono::{DateTime, Utc};
use matos_common::{CardId, CoreError, OrganizationId, RunId};
use matos_macros::repository;
use uuid::Uuid;

use crate::{
    domain::{
        diff_note::{
            Anchor, DiffNote, DiffNoteId, DiffNoteStatus, LineRange, NoteBody, NotePath, Side,
            ports::DiffNoteRepository,
        },
        execution::RepositoryRef,
    },
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

const LIST_LIMIT: i64 = 500;

#[repository(domain = DiffNote, backend = Postgres)]
pub struct PgDiffNoteRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgDiffNoteRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

struct DiffNoteRow {
    id: Uuid,
    organization_id: Uuid,
    card_id: Uuid,
    run_id: Option<Uuid>,
    step_id: Option<i32>,
    repository: Option<String>,
    path: String,
    start_line: i32,
    end_line: i32,
    side: String,
    body: String,
    status: String,
    author_subject: String,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    sent_at: Option<DateTime<Utc>>,
    resolved_at: Option<DateTime<Utc>>,
}

impl TryFrom<DiffNoteRow> for DiffNote {
    type Error = CoreError;

    fn try_from(row: DiffNoteRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: DiffNoteId(row.id),
            organization_id: OrganizationId(row.organization_id),
            card_id: CardId(row.card_id),
            anchor: Anchor {
                run_id: row.run_id.map(RunId),
                step_id: row.step_id,
                repository: row.repository.map(RepositoryRef::try_from).transpose()?,
                path: NotePath::try_from(row.path)?,
                lines: LineRange::new(row.start_line, row.end_line)?,
                side: Side::try_from(row.side.as_str())?,
            },
            body: NoteBody::try_from(row.body)?,
            status: DiffNoteStatus::try_from(row.status.as_str())?,
            author_subject: row.author_subject,
            created_at: row.created_at,
            updated_at: row.updated_at,
            sent_at: row.sent_at,
            resolved_at: row.resolved_at,
        })
    }
}

impl DiffNoteRepository for PgDiffNoteRepository<'_> {
    async fn card_exists(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM cards WHERE organization_id = $1 AND id = $2) AS "found!""#,
            organization_id.0,
            card_id.0,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn run_of_card(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        run_id: RunId,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"
            SELECT EXISTS (
                SELECT 1 FROM runs WHERE organization_id = $1 AND card_id = $2 AND id = $3
            ) AS "found!"
            "#,
            organization_id.0,
            card_id.0,
            run_id.0,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn insert(&mut self, note: &DiffNote) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO diff_notes (
                id, organization_id, card_id, run_id, step_id, repository, path, start_line,
                end_line, side, body, status, author_subject, created_at, updated_at, sent_at,
                resolved_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)
            "#,
            note.id.0,
            note.organization_id.0,
            note.card_id.0,
            note.anchor.run_id.map(|id| id.0),
            note.anchor.step_id,
            note.anchor.repository.as_ref().map(ToString::to_string),
            note.anchor.path.as_str(),
            note.anchor.lines.start(),
            note.anchor.lines.end(),
            note.anchor.side.as_str(),
            note.body.as_str(),
            note.status.as_str(),
            note.author_subject,
            note.created_at,
            note.updated_at,
            note.sent_at,
            note.resolved_at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn update(&mut self, note: &DiffNote) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let updated = sqlx::query!(
            r#"
            UPDATE diff_notes
            SET body = $3, start_line = $4, end_line = $5, status = $6, updated_at = $7,
                sent_at = $8, resolved_at = $9
            WHERE organization_id = $1 AND id = $2
            "#,
            note.organization_id.0,
            note.id.0,
            note.body.as_str(),
            note.anchor.lines.start(),
            note.anchor.lines.end(),
            note.status.as_str(),
            note.updated_at,
            note.sent_at,
            note.resolved_at,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        if updated.rows_affected() == 0 {
            return Err(CoreError::NotFound);
        }
        Ok(())
    }

    async fn delete(
        &mut self,
        organization_id: OrganizationId,
        id: DiffNoteId,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let deleted = sqlx::query!(
            "DELETE FROM diff_notes WHERE organization_id = $1 AND id = $2",
            organization_id.0,
            id.0,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        if deleted.rows_affected() == 0 {
            return Err(CoreError::NotFound);
        }
        Ok(())
    }

    async fn find(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        id: DiffNoteId,
    ) -> Result<Option<DiffNote>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            DiffNoteRow,
            r#"
            SELECT id, organization_id, card_id, run_id, step_id, repository, path, start_line,
                   end_line, side, body, status, author_subject, created_at, updated_at, sent_at,
                   resolved_at
            FROM diff_notes
            WHERE organization_id = $1 AND card_id = $2 AND id = $3
            FOR UPDATE
            "#,
            organization_id.0,
            card_id.0,
            id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(DiffNote::try_from)
        .transpose()
    }

    async fn list(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        status: Option<DiffNoteStatus>,
        viewer: &str,
    ) -> Result<Vec<DiffNote>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            DiffNoteRow,
            r#"
            SELECT id, organization_id, card_id, run_id, step_id, repository, path, start_line,
                   end_line, side, body, status, author_subject, created_at, updated_at, sent_at,
                   resolved_at
            FROM diff_notes
            WHERE organization_id = $1 AND card_id = $2
              AND ($3::text IS NULL OR status = $3)
              AND (status <> 'draft' OR author_subject = $4)
            ORDER BY created_at, id
            LIMIT $5
            "#,
            organization_id.0,
            card_id.0,
            status.map(DiffNoteStatus::as_str),
            viewer,
            LIST_LIMIT,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(DiffNote::try_from)
        .collect()
    }

    async fn drafts(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        author: &str,
    ) -> Result<Vec<DiffNote>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            DiffNoteRow,
            r#"
            SELECT id, organization_id, card_id, run_id, step_id, repository, path, start_line,
                   end_line, side, body, status, author_subject, created_at, updated_at, sent_at,
                   resolved_at
            FROM diff_notes
            WHERE organization_id = $1 AND card_id = $2 AND author_subject = $3
              AND status = 'draft'
            ORDER BY created_at, id
            FOR UPDATE
            "#,
            organization_id.0,
            card_id.0,
            author,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(DiffNote::try_from)
        .collect()
    }

    async fn mark_sent(
        &mut self,
        organization_id: OrganizationId,
        ids: &[DiffNoteId],
        at: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let ids: Vec<Uuid> = ids.iter().map(|id| id.0).collect();
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE diff_notes
            SET status = 'sent', sent_at = $3, updated_at = $3
            WHERE organization_id = $1 AND id = ANY($2) AND status = 'draft'
            "#,
            organization_id.0,
            &ids,
            at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }
}
