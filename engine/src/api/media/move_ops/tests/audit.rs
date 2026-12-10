//! A move is recorded as `media.move` on the new name, with the old name in
//! its detail; a delete is still recorded as `media.delete`.

use crate::api::mutation::endpoint_tests::operator;
use crate::api::rbac_http_test::post_request;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use sakka_db::audit::actions::{MEDIA_DELETE, MEDIA_MOVE};
use tower::ServiceExt;

/// `(action, user_id, detail)` of every audit row about one media file.
async fn audit_rows(
    pool: &sakka_db::Pool,
    filename: &str,
) -> Vec<(String, Option<i64>, Option<String>)> {
    sakka_db::audit::list_for_resource(pool, "media", filename)
        .await
        .unwrap()
        .into_iter()
        .map(|row| (row.action, row.user_id, row.detail))
        .collect()
}

#[tokio::test]
async fn a_move_is_recorded_as_a_move_and_a_delete_as_a_delete() {
    let (_tmp, state, owner, session) = operator().await;
    let backend = state.backend("local").unwrap();
    for name in ["a.png", "c.png"] {
        backend
            .upload(name, b"media bytes", "image/png")
            .await
            .unwrap();
    }

    let moved = crate::api::router(state.clone())
        .oneshot(post_request(
            "/admin/media/move",
            Some(&session),
            serde_json::json!({"from":"a.png","to":"b.png"}),
        ))
        .await
        .unwrap();
    assert_eq!(moved.status(), StatusCode::OK);
    let deleted = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/media/c.png")
                .header("cookie", format!("sakka_session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(deleted.status(), StatusCode::OK);

    assert_eq!(
        audit_rows(&state.pool, "b.png").await,
        [(
            MEDIA_MOVE.to_owned(),
            Some(owner),
            Some("moved from a.png".to_owned())
        )]
    );
    assert_eq!(audit_rows(&state.pool, "a.png").await, []);
    assert_eq!(
        audit_rows(&state.pool, "c.png").await,
        [(MEDIA_DELETE.to_owned(), Some(owner), None)]
    );
}
