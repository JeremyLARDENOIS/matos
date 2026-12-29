#![allow(clippy::unwrap_used)]

use bytes::Bytes;
use chrono::{Duration, Utc};
use matos_common::{CardId, CoreError, OrganizationId};
use matos_core::{
    MatosUseCase,
    domain::{
        attachment::{
            Attachment, AttachmentId, MediaType, Upload, ports::AttachmentStore, store_key,
        },
        authorization::Subject,
        card::service::CreateTask,
        conversation::{Conversation, service::NewConversation, service::NewMessage},
    },
    infrastructure::{
        attachment::{AttachmentStorage, MemoryAttachmentStore},
        postgres,
    },
};
use sqlx::PgPool;
use uuid::Uuid;

const PDF: &[u8] = b"%PDF-1.7\nbody";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0000";

struct World {
    pool: PgPool,
    usecase: MatosUseCase,
    store: MemoryAttachmentStore,
    organization_id: OrganizationId,
}

async fn world() -> Option<World> {
    let url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => return None,
    };
    let pool = postgres::connect(&url, 3).await.unwrap();
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(id)
    .bind(format!("test-{}", id.simple()))
    .bind(format!("http://idp.test/realms/{id}"))
    .execute(&pool)
    .await
    .unwrap();
    let store = MemoryAttachmentStore::default();
    let usecase = MatosUseCase::with_test_policies(pool.clone())
        .with_attachments(AttachmentStorage::Memory(store.clone()), 100 * 1024 * 1024);
    Some(World {
        pool,
        usecase,
        store,
        organization_id: OrganizationId(id),
    })
}

fn human(organization_id: OrganizationId) -> Subject {
    Subject {
        id: "user-1".into(),
        organization_id,
        actor: None,
        is_admin: false,
    }
}

impl World {
    fn subject(&self) -> Subject {
        human(self.organization_id)
    }

    async fn card(&self) -> CardId {
        self.usecase
            .create_task(
                self.subject(),
                CreateTask {
                    title: "Task".into(),
                    description: String::new(),
                    priority: matos_core::domain::card::attributes::Priority::Normal,
                    client: None,
                    project: None,
                    assignee_agent: None,
                    parent: None,
                    repositories: vec![],
                    model: None,
                    attachment_ids: vec![],
                },
            )
            .await
            .unwrap()
            .id
    }

    async fn conversation(&self, files: Vec<AttachmentId>) -> Result<Conversation, CoreError> {
        self.usecase
            .create_conversation(
                self.subject(),
                NewConversation {
                    message: "Résume ce devis".into(),
                    attachment_ids: files,
                    ..NewConversation::default()
                },
            )
            .await
    }

    async fn upload(&self, name: &str, bytes: &'static [u8]) -> Attachment {
        self.usecase
            .upload_attachment(
                self.subject(),
                Upload {
                    name: name.into(),
                    bytes: Bytes::from_static(bytes),
                },
            )
            .await
            .unwrap()
    }

