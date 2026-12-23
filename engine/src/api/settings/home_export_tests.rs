//! The home Portal in settings exports: an export carries the published
//! home; an import saves it, or a legacy `home.sections` value converted, as
//! an unpublished draft after the editor's checks.
use super::tests_support::{admin_auth, admin_state, import_headers};
use super::*;
use axum::http::StatusCode;
use serde_json::{Value, json};

const LEGACY: &str = r#"[{"type":"text","title":"Old","body":"Old home"}]"#;

#[test]
fn a_long_import_note_is_cut_for_the_log() {
    let note = "é".repeat(2_000_000);
    let excerpt = super::log_excerpt(&note);

    assert_eq!(excerpt.chars().count(), super::LOGGED_NOTE_CHARS + 3);
    assert!(excerpt.ends_with("..."));
    assert!(excerpt.starts_with(&"é".repeat(super::LOGGED_NOTE_CHARS)));
}

#[test]
fn an_import_note_at_the_limit_is_logged_whole() {
    let note = "a".repeat(super::LOGGED_NOTE_CHARS);

    assert_eq!(super::log_excerpt(&note).as_ref(), note.as_str());
}

#[test]
fn a_short_import_note_is_logged_whole() {
    let note = "Home section 1: dropped, it has no section type";

    assert_eq!(super::log_excerpt(note).as_ref(), note);
}

fn text_draft(body: &str) -> HomePortalDraft {
    serde_json::from_value(json!({"document": {"version": 3, "sections": [
        {"id": "intro", "name": "Intro", "type": "text", "body": body}
    ]}}))
    .unwrap()
}

async fn import(state: &Arc<AppState>, payload: Value) -> Result<ImportResult, ApiError> {
    import_settings(
        import_headers(state).await,
        State(state.clone()),
        Extension(admin_auth()),
        Json(serde_json::from_value(payload).unwrap()),
    )
    .await
    .map(|result| result.0)
}

async fn home_sections(state: &AppState) -> Option<String> {
    sakka_db::settings::get(&state.pool, sakka_db::settings::HOME_SECTIONS)
        .await
        .unwrap()
}

fn json_of<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap()
}

#[tokio::test]
async fn the_export_carries_the_published_home_and_import_saves_it_as_a_draft() {
    let a_tmp = tempfile::TempDir::new().unwrap();
    let a = admin_state(a_tmp.path()).await;
    sakka_db::settings::set(
        &a.pool,
        sakka_db::settings::HOME_SECTIONS,
        r#"[{"type":"text","title":"Published","body":"Published home"}]"#,
    )
    .await
    .unwrap();
    assert!(
        sakka_db::home_portal::migrate_home_sections(&a.pool)
            .await
            .unwrap()
            .is_some()
    );
    let mut writer = sakka_db::test_support::rule_writer(&a.pool).await;
    writer
        .save_home_portal(&text_draft("Unpublished draft"), 1)
        .await
        .unwrap()
        .unwrap();
    writer.commit().await.unwrap();
    let published = sakka_db::home_portal::published(&a.pool)
        .await
        .unwrap()
        .unwrap();

    let export = export_settings(State(a.clone())).await.unwrap().0;
    let file = serde_json::to_string(&export).unwrap();
    assert_eq!(
        json_of(&export.home),
        json_of(&Some(published.draft.clone()))
    );
    assert!(file.contains("Published home"));
    assert!(!file.contains("Unpublished draft"));
    assert!(!export.extra.contains_key("home.sections"));

    let b_tmp = tempfile::TempDir::new().unwrap();
    let b = admin_state(b_tmp.path()).await;
    let before = home_sections(&b).await;
    let result = import(&b, json_of(&export)).await.unwrap();
    assert_eq!(
        result.imported,
        export.settings.len() + export.infra.len() + export.extra.len() + 1
    );
    assert_eq!(result.skipped_secrets, 0);
    let stored = sakka_db::home_portal::get(&b.pool).await.unwrap().unwrap();
    assert_eq!(json_of(&stored.draft), json_of(&published.draft));
    assert_eq!((stored.revision, stored.published_revision), (1, None));
    assert!(
        sakka_db::home_portal::published(&b.pool)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(home_sections(&b).await, before);

    import(&a, json_of(&export)).await.unwrap();
    let stored = sakka_db::home_portal::get(&a.pool).await.unwrap().unwrap();
    assert_eq!(json_of(&stored.draft), json_of(&published.draft));
    assert_eq!((stored.revision, stored.published_revision), (3, Some(1)));
    let published_after = sakka_db::home_portal::published(&a.pool)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(published_after.revision, 1);
    assert_eq!(json_of(&published_after.draft), json_of(&published.draft));
}

#[tokio::test]
async fn an_old_export_with_home_sections_imports_as_a_converted_draft() {
    let expected = sakka_db::home_portal::convert_setting(Some(LEGACY.to_owned()))
        .unwrap()
        .0;
    for payload in [
        json!({"version": 2, "settings": {}, "infra": {}, "extra": {"home.sections": LEGACY}}),
        json!({"version": 1, "settings": {"home.sections": LEGACY}}),
    ] {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = admin_state(tmp.path()).await;
        let before = home_sections(&state).await;
        let result = import(&state, payload).await.unwrap();
        assert_eq!(result.imported, 1);
        assert_eq!(result.skipped_secrets, 0);
        let stored = sakka_db::home_portal::get(&state.pool)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(json_of(&stored.draft.document), json_of(&expected));
        assert_eq!((stored.revision, stored.published_revision), (1, None));
        assert!(
            sakka_db::home_portal::published(&state.pool)
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(home_sections(&state).await, before);
    }
}

#[tokio::test]
async fn an_imported_home_is_checked_like_an_editor_save() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let scripted = json!({
        "version": 2,
        "settings": {"site.title": "Imported"},
        "infra": {},
        "extra": {},
        "home": {"document": {
            "version": 3,
            "script": "home-script",
            "script_enabled": true,
            "sections": [{"id": "intro", "name": "Intro", "type": "text", "body": "Scripted home"}]
        }}
    });
    let err = import(&state, scripted.clone()).await.unwrap_err();
    assert_eq!(err.0, StatusCode::FORBIDDEN);
    assert!(err.1.contains("Allow custom JavaScript"));
    assert_ne!(
        sakka_db::settings::get(&state.pool, "site.title")
            .await
            .unwrap()
            .as_deref(),
        Some("Imported")
    );
    assert!(
        sakka_db::home_portal::get(&state.pool)
            .await
            .unwrap()
            .is_none()
    );

    let themed = json!({
        "version": 2,
        "settings": {"site.title": "Imported"},
        "infra": {},
        "extra": {},
        "home": {"document": {
            "version": 3,
            "theme": "vanilla-base",
            "sections": [{"id": "intro", "name": "Intro", "type": "text", "body": "Themed home"}]
        }}
    });
    let err = import(&state, themed).await.unwrap_err();
    assert_eq!(err.0, StatusCode::BAD_REQUEST);
    assert!(err.1.contains("The home Portal in the file is not valid"));
    assert_ne!(
        sakka_db::settings::get(&state.pool, "site.title")
            .await
            .unwrap()
            .as_deref(),
        Some("Imported")
    );
    assert!(
        sakka_db::home_portal::get(&state.pool)
            .await
            .unwrap()
            .is_none()
    );

    std::fs::write(
        state.project_dir.join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"http://localhost\"\n[security]\nallow_custom_js = true\n",
    )
    .unwrap();
    let result = import(&state, scripted).await.unwrap();
    assert_eq!(result.imported, 2);
    assert_eq!(
        sakka_db::settings::get(&state.pool, "site.title")
            .await
            .unwrap()
            .as_deref(),
        Some("Imported")
    );
    let stored = sakka_db::home_portal::get(&state.pool)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.revision, 1);
    assert_eq!(stored.draft.document.script.as_deref(), Some("home-script"));
}

