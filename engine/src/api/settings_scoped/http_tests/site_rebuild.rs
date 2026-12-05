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

/// A page that shows the build result waits on the build the save started,
/// instead of starting a second one.
#[tokio::test]
async fn the_save_names_the_one_build_it_requested() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let before = state.build_queue.requested();

    let resp = patch_instance(&state, &[("site.title", serde_json::json!("Renamed"))]).await;

    let json = serde_json::to_value(resp).unwrap();
    let id = json["build_id"]
        .as_str()
        .expect("the save names the build it requested");
    assert!(state.build_queue.operation(id).is_some());
    assert_eq!(state.build_queue.requested(), before + 1);
}

#[tokio::test]
async fn a_save_that_requests_no_build_names_none() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let resp = patch_instance(&state, &[("invite_ttl_hours", serde_json::json!(48))]).await;

    assert!(
        serde_json::to_value(resp)
            .unwrap()
            .get("build_id")
            .is_none()
    );
}

#[tokio::test]
async fn a_space_save_names_the_build_it_requested() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_space(&state, "blog").await;

    let Json(resp) = patch_space_settings(
        State(state.clone()),
        Extension(admin_auth()),
        Path("blog".to_string()),
        Json(patch_body(&[("description", serde_json::json!("Rebuilt"))])),
    )
    .await
    .unwrap();

    let json = serde_json::to_value(resp).unwrap();
    let id = json["build_id"]
        .as_str()
        .expect("a space save names the build it requested");
    assert!(state.build_queue.operation(id).is_some());
}

#[tokio::test]
async fn importing_settings_requests_a_rebuild() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let before = state.build_queue.requested();

    let Json(result) = crate::api::settings::import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        State(state.clone()),
        Extension(admin_auth()),
        Json(crate::api::settings::SettingsImport {
            version: 2,
            settings: HashMap::from([("site.title".to_string(), "Imported".to_string())]),
            infra: HashMap::new(),
            extra: HashMap::new(),
            home: None,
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
