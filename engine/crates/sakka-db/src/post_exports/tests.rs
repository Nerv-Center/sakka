use super::*;
use crate::post_documents::{self, CreateDocumentRequest};
use crate::test_support::{cleanup, pool};
use sakka_content::content::source_envelope::SourceEnvelope;
async fn fixture() -> (Pool, crate::test_support::TestWriter, String) {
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
    let d = SourceEnvelope::parse("---\ntitle = \"Public\"\ndate = \"2026-10-27\"\n---\nA".into())
        .unwrap()
        .draft();
    let first = post_documents::create_document(
        &p,
        a.grant(),
        CreateDocumentRequest {
            mode: crate::post_documents::SaveMode {
                kind: crate::post_documents::SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            space: "news".into(),
            category: "articles".into(),
            slug: Some("post".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: d,
        },
    )
    .await
    .unwrap();
    (p, a, first.post_id)
}
async fn capture(p: &Pool, generation: &str, overlay: &PublishedInputOverlay) {
    let mut tx = crate::begin_write(p).await.unwrap();
    record_in(
        &mut tx,
        generation,
        overlay,
        &overlay.posts.iter().map(|i| i.post_id.clone()).collect(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}
#[tokio::test]
async fn post_exports_receipts_are_exact_idempotent_and_retain_unfinished_work() {
    let (p, a, post) = fixture().await;
    let op = crate::publications::posts::enqueue_post(
        &p,
        a.grant(),
        &post,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input = serde_json::from_str(&op.snapshot_json).unwrap();
    let overlay = crate::publications::posts::list_published_inputs(&p, Some(&input))
        .await
        .unwrap();
    capture(&p, "g1", &overlay).await;
    capture(&p, "g1", &overlay).await;
    capture(&p, "unfinished", &overlay).await;
    finish(&p, "g1").await.unwrap();
    retain_active(&p, Some("g1")).await.unwrap();
    assert!(get(&p, "g1").await.unwrap().unwrap().finalized);
    assert!(!get(&p, "unfinished").await.unwrap().unwrap().finalized);
    abandon(&p, "unfinished").await.unwrap();
    assert!(get(&p, "unfinished").await.unwrap().is_none());
    assert!(abandon(&p, "g1").await.is_err());
    cleanup(p).await;
}
#[tokio::test]
async fn post_exports_old_finish_replay_cannot_roll_active_generation_back() {
    let (p, a, post) = fixture().await;
    let op = crate::publications::posts::enqueue_post(
        &p,
        a.grant(),
        &post,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input = serde_json::from_str(&op.snapshot_json).unwrap();
    let overlay = crate::publications::posts::list_published_inputs(&p, Some(&input))
        .await
        .unwrap();
    capture(&p, "g1", &overlay).await;
    finish(&p, "g1").await.unwrap();
    capture(&p, "g2", &overlay).await;
    finish(&p, "g2").await.unwrap();
    finish(&p, "g1").await.unwrap();
    let active: Option<String> =
        sqlx::query_scalar("SELECT active_generation FROM post_export_state WHERE id=1")
            .fetch_one(&p)
            .await
            .unwrap();
    assert_eq!(active, Some("g2".into()));
    retain_active(&p, Some("g2")).await.unwrap();
    assert!(get(&p, "g1").await.unwrap().is_none());
    cleanup(p).await;
}

#[tokio::test]
async fn post_exports_site_above_64_mib_records_each_valid_source() {
    use sakka_content::content::published_inputs::{PostLocation, PublishedPostInput};
    let (p, _, post) = fixture().await;
    let mut overlay = PublishedInputOverlay::default();
    // Seventeen individually valid documents exceed the former site-wide cap.
    // No filesystem scratch or compiler processes are used by this regression.
    for index in 0..17 {
        let post_id = if index == 0 {
            post.clone()
        } else {
            uuid::Uuid::new_v4().to_string()
        };
        let location = PostLocation {
            space: "news".into(),
            category: "articles".into(),
            slug: format!("large-{index}"),
        };
        let envelope = SourceEnvelope::parse(format!(
            "---\ntitle='Large'\ndate='2026-10-27'\n---\n{}",
            "x".repeat(4 * 1024 * 1024)
        ))
        .unwrap();
        overlay.suppressed.insert(location.clone());
        overlay
            .posts
            .push(PublishedPostInput::new(post_id, "1".into(), location, envelope).unwrap());
    }
    let mut tx = crate::begin_write(&p).await.unwrap();
    record_in(&mut tx, "large-generation", &overlay, &BTreeSet::new())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let json: String = sqlx::query_scalar(sq(
        "SELECT receipt_json FROM post_export_generations WHERE generation=$1",
    ))
    .bind("large-generation")
    .fetch_one(&p)
    .await
    .unwrap();
    assert!(json.len() < 128 * 1024);
    assert!(!json.contains("xxxx"));
    let mut tx = crate::begin_write(&p).await.unwrap();
    record_in(&mut tx, "large-generation", &overlay, &BTreeSet::new())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        get(&p, "large-generation").await.unwrap().unwrap().overlay,
        overlay
    );
    abandon(&p, "large-generation").await.unwrap();
    cleanup(p).await;
}

#[tokio::test]
async fn post_exports_legacy_receipt_remains_exact_and_replayable() {
    let (p, a, post) = fixture().await;
    let op = crate::publications::posts::enqueue_post(
        &p,
        a.grant(),
        &post,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input = serde_json::from_str(&op.snapshot_json).unwrap();
    let overlay = crate::publications::posts::list_published_inputs(&p, Some(&input))
        .await
        .unwrap();
    let ids = overlay.posts.iter().map(|p| p.post_id.clone()).collect();
    let legacy = PostExportReceipt {
        overlay: overlay.clone(),
        exported_post_ids: ids,
        finalized: false,
    };
    sqlx::query(sq(
        "INSERT INTO post_export_generations(generation,receipt_json) VALUES($1,$2)",
    ))
    .bind("legacy")
    .bind(serde_json::to_string(&legacy).unwrap())
    .execute(&p)
    .await
    .unwrap();
    assert_eq!(get(&p, "legacy").await.unwrap().unwrap(), legacy);
    capture(&p, "legacy", &overlay).await;
    finish(&p, "legacy").await.unwrap();
    assert!(get(&p, "legacy").await.unwrap().unwrap().finalized);
    cleanup(p).await;
}

#[tokio::test]
async fn post_exports_row_corruption_and_different_replay_fail_closed() {
    let (p, a, post) = fixture().await;
    let op = crate::publications::posts::enqueue_post(
        &p,
        a.grant(),
        &post,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input = serde_json::from_str(&op.snapshot_json).unwrap();
    let overlay = crate::publications::posts::list_published_inputs(&p, Some(&input))
        .await
        .unwrap();
    capture(&p, "pinned", &overlay).await;
    let mut changed = overlay.clone();
    changed.posts[0].revision = "2".into();
    let ids = changed.posts.iter().map(|p| p.post_id.clone()).collect();
    let mut tx = crate::begin_write(&p).await.unwrap();
    assert!(record_in(&mut tx, "pinned", &changed, &ids).await.is_err());
    drop(tx);
    sqlx::query(sq(
        "UPDATE post_export_inputs SET input_json=$1 WHERE generation=$2",
    ))
    .bind(serde_json::to_string(&changed.posts[0]).unwrap())
    .bind("pinned")
    .execute(&p)
    .await
    .unwrap();
    assert!(get(&p, "pinned").await.is_err());
    assert!(finish(&p, "pinned").await.is_err());
    let mut tx = crate::begin_write(&p).await.unwrap();
    assert!(record_in(&mut tx, "pinned", &overlay, &ids).await.is_err());
    drop(tx);
    abandon(&p, "pinned").await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_export_inputs")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(count, 0);
    cleanup(p).await;
}

#[tokio::test]
async fn post_exports_missing_or_extra_rows_fail_closed() {
    let (p, a, post) = fixture().await;
    let op = crate::publications::posts::enqueue_post(
        &p,
        a.grant(),
        &post,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input = serde_json::from_str(&op.snapshot_json).unwrap();
    let overlay = crate::publications::posts::list_published_inputs(&p, Some(&input))
        .await
        .unwrap();
    capture(&p, "missing", &overlay).await;
    sqlx::query(sq("DELETE FROM post_export_inputs WHERE generation=$1"))
        .bind("missing")
        .execute(&p)
        .await
        .unwrap();
    assert!(get(&p, "missing").await.is_err());
    assert!(finish(&p, "missing").await.is_err());
    abandon(&p, "missing").await.unwrap();
    capture(&p, "extra", &overlay).await;
    sqlx::query(sq(
        "INSERT INTO post_export_inputs(generation,post_id,input_json) VALUES($1,$2,$3)",
    ))
    .bind("extra")
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(serde_json::to_string(&overlay.posts[0]).unwrap())
    .execute(&p)
    .await
    .unwrap();
    assert!(get(&p, "extra").await.is_err());
    assert!(finish(&p, "extra").await.is_err());
    abandon(&p, "extra").await.unwrap();
    cleanup(p).await;
}

#[tokio::test]
async fn post_exports_recognize_exact_active_and_pending_source_only() {
    let (p, a, post) = fixture().await;
    let op = crate::publications::posts::enqueue_post(
        &p,
        a.grant(),
        &post,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input = serde_json::from_str(&op.snapshot_json).unwrap();
    let overlay = crate::publications::posts::list_published_inputs(&p, Some(&input))
        .await
        .unwrap();
    capture(&p, "pending", &overlay).await;
    let mut conn = p.acquire().await.unwrap();
    assert!(
        contains_source_in(&mut conn, &post, overlay.posts[0].envelope.raw())
            .await
            .unwrap()
    );
    assert!(
        !contains_source_in(&mut conn, &post, "external edit")
            .await
            .unwrap()
    );
    assert!(
        !contains_source_in(
            &mut conn,
            &uuid::Uuid::new_v4().to_string(),
            overlay.posts[0].envelope.raw()
        )
        .await
        .unwrap()
    );
    drop(conn);
    finish(&p, "pending").await.unwrap();
    let mut conn = p.acquire().await.unwrap();
    assert!(
        contains_source_in(&mut conn, &post, overlay.posts[0].envelope.raw())
            .await
            .unwrap()
    );
    drop(conn);
    cleanup(p).await;
}

#[tokio::test]
async fn post_exports_oversized_row_is_rejected_before_json_decode() {
    let (p, a, post) = fixture().await;
    let op = crate::publications::posts::enqueue_post(
        &p,
        a.grant(),
        &post,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input = serde_json::from_str(&op.snapshot_json).unwrap();
    let overlay = crate::publications::posts::list_published_inputs(&p, Some(&input))
        .await
        .unwrap();
    capture(&p, "oversized", &overlay).await;
    // Invalid stored data is generated inside this isolated database. Its 50 MiB
    // exceeds every encoding of a valid 8 MiB source without a Rust-side buffer.
    #[cfg(feature = "sqlite")]
    let sql = "UPDATE post_export_inputs SET input_json=CAST(zeroblob(52428800) AS TEXT) WHERE generation=$1";
    #[cfg(feature = "postgres")]
    let sql = "UPDATE post_export_inputs SET input_json=repeat('x',52428800) WHERE generation=$1";
    sqlx::query(sq(sql))
        .bind("oversized")
        .execute(&p)
        .await
        .unwrap();
    let error = get(&p, "oversized").await.unwrap_err();
    assert!(error.to_string().contains("document limits"), "{error:#}");
    abandon(&p, "oversized").await.unwrap();
    cleanup(p).await;
}
