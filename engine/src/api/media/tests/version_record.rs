//! Versions that may be left of a file do not keep the file itself private,
//! but a later public file of its name gets another one.

use crate::api::mutation::endpoint_tests::operator;
use crate::api::rbac_http_test::{post_request, put_request};
use crate::serve::AppState;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use sakka_db::media::{self, uploads};
use std::sync::Arc;
use tower::ServiceExt;

const NAME: &str = "clip.pdf";

async fn answer(state: &Arc<AppState>, request: Request<Body>) -> (StatusCode, String) {
    let response = crate::api::router(state.clone())
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// Upload `clip.pdf` and return the name the file got.
async fn upload(state: &Arc<AppState>, session: &str, text: &str) -> String {
    let body = format!(
        "--part\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{NAME}\"\r\n\
         Content-Type: application/pdf\r\n\r\n%PDF-1.4 {text}\r\n--part--\r\n"
    );
    let request = Request::post("/media")
        .header("cookie", format!("sakka_session={session}"))
        .header("content-type", "multipart/form-data; boundary=part")
        .body(Body::from(body))
        .unwrap();
    let (status, body) = answer(state, request).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let entries: serde_json::Value = serde_json::from_str(&body).unwrap();
    // The upload holds the name until its work after the answer is done.
    let pending = "SELECT COUNT(*) FROM media_uploads WHERE pending = TRUE";
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while sqlx::query_scalar::<_, i64>(pending)
            .fetch_one(&state.pool)
            .await
            .unwrap()
            != 0
        {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the upload ends");
    entries[0]["name"].as_str().unwrap().to_owned()
}

async fn set_private(
    state: &Arc<AppState>,
    session: &str,
    name: &str,
    private: bool,
) -> StatusCode {
    let request = put_request(
        &format!("/media-visibility/{name}"),
        Some(session),
        serde_json::json!({"is_private": private}),
    );
    answer(state, request).await.0
}

async fn is_private(state: &Arc<AppState>, name: &str) -> bool {
    let row = media::find(&state.pool, name).await.unwrap();
    row.expect("the file is in the library").is_private
}

#[tokio::test]
async fn versions_left_over_give_only_a_later_public_file_another_name() {
    for moved in [false, true] {
        let (_tmp, state, _, session) = operator().await;
        let pool = &state.pool;
        sakka_db::settings::set(
            pool,
            sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES,
            "0",
        )
        .await
        .unwrap();
        assert_eq!(upload(&state, &session, "first").await, NAME);
        let private = set_private(&state, &session, NAME, true).await;
        assert_eq!(private, StatusCode::OK);

        // As after a write of a version that got no answer.
        let mut claim = uploads::acquire(pool, &[NAME.to_owned()], None, true, false, false)
            .await
            .unwrap()
            .expect("the name is free");
        claim.record_versions().await.unwrap();
        claim.finish_unchanged().await.unwrap();
        for private in [false, true] {
            let status = set_private(&state, &session, NAME, private).await;
            assert_eq!(status, StatusCode::OK, "private: {private}");
            assert_eq!(is_private(&state, NAME).await, private);
        }

        let request = if moved {
            let body = serde_json::json!({"from": NAME, "to": "other.pdf"});
            post_request("/admin/media/move", Some(&session), body)
        } else {
            Request::delete(format!("/media/{NAME}"))
                .header("cookie", format!("sakka_session={session}"))
                .body(Body::empty())
                .unwrap()
        };
        let (status, body) = answer(&state, request).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        if moved {
            let status = set_private(&state, &session, "other.pdf", false).await;
            assert_eq!(status, StatusCode::OK);
        }

        let second = upload(&state, &session, "second").await;
        assert_eq!(second, "clip-2.pdf", "moved: {moved}");
        assert!(!is_private(&state, &second).await, "moved: {moved}");
        let old = media::find(pool, NAME).await.unwrap();
        assert!(old.is_none(), "moved: {moved}");
    }
}
