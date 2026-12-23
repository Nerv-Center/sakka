//! A move is done once its row has the new name. Files left under the old name
//! block only that one.

use super::base_row;
use crate::api::mutation::endpoint_tests::operator;
use crate::api::rbac_http_test::{grant_space_role, post_request, seed_space};
use axum::http::StatusCode;
use sakka_db::media::{self, uploads};
use tower::ServiceExt;

/// Whether an operation on `name` can start.
async fn is_free(pool: &sakka_db::Pool, name: &str) -> bool {
    match uploads::acquire(pool, &[name.to_owned()], None, true, false, false)
        .await
        .unwrap()
    {
        Some(claim) => {
            claim.finish().await.unwrap();
            true
        }
        None => false,
    }
}

/// Give `name` a record of an earlier use, as a finished claim leaves it.
pub(super) async fn record_earlier_use(pool: &sakka_db::Pool, name: &str) {
    sqlx::query(
        "INSERT INTO media_uploads (filename, token, pending, verified, retain_authority)
         VALUES ($1, 'earlier', FALSE, TRUE, TRUE)",
    )
    .bind(name)
    .execute(pool)
    .await
    .unwrap();
}

async fn assert_moved_past_a_failed_deletion(bulk: bool, new_name_has_history: bool) {
    let (tmp, state, owner, session) = operator().await;
    let pool = &state.pool;
    seed_space(pool, tmp.path(), "news", "public").await;
    grant_space_role(pool, owner, "news", "author").await;
    let backend = state.backend("local").unwrap();
    backend
        .upload("a.mov", b"video bytes", "video/quicktime")
        .await
        .unwrap();
    let row = media::MediaRow {
        uploaded_by: Some(owner),
        ..base_row("a.mov")
    };
    media::upsert(pool, &row).await.unwrap();
    if new_name_has_history {
        record_earlier_use(pool, "news/a.mov").await;
    }
    // A folder in place of the thumbnail, which no deletion removes.
    let thumbnail = sakka_media::variants::thumbnail_path("a.mov");
    let folder = tmp.path().join("media").join(thumbnail);
    std::fs::create_dir_all(folder.join("inside")).unwrap();

    let (path, body) = if bulk {
        (
            "/admin/media/bulk-move",
            serde_json::json!({"filenames":["a.mov"],"target_space":"news"}),
        )
    } else {
        (
            "/admin/media/move",
            serde_json::json!({"from":"a.mov","to":"news/a.mov"}),
        )
    };
    let response = crate::api::router(state.clone())
        .oneshot(post_request(path, Some(&session), body))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    assert_eq!(backend.get("news/a.mov").await.unwrap(), b"video bytes");
    assert!(media::find(pool, "news/a.mov").await.unwrap().is_some());
    assert!(media::find(pool, "a.mov").await.unwrap().is_none());
    assert!(!uploads::read_blocked(pool, "news/a.mov").await.unwrap());
    assert!(is_free(pool, "news/a.mov").await);
    assert!(uploads::read_blocked(pool, "a.mov").await.unwrap());
    assert!(!is_free(pool, "a.mov").await);
    // Not even its owner, an administrator, can upload to it.
    let upload = uploads::reserve(pool, &row, Some(owner), true)
        .await
        .unwrap();
    assert!(upload.is_none());
}

#[tokio::test]
async fn a_failed_deletion_blocks_only_the_old_name() {
    for bulk in [false, true] {
        for new_name_has_history in [false, true] {
            assert_moved_past_a_failed_deletion(bulk, new_name_has_history).await;
        }
    }
}
