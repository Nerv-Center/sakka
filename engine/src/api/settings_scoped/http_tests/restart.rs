//! The instance settings GET and PATCH responses list the restart-required
//! settings whose saved value differs from the value the running server
//! loaded at startup: after a reload, after an unrelated save, and until
//! the value is put back.

use super::*;

async fn read_restart_list(state: &Arc<AppState>) -> serde_json::Value {
    let Json(read) = get_instance_settings(State(state.clone()), Extension(admin_auth()))
        .await
        .unwrap();
    serde_json::to_value(read).unwrap()["restart_required"].clone()
}

async fn patch_restart_list(
    state: &Arc<AppState>,
    pairs: &[(&str, serde_json::Value)],
) -> serde_json::Value {
    serde_json::to_value(patch_instance(state, pairs).await).unwrap()["restart_required"].clone()
}

#[tokio::test]
async fn the_settings_read_lists_a_changed_base_url() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    patch_instance(
        &state,
        &[("base_url", serde_json::json!("https://new.example"))],
    )
    .await;

    assert_eq!(
        read_restart_list(&state).await,
        serde_json::json!(["base_url"]),
        "a page load must still show that base_url waits for a restart"
    );
}

#[tokio::test]
async fn an_unrelated_save_still_lists_the_changed_base_url() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    patch_instance(
        &state,
        &[("base_url", serde_json::json!("https://new.example"))],
    )
    .await;

    let listed = patch_restart_list(&state, &[("site.title", serde_json::json!("Other"))]).await;

    assert_eq!(listed, serde_json::json!(["base_url"]));
}

#[tokio::test]
async fn putting_the_loaded_base_url_back_clears_the_list() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let loaded = state.public_base_url.clone();
    let changed = patch_restart_list(
        &state,
        &[("base_url", serde_json::json!("https://new.example"))],
    )
    .await;
    assert_eq!(changed, serde_json::json!(["base_url"]));

    let restored = patch_restart_list(&state, &[("base_url", serde_json::json!(loaded))]).await;

    assert_eq!(restored, serde_json::json!([]));
    assert_eq!(read_restart_list(&state).await, serde_json::json!([]));
}

/// The editor reads `editor.tinymist_lsp` from `sakka.toml` on every
/// connection, so turning it off applies without a restart.
#[tokio::test]
async fn turning_tinymist_off_waits_for_no_restart() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let listed =
        patch_restart_list(&state, &[("editor.tinymist_lsp", serde_json::json!(false))]).await;

    assert_eq!(listed, serde_json::json!([]));
}
