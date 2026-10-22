//! Saving an instance setting the public site shows requests a rebuild, so
//! the site does not keep the old value until an unrelated edit rebuilds
//! it. A setting the site does not show requests none.

use super::*;

#[tokio::test]
async fn saving_the_site_title_requests_a_rebuild() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let before = state.build_queue.requested();

    patch_instance(&state, &[("site.title", serde_json::json!("Renamed"))]).await;

    assert_eq!(
        state.build_queue.requested(),
        before + 1,
        "public pages show the site title, so saving it must request a rebuild"
    );
}

#[tokio::test]
async fn saving_a_setting_the_site_does_not_show_requests_no_rebuild() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let before = state.build_queue.requested();

    patch_instance(&state, &[("invite_ttl_hours", serde_json::json!(48))]).await;

    assert_eq!(state.build_queue.requested(), before);
}

#[tokio::test]
async fn importing_settings_requests_a_rebuild() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let before = state.build_queue.requested();

    let Json(result) = crate::api::settings::import_settings(
        State(state.clone()),
        Extension(admin_auth()),
        Json(crate::api::settings::SettingsImport {
            version: 2,
            settings: HashMap::from([("site.title".to_string(), "Imported".to_string())]),
            infra: HashMap::new(),
            extra: HashMap::new(),
        }),
    )
    .await
    .unwrap();

    assert_eq!(result.imported, 1);
    assert_eq!(
        state.build_queue.requested(),
        before + 1,
        "an import can change any setting the public pages show"
    );
}
