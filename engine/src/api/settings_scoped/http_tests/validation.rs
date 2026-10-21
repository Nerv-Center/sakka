//! `PATCH /api/settings/instance` refuses values the settings manifest
//! rejects: a 400 that names the key, and nothing stored.

use super::*;

/// PATCH one instance key as an admin and return the rejection.
async fn patch_rejected(state: &Arc<AppState>, key: &str, value: serde_json::Value) -> ApiError {
    match patch_instance_settings(
        State(state.clone()),
        Extension(admin_auth()),
        Json(patch_body(&[(key, value.clone())])),
    )
    .await
    {
        Ok(_) => panic!("PATCH {key} = {value} was accepted; expected a 400"),
        Err(err) => err,
    }
}

/// Self-registered accounts are always regular users, so the old
/// `default_role` setting is gone: writing it is refused like any other
/// unknown key.
#[tokio::test]
async fn patch_refuses_the_removed_default_role_setting() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let err = patch_rejected(&state, "default_role", serde_json::json!("admin")).await;

    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert!(
        err.1.contains("unknown setting 'default_role'"),
        "{}",
        err.1
    );
}
