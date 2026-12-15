//! A cancelled investigation must keep live post capture behind source admission.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn investigation_creation_waits_for_failed_commit_restoration() {
    let f = Fixture::new().await;
    let (_, _, prepared) = f
        .send(
            Some(&f.token),
            "POST",
            "/admin/investigations/prepare",
            serde_json::json!({"url":"/blogs/vault/general/secret/"}),
        )
        .await;
    let prepared: serde_json::Value = serde_json::from_slice(&prepared).unwrap();
    crate::mutation_store::test_support::fail_file_commits(&f.state.pool).await;
    let source = f.state.project_dir.join("content/vault/general/secret.typ");
    let original = std::fs::read(&source).unwrap();
    let changed = [original.as_slice(), b"\nAborted investigation source\n"].concat();
    let (restoring, resume) = crate::api::auth::credential_race_tests::install(
        "filesystem-recovery",
        &f.state
            .project_dir
            .canonicalize()
            .unwrap()
            .to_string_lossy(),
    );
    let project = f.state.project_dir.clone();
    let pool = f.state.pool.clone();
    let failed = tokio::spawn(crate::mutation_store::operation::run(
        project,
        pool.clone(),
        move |operation| async move {
            let mut tx = pool.begin().await.unwrap();
            let receipt = sakka_db::filesystem_mutations::record(&mut tx, operation.id())
                .await
                .unwrap();
            operation.enlist(receipt).await?;
            operation.write(&source, &changed).await?;
            operation.finish(tx.commit().await).await
        },
    ));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, restoring)
        .await
        .unwrap()
        .unwrap();
    let expires_at = prepared["expires_at"].as_i64().unwrap() - DEADLINE_MARGIN;
    let body = serde_json::json!({"url":prepared["canonical_reference"],
        "reason":"Report 817: inspect the restored private post", "expires_at":expires_at});
    let request = Request::builder()
        .method("POST")
        .uri("/admin/investigations")
        .header("cookie", format!("sakka_session={}", f.token))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let mut create = tokio::spawn(crate::api::router(f.state.clone()).oneshot(request));
    let early = tokio::time::timeout(std::time::Duration::from_millis(150), &mut create).await;
    resume.send(()).unwrap();
    assert!(failed.await.unwrap().is_err());
    let (response, overtook) = match early {
        Ok(response) => (response.unwrap().unwrap(), true),
        Err(_) => (create.await.unwrap().unwrap(), false),
    };
    assert!(
        !overtook,
        "investigation creation captured uncommitted post bytes"
    );
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let grant: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let (status, _, body) = f
        .send(
            Some(&f.token),
            "GET",
            &format!(
                "/admin/investigations/{}/content",
                grant["id"].as_str().unwrap()
            ),
            serde_json::json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert!(!String::from_utf8_lossy(&body).contains("Aborted investigation source"));
    assert_eq!(
        std::fs::read(f.state.project_dir.join("content/vault/general/secret.typ")).unwrap(),
        original
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelled_investigation_capture_retains_source_admission() {
    let f = Fixture::new().await;
    let (started, resume) = crate::api::auth::credential_race_tests::install(
        "investigation-source-capture",
        &f.state.project_dir.to_string_lossy(),
    );
    let body = serde_json::json!({
        "url":"/blogs/vault/general/secret/",
        "reason":"Report 817: inspect the reported private post",
        "expires_at":sakka_content::dates::now_seconds()+3600-DEADLINE_MARGIN,
    });
    let request = Request::builder()
        .method("POST")
        .uri("/admin/investigations")
        .header("cookie", format!("sakka_session={}", f.token))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let task = tokio::spawn(crate::api::router(f.state.clone()).oneshot(request));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    task.abort();
    let _ = task.await;
    let writer = crate::project_lock::open(&f.state.project_dir).unwrap();
    let overtook = fs2::FileExt::try_lock_exclusive(&writer).is_ok();
    resume.send(()).unwrap();
    if !overtook {
        tokio::time::timeout(
            sakka_db::test_support::HANG_LIMIT,
            tokio::task::spawn_blocking(move || {
                fs2::FileExt::lock_exclusive(&writer).unwrap();
            }),
        )
        .await
        .unwrap()
        .unwrap();
    }
    assert!(
        !overtook,
        "source writer overtook the detached investigation capture"
    );
}
