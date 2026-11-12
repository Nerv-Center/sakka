//! Durable video selection across completion ordering, source changes and upgrades.
use super::*;

async fn source(pool: &Pool, filename: &str) {
    crate::media::upsert(
        pool,
        &crate::media::MediaRow {
            filename: filename.into(),
            content_type: "video/mp4".into(),
            size: 1,
            sha256: "a".repeat(64),
            uploaded_at: 1,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
}

async fn processing_video(pool: &Pool, filename: &str, av1: bool, created_at: i64) -> i64 {
    crate::media::versions::ensure(pool, filename)
        .await
        .unwrap();
    let params = serde_json::json!({"av1":av1}).to_string();
    let id = enqueue(pool, filename, None, "local", "video", 80, Some(&params))
        .await
        .unwrap();
    sqlx::query(crate::sq(
        "UPDATE baitai_jobs SET status='processing',created_at=$1 WHERE id=$2",
    ))
    .bind(created_at)
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn older_late_completion_cannot_replace_newer_selection() {
    let pool = test_database().await;
    source(&pool, "clip.mp4").await;
    let newer = processing_video(&pool, "clip.mp4", false, 200).await;
    let older = processing_video(&pool, "clip.mp4", true, 100).await;
    mark_done(&pool, newer).await.unwrap();
    mark_done(&pool, older).await.unwrap();
    assert_eq!(
        video_variant_manifest(&pool).await.unwrap().get("clip.mp4"),
        Some(&false)
    );
    let tied = processing_video(&pool, "clip.mp4", true, 200).await;
    mark_done(&pool, tied).await.unwrap();
    assert_eq!(
        video_variant_manifest(&pool).await.unwrap().get("clip.mp4"),
        Some(&true)
    );
}

#[tokio::test]
async fn replacement_and_deletion_do_not_reuse_old_video_selection() {
    let pool = test_database().await;
    source(&pool, "clip.mp4").await;
    let first = processing_video(&pool, "clip.mp4", true, 200).await;
    let stale = processing_video(&pool, "clip.mp4", true, 300).await;
    mark_done(&pool, first).await.unwrap();
    sqlx::query(crate::sq(
        "UPDATE media_versions SET version=$1 WHERE filename=$2",
    ))
    .bind("replacement-revision")
    .bind("clip.mp4")
    .execute(&pool)
    .await
    .unwrap();
    assert!(video_variant_manifest(&pool).await.unwrap().is_empty());
    mark_done(&pool, stale).await.unwrap();
    assert!(video_variant_manifest(&pool).await.unwrap().is_empty());
    let fresh = processing_video(&pool, "clip.mp4", false, 100).await;
    mark_done(&pool, fresh).await.unwrap();
    assert_eq!(
        video_variant_manifest(&pool).await.unwrap().get("clip.mp4"),
        Some(&false)
    );
    let deleted = processing_video(&pool, "clip.mp4", true, 400).await;
    sqlx::query("DELETE FROM media WHERE filename='clip.mp4'")
        .execute(&pool)
        .await
        .unwrap();
    mark_done(&pool, deleted).await.unwrap();
    assert!(video_variant_manifest(&pool).await.unwrap().is_empty());
    let records: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM automatic_video_variants")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        records, 0,
        "deleted sources leave no durable selection records"
    );
}

#[tokio::test]
async fn backend_change_requires_selection_from_the_current_backend() {
    let pool = test_database().await;
    source(&pool, "clip.mp4").await;
    let first = processing_video(&pool, "clip.mp4", true, 100).await;
    mark_done(&pool, first).await.unwrap();
    sqlx::query("UPDATE media SET backend='remote' WHERE filename='clip.mp4'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(video_variant_manifest(&pool).await.unwrap().is_empty());
    let params = r#"{"av1":false}"#;
    let id = enqueue(&pool, "clip.mp4", None, "remote", "video", 80, Some(params))
        .await
        .unwrap();
    sqlx::query(crate::sq(
        "UPDATE baitai_jobs SET status='processing' WHERE id=$1",
    ))
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    mark_done(&pool, id).await.unwrap();
    assert_eq!(
        video_variant_manifest(&pool).await.unwrap().get("clip.mp4"),
        Some(&false)
    );
}

#[tokio::test]
async fn failed_selection_write_does_not_commit_job_completion() {
    let pool = test_database().await;
    source(&pool, "clip.mp4").await;
    let id = processing_video(&pool, "clip.mp4", true, 100).await;
    crate::test_support::reject_write(&pool, "automatic_video_variants", "INSERT").await;
    assert!(mark_done(&pool, id).await.is_err());
    assert_eq!(get(&pool, id).await.unwrap().unwrap().status, "processing");
    assert!(video_variant_manifest(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn upgrade_preserves_automatic_selection_after_job_history_disappears() {
    let pool = crate::test_support::pool_at_version(117).await;
    for name in [
        "modern.mp4",
        "legacy.mov",
        "malformed.mov",
        "other-backend.mov",
    ] {
        source(&pool, name).await;
    }
    let existing = crate::media::versions::ensure(&pool, "modern.mp4")
        .await
        .unwrap();
    let rows = [
        (
            "modern.mp4",
            "local",
            "video",
            "done",
            Some(r#"{"av1":true}"#),
            10_i64,
        ),
        (
            "modern.mp4",
            "local",
            "video",
            "done",
            Some(r#"{"av1":false,"_encoding":null}"#),
            20,
        ),
        (
            "modern.mp4",
            "local",
            "video",
            "pending",
            Some(r#"{"av1":false}"#),
            30,
        ),
        ("modern.mp4", "local", "avif", "done", None, 40),
        ("legacy.mov", "local", "video", "done", None, 10),
        ("malformed.mov", "local", "video", "done", Some("{"), 10),
        (
            "other-backend.mov",
            "remote",
            "video",
            "done",
            Some(r#"{"av1":true}"#),
            10,
        ),
        (
            "missing.mov",
            "local",
            "video",
            "done",
            Some(r#"{"av1":true}"#),
            10,
        ),
    ];
    for (filename, backend, kind, status, params, created_at) in rows {
        sqlx::query(crate::sq(
            "INSERT INTO baitai_jobs
            (media_filename,backend,kind,quality,params_json,status,progress,attempts,created_at)
            VALUES($1,$2,$3,80,$4,$5,100,1,$6)",
        ))
        .bind(filename)
        .bind(backend)
        .bind(kind)
        .bind(params)
        .bind(status)
        .bind(created_at)
        .execute(&pool)
        .await
        .unwrap();
    }
    crate::test_support::finish_migrations(&pool).await;
    assert_eq!(
        crate::media::versions::get(&pool, "modern.mp4")
            .await
            .unwrap(),
        Some(existing)
    );
    assert!(
        crate::media::versions::get(&pool, "legacy.mov")
            .await
            .unwrap()
            .is_some()
    );
    let manifest = video_variant_manifest(&pool).await.unwrap();
    assert_eq!(manifest.len(), 3, "{manifest:?}");
    assert_eq!(manifest.get("modern.mp4"), Some(&true));
    assert_eq!(manifest.get("legacy.mov"), Some(&false));
    assert_eq!(manifest.get("malformed.mov"), Some(&false));
    sqlx::query("DELETE FROM baitai_jobs")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(video_variant_manifest(&pool).await.unwrap(), manifest);
}
