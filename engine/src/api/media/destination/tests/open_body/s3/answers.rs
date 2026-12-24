//! The answer to a request for work on stored files arrives after the storage
//! itself has given up, which takes longer than other requests may take.

use super::*;
use crate::api::rbac_http_test::{grant_space_role, seed_space};

const NOT_TRIED: &str = "Not tried. The storage stopped answering.";

/// Send `request` to the running server while the storage never answers its
/// first request, which must be `first`. Returns the answer, which must come
/// after `limit` seconds.
async fn answer_after(
    limit: u64,
    first: &str,
    request: impl FnOnce(&str) -> Request<Body>,
) -> (StatusCode, serde_json::Value) {
    let (project, state, session, listener) = s3_fixture().await;
    let pool = &state.pool;
    let admin = sakka_db::users::find_by_username(pool, "storage-admin")
        .await
        .unwrap()
        .unwrap();
    seed_space(pool, project.path(), "news", "public").await;
    grant_space_role(pool, admin.id, "news", "author").await;
    for name in ["a.pdf", "b.pdf"] {
        add_row(&state, name, 1).await;
    }
    let mut request = request(&session);
    let path = format!("/api{}", request.uri());
    *request.uri_mut() = path.parse().unwrap();
    request.extensions_mut().insert(crate::api::local_peer());
    let (app, _) = running_server(&state, &session);

    tokio::time::pause();
    let sent = Instant::now();
    let answer = tokio::spawn(app.oneshot(request));
    let (mut silent, _) = working(listener.accept()).await.unwrap();
    let head = working(read_request(&mut silent)).await;
    assert!(head.starts_with(&format!("{first} ")), "{head}");
    tokio::time::sleep(Duration::from_secs(limit - 1)).await;
    assert!(!answer.is_finished(), "{path}");
    let answer = working(answer).await.unwrap().unwrap();
    assert!(sent.elapsed() >= Duration::from_secs(limit), "{path}");
    // The database needs a running clock, here and for the next fixture.
    tokio::time::resume();
    let (status, body) = read(answer).await;
    assert_nothing_locked(project.path(), &state).await;
    (status, serde_json::from_str(&body).expect(&body))
}

#[tokio::test]
async fn a_batch_answers_with_its_files_after_a_storage_stopped_answering() {
    let names = ["a.pdf", "b.pdf"];
    for (path, limit, first, body) in [
        (
            "/admin/media/migrate",
            65,
            "get /fixture/a.pdf",
            serde_json::json!({
                "source": "local", "destination": "archive", "filenames": names,
            }),
        ),
        (
            "/admin/media/bulk-move",
            65,
            "get /fixture/a.pdf",
            serde_json::json!({"filenames": names, "target_space": "news"}),
        ),
        (
            "/admin/media/bulk-delete",
            60,
            "delete /fixture/a.pdf",
            serde_json::json!({"filenames": names}),
        ),
    ] {
        let send = |session: &str| post_request(path, Some(session), body);
        let (status, answer) = answer_after(limit, first, send).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{answer}");
        let failed = answer["failed"].as_array().expect(path);
        let failed_names: Vec<_> = failed.iter().map(|file| &file["filename"]).collect();
        assert_eq!(failed_names, names, "{path}");
        assert_ne!(failed[0]["error"], NOT_TRIED, "{path}");
        assert_eq!(failed[1]["error"], NOT_TRIED, "{path}");
    }
}

#[tokio::test]
async fn work_on_one_file_answers_after_its_storage_stopped_answering() {
    let moved = |session: &str| {
        let body = serde_json::json!({"from": "a.pdf", "to": "c.pdf"});
        post_request("/admin/media/move", Some(session), body)
    };
    let (status, answer) = answer_after(65, "get /fixture/a.pdf", moved).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{answer}");

    let deleted = |session: &str| {
        Request::delete("/media/a.pdf")
            .header("cookie", format!("sakka_session={session}"))
            .body(Body::empty())
            .unwrap()
    };
    let (status, answer) = answer_after(60, "delete /fixture/a.pdf", deleted).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{answer}");
}
