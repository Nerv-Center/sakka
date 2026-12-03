use super::tests_support::{admin_auth, admin_state};
use super::*;
use crate::api::settings_scoped::patch_instance_settings;
use axum::http::HeaderMap;

#[tokio::test]
async fn video_fields_persist_and_round_trip() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    // PATCH the five video transcoding fields, manifest-keyed.
    let mut patch = serde_json::Map::new();
    patch.insert(
        "media.convert.video.normalize".to_string(),
        serde_json::json!(false),
    );
    patch.insert(
        "media.convert.video.optimize".to_string(),
        serde_json::json!(false),
    );
    patch.insert("media.convert.video.crf".to_string(), serde_json::json!(28));
    patch.insert(
        "media.convert.video.av1".to_string(),
        serde_json::json!(true),
    );
    patch.insert(
        "media.convert.video.max_height".to_string(),
        serde_json::json!(720),
    );
    let _ = patch_instance_settings(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(patch),
    )
    .await
    .unwrap();

    // GET (the surviving legacy handler) reflects them via runtime_settings.
    let resp = get_settings(
        axum::extract::State(state.clone()),
        {
            // Build an admin bearer to get the full runtime_settings map
            let user_id = sakka_db::users::create(
                &state.pool,
                "rt-admin",
                "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
                sakka_db::users::Role::Admin,
            )
            .await
            .unwrap();
            let token = "rt-admin-token";
            sakka_db::sessions::create(&state.pool, token, user_id, 3600)
                .await
                .unwrap();
            let mut headers = HeaderMap::new();
            headers.insert(
                axum::http::header::AUTHORIZATION,
                format!("Bearer {token}").parse().unwrap(),
            );
            headers
        },
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();

    let rs = &resp.0.runtime_settings;
    assert_eq!(
        rs.get("media.convert.video.normalize").map(String::as_str),
        Some("false"),
        "normalize=false must persist"
    );
    assert_eq!(
        rs.get("media.convert.video.optimize").map(String::as_str),
        Some("false"),
        "optimize=false must persist"
    );
    assert_eq!(
        rs.get("media.convert.video.crf").map(String::as_str),
        Some("28"),
        "crf=28 must persist"
    );
    assert_eq!(
        rs.get("media.convert.video.av1").map(String::as_str),
        Some("true"),
        "av1=true must persist"
    );
    assert_eq!(
        rs.get("media.convert.video.max_height").map(String::as_str),
        Some("720"),
        "max_height=720 must persist"
    );
}

#[tokio::test]
async fn video_fields_absent_from_payload_are_not_overwritten() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    // First PATCH: set crf=18
    let mut patch = serde_json::Map::new();
    patch.insert("media.convert.video.crf".to_string(), serde_json::json!(18));
    let _ = patch_instance_settings(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(patch),
    )
    .await
    .unwrap();

    // Second PATCH: change only av1 — crf must stay 18
    let mut patch = serde_json::Map::new();
    patch.insert(
        "media.convert.video.av1".to_string(),
        serde_json::json!(true),
    );
    let _ = patch_instance_settings(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        axum::extract::State(state.clone()),
        Extension(admin_auth()),
        Json(patch),
    )
    .await
    .unwrap();

    let crf = sakka_db::settings::get(&state.pool, "media.convert.video.crf")
        .await
        .unwrap();
    assert_eq!(
        crf.as_deref(),
        Some("18"),
        "crf must not be overwritten by an unrelated PATCH"
    );
}
