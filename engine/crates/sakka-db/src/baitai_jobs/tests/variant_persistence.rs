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

#[tokio::test]
#[ignore = "Diagnostic for overlapping local video claims on one source"]
async fn diagnose_overlapping_local_video_claims() -> Result<()> {
    let pool = test_database().await;
    let filename = "C.mp4";
    source(&pool, filename).await;
    let media = crate::media::find(&pool, filename).await?.expect("source");
    let version = crate::media::versions::ensure(&pool, filename).await?;
    let admit_video = async |av1: bool| -> Result<(i64, String)> {
        let params = serde_json::to_string(&baitai_types::VideoParams {
            normalize: true,
            optimize: true,
            crf: 23,
            av1,
            max_height: 0,
        })?;
        let outcome = admit(
            &pool,
            Admission {
                authority: JobAuthority::System,
                presented: None,
                media_filename: filename,
                backend: &media.backend,
                kind: "video",
                quality: 0,
                params_json: Some(&params),
                expected_version: Some(&version),
                expected_source: Some(&media),
                retry_of: None,
                route: JobRoute::Local,
            },
        )
        .await?;
        let Admit::Admitted(id) = outcome else {
            panic!("video admission failed with {outcome:?}");
        };
        Ok((id, params))
    };

    let (a, recipe_a) = admit_video(true).await?;
    let (b, recipe_b) = admit_video(false).await?;
    assert_ne!(a, b);
    assert_ne!(recipe_a, recipe_b);

    let worker_a = make_token(&pool, "a").await;
    let worker_b = make_token(&pool, "b").await;
    let worker_c = make_token(&pool, "c").await;
    let kinds = [String::from("video")];
    let first = claim_next(&pool, worker_a, LEASE, &kinds)
        .await?
        .expect("first video claim");
    let second = claim_next(&pool, worker_b, LEASE, &kinds)
        .await?
        .expect("second video claim");
    assert_ne!(first.id, second.id, "second worker reclaimed the first job");
    let ids = (first.id, second.id);
    assert!(
        ids == (a, b) || ids == (b, a),
        "expected jobs {a} and {b}, got {ids:?}"
    );

    let first_at = first.claimed_at.expect("first claim time");
    let second_at = second.claimed_at.expect("second claim time");
    assert!(
        first_at >= second_at - LEASE,
        "first lease had expired by the second claim"
    );

    if let Some(third) = claim_next(&pool, worker_c, LEASE, &kinds).await? {
        let third_at = third.claimed_at.expect("third claim time");
        let previous_at = match third.id {
            id if id == first.id => first_at,
            id if id == second.id => second_at,
            id => panic!("third poll returned unexpected job {id}"),
        };
        if previous_at < third_at - LEASE {
            panic!(
                "third poll reclaimed job {} after its lease expired",
                third.id
            );
        }
        panic!("third worker reclaimed job {} with a fresh lease", third.id);
    }

    for (claim, worker) in [(&first, worker_a), (&second, worker_b)] {
        let recipe = if claim.id == a { &recipe_a } else { &recipe_b };
        let row = get(&pool, claim.id).await?.expect("claimed job");
        assert_eq!(row.media_filename, filename);
        assert_eq!(row.source_version.as_deref(), Some(version.as_str()));
        assert_eq!(row.params_json.as_deref(), Some(recipe.as_str()));
        assert_eq!(row.status, "processing");
        assert_eq!(row.claimed_by, Some(worker));
        assert_eq!(row.claimed_at, claim.claimed_at);
    }
    Ok(())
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
