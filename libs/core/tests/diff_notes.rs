#![allow(clippy::unwrap_used)]

use matos_common::{CardId, CoreError, OrganizationId, RunId};
use matos_core::{
    MatosUseCase,
    domain::{
        authorization::Subject,
        card::{Card, service::CreateCard},
        diff_note::{
            DiffNoteStatus, Side,
            service::{CreateDiffNote, EditDiffNote},
        },
    },
    infrastructure::postgres,
};
use sqlx::PgPool;
use uuid::Uuid;

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

async fn setup() -> Option<(PgPool, MatosUseCase)> {
    let pool = postgres::connect(&database_url()?, 3).await.unwrap();
    let usecase = MatosUseCase::with_test_policies(pool.clone());
    Some((pool, usecase))
}

async fn organization(pool: &PgPool) -> OrganizationId {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(id)
    .bind(format!("test-{}", id.simple()))
    .bind(format!("http://idp.test/realms/{id}"))
    .execute(pool)
    .await
    .unwrap();
    OrganizationId(id)
}

fn member(organization_id: OrganizationId, id: &str) -> Subject {
    Subject {
        id: id.into(),
        organization_id,
        actor: None,
        is_admin: false,
    }
}

async fn card(usecase: &MatosUseCase, organization_id: OrganizationId) -> Card {
    usecase
        .create_card(
            member(organization_id, "claire"),
            CreateCard {
                title: "Refactorer le parseur".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
}

async fn run_on(pool: &PgPool, organization_id: OrganizationId, card_id: CardId) -> RunId {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO runs (id, organization_id, card_id, initiated_by, status, pipeline, created_at)
         VALUES ($1, $2, $3, 'claire', 'succeeded', '{agent_task}', now())",
    )
    .bind(id)
    .bind(organization_id.0)
    .bind(card_id.0)
    .execute(pool)
    .await
    .unwrap();
    RunId(id)
}

fn note(run_id: Option<RunId>, path: &str, start: i32, end: i32, body: &str) -> CreateDiffNote {
    CreateDiffNote {
        run_id,
        step_id: Some(1),
        repository: None,
        path: path.into(),
        start_line: start,
        end_line: end,
        side: "new".into(),
        body: body.into(),
    }
}

#[tokio::test]
async fn drafts_round_trip_and_are_sent_as_one_comment() {
    let Some((pool, usecase)) = setup().await else {
        return;
    };
    let org = organization(&pool).await;
    let card = card(&usecase, org).await;
    let run_id = run_on(&pool, org, card.id).await;
    let claire = member(org, "claire");

    let first = usecase
        .create_diff_note(
            claire.clone(),
            card.id,
            note(Some(run_id), "src/parse.rs", 10, 12, "Extrais une fonction"),
        )
        .await
        .unwrap();
    let second = usecase
        .create_diff_note(
            claire.clone(),
            card.id,
            note(Some(run_id), "README.md", 3, 3, "Typo"),
        )
        .await
        .unwrap();
    usecase
        .create_diff_note(
            member(org, "bruno"),
            card.id,
            note(None, "src/lib.rs", 1, 1, "Brouillon de Bruno"),
        )
        .await
        .unwrap();

    let edited = usecase
        .edit_diff_note(
            claire.clone(),
            card.id,
            second.id,
            EditDiffNote {
                body: Some("Corrige la typo".into()),
                end_line: Some(4),
                ..EditDiffNote::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(edited.anchor.lines.end(), 4);

    let listed = usecase
        .list_diff_notes(claire.clone(), card.id, None)
        .await
        .unwrap();
    assert_eq!(
        listed.iter().map(|note| note.id).collect::<Vec<_>>(),
        [first.id, second.id]
    );
    assert_eq!(listed[0].anchor.run_id, Some(run_id));
    assert_eq!(listed[0].anchor.side, Side::New);
    assert_eq!(listed[1].body.as_str(), "Corrige la typo");

    let (comment, sent) = usecase
        .send_diff_notes(claire.clone(), card.id)
        .await
        .unwrap();

    assert_eq!(sent.len(), 2);
    assert!(
        comment
            .body
            .contains("`src/parse.rs` lignes 10-12 (côté nouveau)\n> Extrais une fonction")
    );
    assert!(
        comment
            .body
            .contains("`README.md` lignes 3-4 (côté nouveau)\n> Corrige la typo")
    );
    let stored: Vec<(String, bool)> = sqlx::query_as(
        "SELECT status, sent_at IS NOT NULL FROM diff_notes WHERE card_id = $1 AND author_subject = 'claire' ORDER BY created_at",
    )
    .bind(card.id.0)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(stored, [("sent".into(), true), ("sent".into(), true)]);
    let comments: i64 =
        sqlx::query_scalar("SELECT count(*) FROM card_comments WHERE card_id = $1 AND body = $2")
            .bind(card.id.0)
            .bind(&comment.body)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(comments, 1);

    let again = usecase
        .send_diff_notes(claire.clone(), card.id)
        .await
        .unwrap_err();
    assert!(matches!(again, CoreError::Invalid(_)), "{again}");

    let bruno_sees = usecase
        .list_diff_notes(member(org, "bruno"), card.id, Some(DiffNoteStatus::Sent))
        .await
        .unwrap();
    assert_eq!(bruno_sees.len(), 2);
    let resolved = usecase
        .edit_diff_note(
            member(org, "bruno"),
            card.id,
            first.id,
            EditDiffNote {
                status: Some(DiffNoteStatus::Resolved),
                ..EditDiffNote::default()
            },
        )
        .await
        .unwrap();
    assert!(resolved.resolved_at.is_some());
    let open = usecase
        .list_diff_notes(claire, card.id, Some(DiffNoteStatus::Sent))
        .await
        .unwrap();
    assert_eq!(
        open.iter().map(|note| note.id).collect::<Vec<_>>(),
        [second.id]
    );
}

#[tokio::test]
async fn a_draft_belongs_to_its_author_and_an_agent_writes_none() {
    let Some((pool, usecase)) = setup().await else {
        return;
    };
    let org = organization(&pool).await;
    let card = card(&usecase, org).await;
    let draft = usecase
        .create_diff_note(
            member(org, "claire"),
            card.id,
            note(None, "a.rs", 1, 2, "Non"),
        )
        .await
        .unwrap();

    let error = usecase
        .delete_diff_note(member(org, "bruno"), card.id, draft.id)
        .await
        .unwrap_err();
    assert!(matches!(error, CoreError::Forbidden { .. }), "{error}");

    let error = usecase
        .create_diff_note(
            Subject {
                actor: Some("matos-agent-writer".into()),
                ..member(org, "claire")
            },
            card.id,
            note(None, "a.rs", 1, 1, "Agent"),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, CoreError::Forbidden { .. }), "{error}");

    usecase
        .delete_diff_note(member(org, "claire"), card.id, draft.id)
        .await
        .unwrap();
    assert!(
        usecase
            .list_diff_notes(member(org, "claire"), card.id, None)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_note_stays_inside_its_organization_and_card() {
    let Some((pool, usecase)) = setup().await else {
        return;
    };
    let org = organization(&pool).await;
    let other_org = organization(&pool).await;
    let card = card(&usecase, org).await;
    let other_card = self::card(&usecase, org).await;
    let foreign_run = run_on(&pool, org, other_card.id).await;

    let error = usecase
        .create_diff_note(
            member(other_org, "claire"),
            card.id,
            note(None, "a.rs", 1, 1, "x"),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, CoreError::NotFound), "{error}");

    let error = usecase
        .create_diff_note(
            member(org, "claire"),
            card.id,
            note(Some(foreign_run), "a.rs", 1, 1, "x"),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, CoreError::Invalid(_)), "{error}");

    let draft = usecase
        .create_diff_note(
            member(org, "claire"),
            card.id,
            note(None, "a.rs", 1, 1, "x"),
        )
        .await
        .unwrap();
    let error = usecase
        .delete_diff_note(member(org, "claire"), other_card.id, draft.id)
        .await
        .unwrap_err();
    assert!(matches!(error, CoreError::NotFound), "{error}");
}
