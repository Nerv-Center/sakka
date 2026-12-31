//! A move holds its files, not the accounts they belong to.

use super::unchanged::Setup;
use crate::api::rbac_http_test::{create_test_user, post_request};
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use sakka_db::test_support::HANG_LIMIT;
use tower::ServiceExt;

/// The files have their new names on disk by the time the owner is deleted, so
/// the media table has to follow.
#[tokio::test]
async fn a_bulk_move_is_recorded_after_the_owner_of_a_file_is_deleted() {
    let setup = Setup::new().await;
    for name in ["a.mov", "b.mov"] {
        setup.add(name).await;
    }
    let pool = &setup.state.pool;
    let (owner, _) = create_test_user(pool, "file-owner", sakka_db::users::Role::User).await;
    sqlx::query(sakka_db::sq(
        "UPDATE media SET uploaded_by = $1 WHERE filename = 'a.mov'",
    ))
    .bind(owner)
    .execute(pool)
    .await
    .unwrap();

    let (started, resume) = crate::api::auth::credential_race_tests::install(
        "media-bulk-move-metadata",
        "mutation-operator",
    );
    let body = serde_json::json!({"filenames": ["a.mov", "b.mov"], "target_space": "news"});
    let request = post_request("/admin/media/bulk-move", Some(&setup.session), body);
    let moving = tokio::spawn(crate::api::router(setup.state.clone()).oneshot(request));
    tokio::time::timeout(HANG_LIMIT, started)
        .await
        .expect("the move reaches its record")
        .unwrap();
    let delete = Request::delete(format!("/admin/users/{owner}"))
        .header("cookie", format!("sakka_session={}", setup.session))
        .body(Body::empty())
        .unwrap();
    let deleted = tokio::time::timeout(
        HANG_LIMIT,
        crate::api::router(setup.state.clone()).oneshot(delete),
    )
    .await
    .expect("the deletion ends")
    .unwrap();
    assert!(deleted.status().is_success(), "{}", deleted.status());
    resume.send(()).unwrap();

    let response = tokio::time::timeout(HANG_LIMIT, moving)
        .await
        .expect("the move ends")
        .unwrap()
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let answer = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let answer: serde_json::Value = serde_json::from_slice(&answer).unwrap();
    assert_eq!(answer.get("db_sync_error"), None, "{answer}");
    assert_eq!(answer["moved"].as_array().unwrap().len(), 2, "{answer}");
    for name in ["news/a.mov", "news/b.mov"] {
        let row = sakka_db::media::find(pool, name).await.unwrap();
        assert_eq!(row.map(|row| row.uploaded_by), Some(None), "{name}");
    }
}
