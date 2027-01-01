//! Real HTTP file writes must follow the outcome of their authorized SQL commit.

use super::endpoint_tests::operator;
use crate::mutation_store::test_support::fail_file_commits;
use axum::http::StatusCode;
use tower::ServiceExt;

#[tokio::test]
async fn theme_assignment_waits_for_recovered_source_validation() {
    let (tmp, state, id, session) = operator().await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "news", "public").await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, id, "news", "admin").await;
    let (started, resume) = crate::api::auth::credential_race_tests::install(
        "theme-assignment-capture",
        &state.project_dir.to_string_lossy(),
    );
    let request = crate::api::rbac_http_test::put_request(
        "/theme-assignments",
        Some(&session),
        serde_json::json!({"scope":"space.news","theme_slug":"owned"}),
    );
    let mut saving = tokio::spawn(crate::api::router(state.clone()).oneshot(request));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    let gate = crate::mutation_store::recovery::acquire(tmp.path(), &state.pool)
        .await
        .unwrap();
    resume.send(()).unwrap();
    let premature = tokio::time::timeout(std::time::Duration::from_millis(150), &mut saving).await;
    drop(gate);
    let response = match premature {
        Ok(result) => {
            assert_eq!(result.unwrap().unwrap().status(), StatusCode::OK);
            panic!("theme assignment validated uncommitted source");
        }
        Err(_) => saving.await.unwrap().unwrap(),
    };
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn source_admission_refreshes_a_role_changed_by_another_server() {
    let (tmp, state, id, session) = operator().await;
    let router = crate::api::router(state.clone());
    assert_eq!(
        router
            .clone()
            .oneshot(crate::api::rbac_http_test::get_request(
                "/admin/users",
                Some(&session)
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let (started, resume) = crate::api::auth::credential_race_tests::install(
        "http-source-admission",
        &state.project_dir.to_string_lossy(),
    );
    let reading = tokio::spawn(router.oneshot(crate::api::rbac_http_test::get_request(
        "/admin/users",
        Some(&session),
    )));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    let gate = crate::mutation_store::recovery::acquire(tmp.path(), &state.pool)
        .await
        .unwrap();
    // Another process shares SQL and the OS gate, but has its own session cache.
    sqlx::query(sakka_db::sq("UPDATE users SET role='user' WHERE id=$1"))
        .bind(id)
        .execute(&state.pool)
        .await
        .unwrap();
    drop(gate);
    resume.send(()).unwrap();
    assert_eq!(
        reading.await.unwrap().unwrap().status(),
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn saved_font_list_excludes_the_next_writers_files() {
    use sakka_db::test_support::HANG_LIMIT;
    use tokio::time::timeout;

    let (tmp, state, _, session) = operator().await;
    let (captured, resume) = crate::api::auth::credential_race_tests::install(
        "font-response-capture",
        &state.project_dir.to_string_lossy(),
    );
    let mut body = b"--font-boundary\r\nContent-Disposition: form-data; name=\"file\"; filename=\"test.woff2\"\r\nContent-Type: font/woff2\r\n\r\n".to_vec();
    body.extend_from_slice(include_bytes!(
        "../../../scaffold/themes/vanilla-base/static/fonts/PlayfairDisplay-Regular.woff2"
    ));
    body.extend_from_slice(b"\r\n--font-boundary--\r\n");
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/themes/owned/fonts")
        .header("cookie", format!("sakka_session={session}"))
        .header(
            "content-type",
            "multipart/form-data; boundary=font-boundary",
        )
        .body(axum::body::Body::from(body))
        .unwrap();
    let mut upload = tokio::spawn(crate::api::router(state.clone()).oneshot(request));
    timeout(HANG_LIMIT, captured).await.unwrap().unwrap();
    let gate = timeout(
        HANG_LIMIT,
        crate::mutation_store::recovery::acquire(tmp.path(), &state.pool),
    )
    .await
    .expect("font response should have released the project")
    .unwrap();
    std::fs::write(
        tmp.path().join("themes/owned/static/fonts/later.woff2"),
        include_bytes!(
            "../../../scaffold/themes/vanilla-base/static/fonts/PlayfairDisplay-Bold.woff2"
        ),
    )
    .unwrap();

    resume.send(()).unwrap();
    let response = match timeout(HANG_LIMIT, &mut upload).await {
        Ok(result) => result.unwrap().unwrap(),
        Err(_) => {
            drop(gate);
            if timeout(HANG_LIMIT, &mut upload).await.is_err() {
                upload.abort();
                let _ = upload.await;
            }
            panic!("the saved font response waited behind the next writer");
        }
    };
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = timeout(
        HANG_LIMIT,
        axum::body::to_bytes(response.into_body(), 64 * 1024),
    )
    .await
    .expect("the response body waited behind the next writer")
    .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let filenames: Vec<_> = body
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|family| family["files"].as_array().unwrap())
        .map(|file| file["filename"].as_str().unwrap())
        .collect();
    assert_eq!(filenames, ["test.woff2"]);
    drop(gate);
}

#[tokio::test]
async fn source_read_rechecks_credentials_after_waiting_for_admission() {
    let (tmp, state, _, session) = operator().await;
    std::fs::write(
        tmp.path().join("themes/owned/static/original.css"),
        b"private source",
    )
    .unwrap();
    let gate = crate::mutation_store::recovery::acquire(tmp.path(), &state.pool)
        .await
        .unwrap();
    let (started, resume) = crate::api::auth::credential_race_tests::install(
        "http-source-admission",
        &state.project_dir.to_string_lossy(),
    );
    let request = axum::http::Request::builder()
        .uri("/themes/owned/files/static/original.css")
        .header("cookie", format!("sakka_session={session}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let reading = tokio::spawn(crate::api::router(state.clone()).oneshot(request));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    drop(gate);
    let logout = axum::http::Request::builder()
        .method("POST")
        .uri("/auth/logout")
        .header("cookie", format!("sakka_session={session}"))
        .body(axum::body::Body::empty())
        .unwrap();
    assert_eq!(
        crate::api::router(state)
            .oneshot(logout)
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    resume.send(()).unwrap();
    assert_eq!(
        reading.await.unwrap().unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn theme_file_failed_commit_restores_original_content() {
    let (tmp, state, _, session) = operator().await;
    let path = tmp.path().join("themes/owned/static/original.css");
    std::fs::write(&path, b"before").unwrap();
    fail_file_commits(&state.pool).await;
    let request = crate::api::rbac_http_test::put_request(
        "/themes/owned/files/static/original.css",
        Some(&session),
        serde_json::json!({"content": "after"}),
    );
    let response = crate::api::router(state).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(std::fs::read(path).unwrap(), b"before");
}

#[tokio::test]
async fn http_logout_waits_for_failed_commit_restoration() {
    let (tmp, state, _, session) = operator().await;
    let path = tmp.path().join("themes/owned/static/original.css");
    std::fs::write(&path, b"before").unwrap();
    fail_file_commits(&state.pool).await;
    let key = tmp
        .path()
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("filesystem-recovery", &key);
    let request = crate::api::rbac_http_test::put_request(
        "/themes/owned/files/static/original.css",
        Some(&session),
        serde_json::json!({"content": "after"}),
    );
    let writing = tokio::spawn(crate::api::router(state.clone()).oneshot(request));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"after",
        "restoration has not run"
    );
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/auth/logout")
        .header("cookie", format!("sakka_session={session}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let mut logout = tokio::spawn(crate::api::router(state).oneshot(request));
    let early = tokio::time::timeout(std::time::Duration::from_millis(200), &mut logout).await;
    let overtook_recovery = early.is_ok();
    resume.send(()).unwrap();
    assert_eq!(
        writing.await.unwrap().unwrap().status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    let response = match early {
        Ok(result) => result.unwrap().unwrap(),
        Err(_) => logout.await.unwrap().unwrap(),
    };
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(std::fs::read(path).unwrap(), b"before");
    assert!(
        !overtook_recovery,
        "logout completed after SQL released its locks but before source restoration"
    );
}

#[tokio::test]
async fn http_source_read_waits_for_failed_commit_restoration() {
    let (tmp, state, _, session) = operator().await;
    std::fs::write(
        tmp.path().join("themes/owned/static/original.css"),
        b"before",
    )
    .unwrap();
    fail_file_commits(&state.pool).await;
    let key = tmp
        .path()
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("filesystem-recovery", &key);
    let request = crate::api::rbac_http_test::put_request(
        "/themes/owned/files/static/original.css",
        Some(&session),
        serde_json::json!({"content": "after"}),
    );
    let writing = tokio::spawn(crate::api::router(state.clone()).oneshot(request));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    let request = axum::http::Request::builder()
        .uri("/themes/owned/files/static/original.css")
        .header("cookie", format!("sakka_session={session}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let mut reading = tokio::spawn(crate::api::router(state).oneshot(request));
    let early = tokio::time::timeout(std::time::Duration::from_millis(200), &mut reading).await;
    let overtook_recovery = early.is_ok();
    resume.send(()).unwrap();
    assert_eq!(
        writing.await.unwrap().unwrap().status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    let response = match early {
        Ok(result) => result.unwrap().unwrap(),
        Err(_) => reading.await.unwrap().unwrap(),
    };
    assert!(
        !overtook_recovery,
        "source GET exposed uncommitted files during recovery"
    );
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["content"], "before");
}