    async fn rows(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM card_attachments WHERE organization_id = $1")
            .bind(self.organization_id.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_pdf_and_a_png_are_stored_and_listed_by_the_comment_that_attaches_them() {
    let Some(world) = world().await else {
        return;
    };
    let card = world.card().await;
    let pdf = world.upload("spec.pdf", PDF).await;
    let png = world.upload("shot.png", PNG).await;
    assert_eq!(pdf.media_type, MediaType::Pdf);
    assert_eq!(png.media_type, MediaType::Png);
    assert_eq!(world.store.keys().len(), 2);
    assert_eq!(
        world.store.get(&pdf.storage_key).await.unwrap().as_ref(),
        PDF
    );
    assert_eq!(pdf.storage_key, store_key(world.organization_id, pdf.id));

    let (comment, attached) = world
        .usecase
        .comment_card_attached(
            world.subject(),
            card,
            "see files".into(),
            vec![pdf.id, png.id],
        )
        .await
        .unwrap();

    let mut names: Vec<_> = attached.iter().map(|a| a.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["shot.png", "spec.pdf"]);
    assert!(attached.iter().all(|a| a.comment_id == Some(comment.id)));
    let listed = world
        .usecase
        .card_attachments(world.subject(), card)
        .await
        .unwrap();
    assert_eq!(listed.len(), 2);
}

#[tokio::test]
async fn an_attachment_of_someone_else_or_already_attached_cannot_be_linked() {
    let Some(world) = world().await else {
        return;
    };
    let card = world.card().await;
    let file = world.upload("a.pdf", PDF).await;
    let other = Subject {
        id: "user-2".into(),
        ..world.subject()
    };
    let error = world
        .usecase
        .comment_card_attached(other, card, "x".into(), vec![file.id])
        .await
        .unwrap_err();
    assert!(matches!(error, CoreError::Invalid(_)), "{error:?}");

    world
        .usecase
        .comment_card_attached(world.subject(), card, "x".into(), vec![file.id])
        .await
        .unwrap();
    let again = world
        .usecase
        .comment_card_attached(world.subject(), card, "y".into(), vec![file.id])
        .await
        .unwrap_err();
    assert!(matches!(again, CoreError::Invalid(_)), "{again:?}");
}

#[tokio::test]
async fn deleting_a_card_removes_its_rows_and_its_bytes() {
    let Some(world) = world().await else {
        return;
    };
    let card = world.card().await;
    let file = world.upload("a.pdf", PDF).await;
    world
        .usecase
        .comment_card_attached(world.subject(), card, "x".into(), vec![file.id])
        .await
        .unwrap();
    assert_eq!(world.store.keys().len(), 1);

    world
        .usecase
        .delete_card(world.subject(), card)
        .await
        .unwrap();

    assert_eq!(world.rows().await, 0);
    assert!(world.store.keys().is_empty());
    let gone = world.usecase.card_attachments(world.subject(), card).await;
    assert!(matches!(gone, Err(CoreError::NotFound)));
}

#[tokio::test]
async fn when_the_store_fails_the_card_stays() {
    let Some(world) = world().await else {
        return;
    };
    let card = world.card().await;
    let file = world.upload("a.pdf", PDF).await;
    world
        .usecase
        .comment_card_attached(world.subject(), card, "x".into(), vec![file.id])
        .await
        .unwrap();
    world.store.fail_deletes(true);

    let error = world
        .usecase
        .delete_card(world.subject(), card)
        .await
        .unwrap_err();

    assert!(matches!(error, CoreError::Internal(_)), "{error:?}");
    assert_eq!(world.rows().await, 1);
    assert_eq!(world.store.keys().len(), 1);
    let card_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM cards WHERE id = $1")
        .bind(card.0)
        .fetch_one(&world.pool)
        .await
        .unwrap();
    assert_eq!(card_rows, 1);
}

#[tokio::test]
async fn the_sweep_removes_free_attachments_older_than_a_day_only() {
    let Some(world) = world().await else {
        return;
    };
    let old = world.upload("old.pdf", PDF).await;
    let fresh = world.upload("fresh.pdf", PDF).await;
    let card = world.card().await;
    let attached = world.upload("kept.pdf", PDF).await;
    world
        .usecase
        .comment_card_attached(world.subject(), card, "x".into(), vec![attached.id])
        .await
        .unwrap();
    sqlx::query("UPDATE card_attachments SET created_at = $2 WHERE id = ANY($1)")
        .bind([old.id.0, attached.id.0])
        .bind(Utc::now() - Duration::hours(25))
        .execute(&world.pool)
        .await
        .unwrap();

    let removed = world
        .usecase
        .sweep_free_attachments(Duration::hours(24))
        .await
        .unwrap();

    assert!(removed >= 1);
    let keys = world.store.keys();
    assert!(!keys.contains(&old.storage_key));
    assert!(keys.contains(&fresh.storage_key));
    assert!(keys.contains(&attached.storage_key));
    assert_eq!(world.rows().await, 2);
}

#[tokio::test]
async fn deleting_a_card_also_clears_its_runs_and_keeps_what_they_created() {
    let Some(world) = world().await else {
        return;
    };
    let card = world.card().await;
    let spawned = world.card().await;
    let run = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO runs (id, organization_id, initiated_by, status, pipeline, created_at, card_id, repository, base_branch)
         VALUES ($1, $2, 'user-1', 'succeeded', '{}', now(), $3, 'o/r', 'main')",
    )
    .bind(run)
    .bind(world.organization_id.0)
    .bind(card.0)
    .execute(&world.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO run_steps (id, run_id, organization_id, seq, kind, status, attempt, input_tokens, output_tokens, cost_micros, started_at)
         VALUES ($1, $2, $3, 1, 'execute', 'succeeded', 1, 0, 0, 0, now())",
    )
    .bind(Uuid::now_v7())
    .bind(run)
    .bind(world.organization_id.0)
    .execute(&world.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE cards SET created_by_run = $1 WHERE id = $2")
        .bind(run)
        .bind(spawned.0)
        .execute(&world.pool)
        .await
        .unwrap();

    world
        .usecase
        .delete_card(world.subject(), card)
        .await
        .unwrap();

    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM runs WHERE id = $1")
        .bind(run)
        .fetch_one(&world.pool)
        .await
        .unwrap();
    assert_eq!(runs, 0);
    let kept: Option<Option<Uuid>> =
        sqlx::query_scalar("SELECT created_by_run FROM cards WHERE id = $1")
            .bind(spawned.0)
            .fetch_optional(&world.pool)
            .await
            .unwrap();
    assert_eq!(kept, Some(None));
}

#[tokio::test]
async fn a_card_with_an_active_run_is_not_deleted() {
    let Some(world) = world().await else {
        return;
    };
    let card = world.card().await;
    sqlx::query(
        "INSERT INTO runs (id, organization_id, initiated_by, status, pipeline, created_at, card_id, repository, base_branch)
         VALUES ($1, $2, 'user-1', 'running', '{}', now(), $3, 'o/r', 'main')",
    )
    .bind(Uuid::now_v7())
    .bind(world.organization_id.0)
    .bind(card.0)
    .execute(&world.pool)
    .await
    .unwrap();

    let error = world
        .usecase
        .delete_card(world.subject(), card)
        .await
        .unwrap_err();

    assert!(matches!(error, CoreError::Conflict(_)), "{error:?}");
}

#[tokio::test]
async fn the_files_of_a_conversation_follow_its_messages() {
    let Some(world) = world().await else {
        return;
    };
    let devis = world.upload("devis.pdf", PDF).await;
    let contrat = world.upload("contrat.pdf", PDF).await;
    let conversation = world.conversation(vec![contrat.id]).await.unwrap();

    let started = world
        .usecase
        .start_conversation_turn(
            world.subject(),
            conversation.id,
            Some(NewMessage {
                text: "Et celui-ci".into(),
                attachment_ids: vec![devis.id],
            }),
        )
        .await
        .unwrap();

    let names: Vec<_> = started.documents.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["contrat.pdf", "devis.pdf"]);
    assert!(started.history[0].text.contains("n° 1 : contrat.pdf"));
    assert!(started.history[1].text.contains("n° 2 : devis.pdf"));
    let (_, messages, files) = world
        .usecase
        .get_conversation(world.subject(), conversation.id)
        .await
        .unwrap();
    assert_eq!(messages[0].content.text, "Résume ce devis");
    assert_eq!(files[0].message_id, Some(messages[0].id));
    assert_eq!(files[1].message_id, Some(messages[1].id));
}

#[tokio::test]
async fn a_file_of_a_conversation_is_kept_private_and_used_once() {
    let Some(world) = world().await else {
        return;
    };
    let card = world.card().await;
    let file = world.upload("devis.pdf", PDF).await;
    world.conversation(vec![file.id]).await.unwrap();
    sqlx::query("UPDATE card_attachments SET created_at = $2 WHERE id = $1")
        .bind(file.id.0)
        .bind(Utc::now() - Duration::hours(25))
        .execute(&world.pool)
        .await
        .unwrap();

    world
        .usecase
        .sweep_free_attachments(Duration::hours(24))
        .await
        .unwrap();
    let deleted = world
        .usecase
        .delete_attachment(world.subject(), file.id)
        .await;
    let on_a_card = world
        .usecase
        .comment_card_attached(world.subject(), card, "x".into(), vec![file.id])
        .await;
    let again = world.conversation(vec![file.id]).await;
    let stranger = world
        .usecase
        .read_attachment(
            Subject {
                id: "user-2".into(),
                ..world.subject()
            },
            file.id,
        )
        .await;
    let (_, bytes) = world
        .usecase
        .read_attachment(world.subject(), file.id)
        .await
        .unwrap();

    assert!(matches!(deleted, Err(CoreError::Conflict(_))));
    assert!(matches!(on_a_card, Err(CoreError::Invalid(_))));
    assert!(matches!(again, Err(CoreError::Invalid(_))));
    assert!(matches!(stranger, Err(CoreError::NotFound)));
    assert_eq!(bytes.as_ref(), PDF);
}

#[tokio::test]
async fn a_conversation_refuses_an_image_and_is_not_opened() {
    let Some(world) = world().await else {
        return;
    };
    let image = world.upload("a.png", PNG).await;

    let refused = world.conversation(vec![image.id]).await;

    assert!(matches!(refused, Err(CoreError::Invalid(_))));
    let opened = world
        .usecase
        .list_conversations(world.subject())
        .await
        .unwrap();
    assert!(opened.is_empty());
}
