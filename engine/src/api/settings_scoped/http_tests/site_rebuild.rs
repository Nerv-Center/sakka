//! Saving an instance setting the public site shows requests a rebuild, so
//! the site does not keep the old value until an unrelated edit rebuilds
//! it. A setting the site does not show requests none.

use super::*;

#[tokio::test]
async fn a_saved_patch_answers_while_the_next_writer_holds_the_project() {
    use crate::mutation_store::{gate_observe, recovery};
    use sakka_db::test_support::HANG_LIMIT;
    use tokio::time::timeout;

    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let project = tmp.path().canonicalize().unwrap();
    let (committed, resume) = crate::api::auth::credential_race_tests::install(
        "filesystem-recovery",
        &project.to_string_lossy(),
    );
    let save = tokio::spawn({
        let state = state.clone();
        async move {
            patch_instance(
                &state,
                &[
                    ("site.title", serde_json::json!("Saved")),
                    ("base_url", serde_json::json!("https://saved.example")),
                ],
            )
            .await
        }
    });
    timeout(HANG_LIMIT, committed).await.unwrap().unwrap();
    assert_eq!(
        sakka_db::settings::get_all(&state.pool).await.unwrap()["site.title"],
        "Saved"
    );

    // Queue the next writer before the save releases its exclusive gate.
    let writer = tokio::spawn({
        let state = state.clone();
        async move { recovery::acquire(&state.project_dir, &state.pool).await }
    });
    timeout(HANG_LIMIT, async {
        while gate_observe::counts(&project).exclusive_waiting == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    resume.send(()).unwrap();
    let _next = timeout(HANG_LIMIT, writer).await.unwrap().unwrap().unwrap();
    let response = timeout(HANG_LIMIT, save)
        .await
        .expect("the committed save waited behind the next writer")
        .unwrap();
    assert_eq!(response.settings.values["site.title"], "Saved");
    assert_eq!(
        response.settings.values["base_url"],
        "https://saved.example"
    );
    assert_eq!(response.restart_required, ["base_url"]);
    assert!(response.build_id.is_some());
}

#[tokio::test]
async fn a_failed_settings_commit_restores_both_stores_without_rebuilding() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let before = read_instance_with_restart(&state).await.unwrap();
    let builds = state.build_queue.requested();
    crate::mutation_store::test_support::fail_file_commits(&state.pool).await;

    let save = patch_instance_settings(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state.clone()),
        Extension(admin_auth()),
        Json(patch_body(&[
            ("site.title", serde_json::json!("Rejected")),
            ("base_url", serde_json::json!("https://rejected.example")),
        ])),
    );
    let result = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, save)
        .await
        .expect("the failed settings commit did not finish recovery");

    assert!(result.unwrap_err().status().is_server_error());
    let after = read_instance_with_restart(&state).await.unwrap();
    assert_eq!(after.settings.values, before.settings.values);
    assert_eq!(after.restart_required, before.restart_required);
    assert_eq!(state.build_queue.requested(), builds);
}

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
