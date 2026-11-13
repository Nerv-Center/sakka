use super::*;
use crate::post_documents::{self, CreateDocumentRequest};
use crate::test_support::{cleanup, pool};
use sakka_content::content::{source_envelope::SourceEnvelope, table_sources::*};
use std::collections::BTreeSet;
const RAW: &str = "---\r\ntitle = \"A\" # keep\r\ndate = \"2026-10-27\"\r\ndraft = true\r\npublish_at = \"2030-01-01T12:00:00Z\"\r\nvisibility = \"unlisted\"\r\ncustom = 7\r\n---\r\nBody A\r\n";
async fn fixture() -> (
    Pool,
    crate::test_support::TestWriter,
    post_documents::PostDocumentState,
) {
    let p = pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&p)
        .await
        .unwrap();
    let a = crate::test_support::writer(
        &p,
        crate::users::create(&p, "author", "test", crate::users::Role::User)
            .await
            .unwrap(),
    )
    .await;
    crate::permissions::set(&p, a.user_id, "news", "author")
        .await
        .unwrap();
    let mut d = SourceEnvelope::parse(RAW.into()).unwrap().draft();
    let csv = canonicalize_rows(&[vec!["001 A".into()]]).unwrap();
    d.table_sources = vec![TableBindingV1 {
        version: 1,
        id: uuid::Uuid::new_v4().to_string(),
        connection_id: uuid::Uuid::new_v4().to_string(),
        connection_revision: "1".into(),
        resolution: BindingResolution::Unresolved,
        snapshot: TableSnapshotV1 {
            id: uuid::Uuid::new_v4().to_string(),
            csv_utf8: csv.csv_utf8,
            sha256: csv.sha256,
            fetched_at: "2026-10-27T00:00:00Z".into(),
        },
    }];
    let first = post_documents::create_document(&p, a.grant(), request(d, "article"))
        .await
        .unwrap();
    (p, a, first)
}
fn request(
    document: sakka_content::content::source_envelope::DocumentDraft,
    slug: &str,
) -> CreateDocumentRequest {
    CreateDocumentRequest {
        mode: crate::post_documents::SaveMode {
            kind: crate::post_documents::SaveKind::Explicit,
            edit_session: None,
        },
        space: "news".into(),
        category: "articles".into(),
        slug: Some(slug.into()),
        title_slug: None,
        draft_session_id: uuid::Uuid::new_v4().to_string(),
        request_id: uuid::Uuid::new_v4().to_string(),
        document,
    }
}
async fn save_b(
    p: &Pool,
    a: &crate::test_support::TestWriter,
    first: &post_documents::PostDocumentState,
) -> post_documents::PostDocumentState {
    let mut d = first.document.clone();
    d.metadata.title = "SECRET B".into();
    d.metadata.visibility = "private".into();
    d.body = "SECRET BODY B".into();
    let csv = canonicalize_rows(&[vec!["SECRET CSV B".into()]]).unwrap();
    d.table_sources[0].snapshot = TableSnapshotV1 {
        id: uuid::Uuid::new_v4().to_string(),
        csv_utf8: csv.csv_utf8,
        sha256: csv.sha256,
        fetched_at: "2026-10-27T01:00:00Z".into(),
    };
    post_documents::save_document(p, a.grant(), &first.post_id, &first.draft_revision, d, None)
        .await
        .unwrap()
}
async fn receipt(p: &Pool, generation: &str, overlay: &PublishedInputOverlay) {
    let mut tx = crate::begin_write(p).await.unwrap();
    crate::post_exports::record_in(
        &mut tx,
        generation,
        overlay,
        &overlay
            .posts
            .iter()
            .map(|i| i.post_id.clone())
            .collect::<BTreeSet<_>>(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}
#[tokio::test]
async fn post_publications_capture_a_ignores_b_before_and_after_admission() {
    for before in [false, true] {
        let (p, a, first) = fixture().await;
        if before {
            save_b(&p, &a, &first).await;
        }
        let id = uuid::Uuid::new_v4().to_string();
        let op = enqueue_post(&p, a.grant(), &first.post_id, "1", &id)
            .await
            .unwrap();
        if !before {
            save_b(&p, &a, &first).await;
        }
        let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
        assert_eq!(input.envelope.draft().metadata.title, "A");
        assert!(!input.envelope.draft().metadata.draft);
        assert_eq!(input.envelope.draft().metadata.publish_at, None);
        assert_eq!(input.envelope.draft().metadata.visibility, "unlisted");
        assert_eq!(input.envelope.draft().body, first.document.body);
        assert_eq!(
            input.envelope.draft().table_sources,
            first.document.table_sources
        );
        assert!(input.envelope.raw().contains("custom = 7\r\n"));
        assert!(input.envelope.raw().contains("# keep"));
        assert!(!op.snapshot_json.contains("SECRET"));
        assert_eq!(
            enqueue_post(&p, a.grant(), &first.post_id, "1", &id)
                .await
                .unwrap()
                .snapshot_json,
            op.snapshot_json
        );
        assert!(
            list_published_inputs(&p, None)
                .await
                .unwrap()
                .posts
                .is_empty()
        );
        assert_eq!(
            list_published_inputs(&p, Some(&input)).await.unwrap().posts,
            vec![input]
        );
        cleanup(p).await;
    }
}
#[tokio::test]
async fn post_publications_unpublished_head_suppresses_files_but_has_no_public_input() {
    let (p, _, first) = fixture().await;
    let overlay = list_published_inputs(&p, None).await.unwrap();
    assert!(overlay.posts.is_empty());
    assert!(overlay.suppressed.contains(&first.location));
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM posts WHERE draft=FALSE")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(count, 0);
    cleanup(p).await;
}
#[tokio::test]
async fn post_publications_promote_only_after_export_finalization_and_replay_exact_a() {
    let (p, a, first) = fixture().await;
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    let second = save_b(&p, &a, &first).await;
    crate::publications::start(&p, &op.id, "generation-a")
        .await
        .unwrap();
    assert!(crate::publications::succeed(&p, &op.id).await.is_err());
    assert_eq!(
        post_documents::get_document(&p, &a.reader(), &first.post_id)
            .await
            .unwrap()
            .published_revision,
        None
    );
    let overlay = list_published_inputs(&p, Some(&input)).await.unwrap();
    receipt(&p, "generation-a", &overlay).await;
    assert!(crate::publications::succeed(&p, &op.id).await.is_err());
    crate::post_exports::finish(&p, "generation-a")
        .await
        .unwrap();
    crate::publications::succeed(&p, &op.id).await.unwrap();
    crate::publications::succeed(&p, &op.id).await.unwrap();
    assert_eq!(
        crate::posts::find_title(&p, "news", "articles", "article")
            .await
            .unwrap()
            .as_deref(),
        Some("A")
    );
    let current = post_documents::get_document(&p, &a.reader(), &first.post_id)
        .await
        .unwrap();
    assert_eq!(current.draft_revision, second.draft_revision);
    assert_eq!(current.published_revision, Some("1".into()));
    assert_eq!(
        list_published_inputs(&p, None).await.unwrap().posts,
        vec![input]
    );
    assert!(
        crate::post_exports::get(&p, "generation-a")
            .await
            .unwrap()
            .unwrap()
            .finalized
    );
    cleanup(p).await;
}
#[tokio::test]
async fn post_publications_pending_route_survives_private_move_and_failed_work_releases_it() {
    let (p, a, first) = fixture().await;
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    post_documents::move_document(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        PostLocation {
            slug: "moved".into(),
            ..first.location.clone()
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        post_documents::create_document(&p, a.grant(), request(first.document.clone(), "article"))
            .await,
        Err(DocumentError::AddressInUse)
    ));
    crate::publications::terminal(&p, &op.id, "failed", "Build failed")
        .await
        .unwrap();
    post_documents::create_document(&p, a.grant(), request(first.document, "article"))
        .await
        .unwrap();
    cleanup(p).await;
}
#[tokio::test]
async fn post_publications_fresh_roles_owner_and_request_scope_are_required() {
    let (p, a, first) = fixture().await;
    let other = crate::test_support::writer(
        &p,
        crate::users::create(&p, "other", "test", crate::users::Role::User)
            .await
            .unwrap(),
    )
    .await;
    crate::permissions::set(&p, other.user_id, "news", "space-admin")
        .await
        .unwrap();
    assert!(matches!(
        enqueue_post(
            &p,
            other.grant(),
            &first.post_id,
            "1",
            &uuid::Uuid::new_v4().to_string()
        )
        .await,
        Err(DocumentError::Denied)
    ));
    let req = uuid::Uuid::new_v4().to_string();
    enqueue_post(&p, a.grant(), &first.post_id, "1", &req)
        .await
        .unwrap();
    assert!(matches!(
        enqueue_post(&p, a.grant(), &first.post_id, "2", &req).await,
        Err(DocumentError::Conflict)
    ));
    crate::permissions::delete(&p, a.user_id, "news")
        .await
        .unwrap();
    assert!(matches!(
        enqueue_post(&p, a.grant(), &first.post_id, "1", &req).await,
        Err(DocumentError::Denied)
    ));
    cleanup(p).await;
}
/// Retire a post with no captured removal, to test what retirement alone changes.
async fn retire_public_post(pool: &Pool, post: &str) -> Result<(), DocumentError> {
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    sqlx::query(sq("INSERT INTO post_public_retirements(post_id,retired_at) VALUES($1,$2) ON CONFLICT(post_id) DO NOTHING")).bind(post).bind(chrono::Utc::now().timestamp_millis()).execute(&mut **tx).await?;
    reconcile_routes(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}
#[tokio::test]
async fn post_publications_legacy_baseline_and_retirement_never_reopen_mutable_source() {
    let (p, a, first) = fixture().await;
    sqlx::query("UPDATE users SET role='admin'")
        .execute(&p)
        .await
        .unwrap();
    let location = PostLocation {
        slug: "legacy".into(),
        ..first.location
    };
    let raw = RAW
        .replace("draft = true\r\n", "")
        .replace("publish_at = \"2030-01-01T12:00:00Z\"\r\n", "");
    let post_id =
        crate::test_support::insert_baseline_head(&p, &location, &raw, None, a.user_id).await;
    let adopted = crate::post_documents::get_document(&p, &a.reader(), &post_id)
        .await
        .unwrap();
    let changed = raw.replace("Body A", "External B");
    assert_ne!(changed, raw);
    let overlay = list_published_inputs(&p, None).await.unwrap();
    assert_eq!(overlay.posts[0].envelope.raw(), raw);
    post_documents::tombstone_document(&p, a.grant(), &adopted.post_id, "1")
        .await
        .unwrap();
    assert!(
        post_documents::create_document(&p, a.grant(), request(first.document.clone(), "legacy"))
            .await
            .is_err()
    );
    retire_public_post(&p, &adopted.post_id).await.unwrap();
    assert!(
        list_published_inputs(&p, None)
            .await
            .unwrap()
            .posts
            .is_empty()
    );
    post_documents::create_document(&p, a.grant(), request(first.document, "legacy"))
        .await
        .unwrap();
    cleanup(p).await;
}

#[tokio::test]
async fn post_publications_old_route_requires_both_export_cleanup_and_exact_promotion() {
    let (p, a, first) = fixture().await;
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    crate::publications::start(&p, &op.id, "g1").await.unwrap();
    receipt(
        &p,
        "g1",
        &list_published_inputs(&p, Some(&input)).await.unwrap(),
    )
    .await;
    crate::post_exports::finish(&p, "g1").await.unwrap();
    crate::publications::succeed(&p, &op.id).await.unwrap();
    let moved = post_documents::move_document(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        PostLocation {
            slug: "moved".into(),
            ..first.location.clone()
        },
    )
    .await
    .unwrap();
    let op2 = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &moved.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input2: PublishedPostInput = serde_json::from_str(&op2.snapshot_json).unwrap();
    crate::publications::start(&p, &op2.id, "g2").await.unwrap();
    receipt(
        &p,
        "g2",
        &list_published_inputs(&p, Some(&input2)).await.unwrap(),
    )
    .await;
    assert!(
        post_documents::create_document(&p, a.grant(), request(first.document.clone(), "article"))
            .await
            .is_err()
    );
    crate::post_exports::finish(&p, "g2").await.unwrap();
    assert!(
        post_documents::create_document(&p, a.grant(), request(first.document.clone(), "article"))
            .await
            .is_err()
    );
    crate::publications::succeed(&p, &op2.id).await.unwrap();
    post_documents::create_document(&p, a.grant(), request(first.document, "article"))
        .await
        .unwrap();
    // Operation retention never owns the sole copy of the published source.
    sqlx::query("DELETE FROM publication_operations WHERE status='succeeded'")
        .execute(&p)
        .await
        .unwrap();
    let overlay = list_published_inputs(&p, None).await.unwrap();
    assert_eq!(overlay.posts, vec![input2]);
    cleanup(p).await;
}
#[tokio::test]
async fn post_publications_unfinished_export_claim_requires_explicit_inactive_abandon() {
    let (p, a, first) = fixture().await;
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    post_documents::move_document(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        PostLocation {
            slug: "moved".into(),
            ..first.location.clone()
        },
    )
    .await
    .unwrap();
    crate::publications::start(&p, &op.id, "failed-generation")
        .await
        .unwrap();
    receipt(
        &p,
        "failed-generation",
        &list_published_inputs(&p, Some(&input)).await.unwrap(),
    )
    .await;
    crate::publications::terminal(&p, &op.id, "failed", "Build failed")
        .await
        .unwrap();
    assert!(
        post_documents::create_document(&p, a.grant(), request(first.document.clone(), "article"))
            .await
            .is_err()
    );
    crate::post_exports::abandon(&p, "failed-generation")
        .await
        .unwrap();
    post_documents::create_document(&p, a.grant(), request(first.document, "article"))
        .await
        .unwrap();
    assert!(
        list_published_inputs(&p, None)
            .await
            .unwrap()
            .posts
            .is_empty()
    );
    cleanup(p).await;
}
#[tokio::test]
async fn post_publications_route_creation_and_retained_publish_cannot_race() {
    let (p, a, first) = fixture().await;
    post_documents::move_document(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        PostLocation {
            slug: "moved".into(),
            ..first.location.clone()
        },
    )
    .await
    .unwrap();
    let req = uuid::Uuid::new_v4().to_string();
    let (other, publish) = tokio::join!(
        post_documents::create_document(&p, a.grant(), request(first.document.clone(), "article")),
        enqueue_post(&p, a.grant(), &first.post_id, "1", &req)
    );
    assert_ne!(other.is_ok(), publish.is_ok());
    cleanup(p).await;
}
#[tokio::test]
async fn post_publications_operation_input_is_immutable_and_private_visibility_is_preserved() {
    let (p, a, first) = fixture().await;
    let second = save_b(&p, &a, &first).await;
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &second.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    assert_eq!(input.envelope.draft().metadata.visibility, "private");
    assert_eq!(input.envelope.draft().body, second.document.body);
    assert!(
        sqlx::query(
            "UPDATE publication_operations SET snapshot_json='changed' WHERE resource_kind='post'"
        )
        .execute(&p)
        .await
        .is_err()
    );
    match crate::publications::input(&p, &op).await.unwrap() {
        crate::publications::Input::Post(captured) => assert_eq!(captured, input),
        _ => panic!("Wrong immutable input kind"),
    };
    cleanup(p).await;
}

#[tokio::test]
async fn post_publications_after_activation_storage_failure_stays_reconcilable() {
    let (p, a, first) = fixture().await;
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    crate::publications::start(&p, &op.id, "activated")
        .await
        .unwrap();
    receipt(
        &p,
        "activated",
        &list_published_inputs(&p, Some(&input)).await.unwrap(),
    )
    .await;
    crate::post_exports::finish(&p, "activated").await.unwrap();
    crate::test_support::reject_write(&p, "post_document_heads", "UPDATE").await;
    assert!(crate::publications::succeed(&p, &op.id).await.is_err());
    assert_eq!(
        post_documents::get_document(&p, &a.reader(), &first.post_id)
            .await
            .unwrap()
            .published_revision,
        None
    );
    assert_eq!(
        crate::publications::get(&p, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "building"
    );
    assert!(
        crate::publications::terminal(&p, &op.id, "failed", "Storage failed")
            .await
            .is_err()
    );
    assert!(
        crate::post_exports::get(&p, "activated")
            .await
            .unwrap()
            .unwrap()
            .finalized
    );
    #[cfg(feature = "sqlite")]
    sqlx::query("DROP TRIGGER reject_post_document_heads_UPDATE")
        .execute(&p)
        .await
        .unwrap();
    #[cfg(feature = "postgres")]
    sqlx::query("DROP TRIGGER reject_post_document_heads_UPDATE ON post_document_heads")
        .execute(&p)
        .await
        .unwrap();
    crate::publications::succeed(&p, &op.id).await.unwrap();
    assert_eq!(
        list_published_inputs(&p, None).await.unwrap().posts,
        vec![input]
    );
    cleanup(p).await;
}

#[tokio::test]
async fn post_publications_global_queue_capacity_rolls_back_new_resource_and_route() {
    let (p, a, first) = fixture().await;
    for n in 0..64i64 {
        sqlx::query(crate::sq("INSERT INTO publication_operations(id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) VALUES($1,$2,'page',$3,0,'{}','queued',0,0)")).bind(uuid::Uuid::new_v4().to_string()).bind(uuid::Uuid::new_v4().to_string()).bind(n).execute(&p).await.unwrap();
    }
    assert!(matches!(
        enqueue_post(
            &p,
            a.grant(),
            &first.post_id,
            "1",
            &uuid::Uuid::new_v4().to_string()
        )
        .await,
        Err(DocumentError::Conflict)
    ));
    let resources: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_publication_resources")
        .fetch_one(&p)
        .await
        .unwrap();
    let claims: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_route_reservations")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(resources, 0);
    assert_eq!(claims, 0);
    cleanup(p).await;
}

#[path = "revision_tests.rs"]
mod revision_tests;

mod removal_tests;
mod unpublish_tests;

pub(crate) mod public_output_tests;

#[tokio::test]
async fn non_blog_space_answers_denied_from_publication() {
    let (p, a, first) = fixture().await;
    sqlx::query("UPDATE spaces SET space_type='wiki' WHERE slug='news'")
        .execute(&p)
        .await
        .unwrap();
    assert!(matches!(
        enqueue_post(
            &p,
            a.grant(),
            &first.post_id,
            "1",
            &uuid::Uuid::new_v4().to_string()
        )
        .await,
        Err(DocumentError::Denied)
    ));
    cleanup(p).await;
}