#[tokio::test]
async fn an_import_refuses_a_home_draft_saved_after_its_check() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::settings::set(&state.pool, "site.title", "Before")
        .await
        .unwrap();

    let payload: SettingsImport = serde_json::from_value(json!({
        "version": EXPORT_VERSION,
        "settings": {"site.title": "After"},
        "infra": {},
        "extra": {},
        "home": json_of(&text_draft("From the file")),
    }))
    .unwrap();
    let auth = admin_auth();
    let prepared = prepare_import_v2(
        &state,
        &auth,
        payload.settings,
        payload.infra,
        payload.extra,
        payload.home,
    )
    .await
    .unwrap();

    let expected_revision = sakka_db::home_portal::get(&state.pool)
        .await
        .unwrap()
        .map_or(0, |home| home.revision);
    let saved = crate::api::home_portal::save(
        State(state.clone()),
        Extension(admin_auth()),
        import_headers(&state).await,
        Json(crate::api::home_portal::SaveRequest {
            draft: text_draft("Saved in between"),
            expected_revision,
        }),
    )
    .await;
    assert!(saved.is_ok());

    let write_state = state.clone();
    let headers = import_headers(&state).await;
    let result = crate::api::mutation::run(state.clone(), move |operation| async move {
        let auth = admin_auth();
        let mut writer = crate::api::settings_scoped::begin_current_admin_write(
            &write_state,
            &auth,
            &headers,
            true,
        )
        .await?;
        operation
            .enlist(writer.record_filesystem_mutation(operation.id()).await?)
            .await?;
        write_import(&write_state, prepared, &mut writer, &operation).await
    })
    .await;

    assert!(result.is_err());
    let error = result.unwrap_err();
    assert_eq!(error.status(), StatusCode::CONFLICT);
    assert_eq!(
        error.1,
        "The home Portal changed during the import. Import the file again."
    );
    assert_eq!(
        sakka_db::settings::get(&state.pool, "site.title")
            .await
            .unwrap()
            .as_deref(),
        Some("Before")
    );
    let stored = sakka_db::home_portal::get(&state.pool)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        json_of(&stored.draft),
        json_of(&text_draft("Saved in between"))
    );
}

/// The record of settled publication times describes the posts of one
/// database, so a settings file neither carries it nor replaces it.
#[tokio::test]
async fn the_record_of_settled_posts_stays_out_of_settings_files() {
    let key = sakka_db::post_schedules::SETTLED;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::settings::set(&state.pool, key, "2000\n")
        .await
        .unwrap();
    let export = export_settings(State(state.clone())).await.unwrap().0;
    assert!(!export.extra.contains_key(key));
    for payload in [
        json!({"version": 2, "settings": {"site.title": "Imported"}, "infra": {}, "extra": {key: "1000\n"}}),
        json!({"version": 1, "settings": {"site.title": "Imported", key: "1000\n"}}),
    ] {
        import(&state, payload).await.unwrap();
        let stored = sakka_db::settings::get(&state.pool, key).await.unwrap();
        assert_eq!(stored.as_deref(), Some("2000\n"));
    }
}
