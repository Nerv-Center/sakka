use super::*;

// ── resolve_theme_file: path traversal prevention ─────────────────

#[test]
fn theme_file_rejects_dot_dot() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes_dir = tmp.path().join("themes").join("default");
    std::fs::create_dir_all(&themes_dir).unwrap();
    std::fs::write(themes_dir.join("style.css"), "body{}").unwrap();

    assert!(resolve_theme_file(tmp.path(), "default", "../secret.txt").is_err());
    assert!(resolve_theme_file(tmp.path(), "default", "sub/../../etc").is_err());
}

#[test]
fn theme_file_rejects_null_bytes() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::create_dir_all(tmp.path().join("themes/default")).unwrap();

    assert!(resolve_theme_file(tmp.path(), "default", "style\0.css").is_err());
}

#[test]
fn theme_file_rejects_absolute_paths() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::create_dir_all(tmp.path().join("themes/default")).unwrap();

    assert!(resolve_theme_file(tmp.path(), "default", "/etc/passwd").is_err());
    assert!(resolve_theme_file(tmp.path(), "default", "\\Windows\\system32").is_err());
}

#[test]
fn theme_file_allows_valid_subpath() {
    let tmp = tempfile::TempDir::new().unwrap();
    let themes_dir = tmp.path().join("themes").join("default");
    let sub = themes_dir.join("partials");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("header.html"), "<h1>").unwrap();

    let result = resolve_theme_file(tmp.path(), "default", "partials/header.html");
    assert!(result.is_ok());
}

// ── delete: the theme's stored settings go with it ─────────────────

#[tokio::test]
async fn a_new_theme_with_a_deleted_themes_name_starts_without_its_settings() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::project_state;

    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    let new_theme = || {
        Json(
            serde_json::from_value::<catalog::CreateTheme>(
                serde_json::json!({ "name": "Harbour", "from": "vanilla-base" }),
            )
            .unwrap(),
        )
    };

    let _ = create(State(state.clone()), Extension(admin_auth()), new_theme())
        .await
        .unwrap();
    let accent = serde_json::json!({ "color.accent": "#0f766e" });
    sakka_db::theme_configs::set(&state.pool, "harbour", "default", "tokens", &accent)
        .await
        .unwrap();

    let _ = delete(
        State(state.clone()),
        Extension(admin_auth()),
        Path("harbour".to_string()),
    )
    .await
    .unwrap();
    assert!(
        sakka_db::theme_configs::get_all(&state.pool, "harbour")
            .await
            .unwrap()
            .is_empty(),
        "deleting a theme removes its stored settings"
    );

    let _ = create(State(state.clone()), Extension(admin_auth()), new_theme())
        .await
        .unwrap();
    assert!(
        sakka_db::theme_configs::get_all(&state.pool, "harbour")
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_theme_assigned_to_the_homepage_cannot_be_deleted() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::theme_assignments_handler::{AssignBody, set_assignment};
    use crate::api::themes::catalog::tests::project_state;

    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    let _ = create(
        State(state.clone()),
        Extension(admin_auth()),
        Json(
            serde_json::from_value::<catalog::CreateTheme>(
                serde_json::json!({ "name": "Harbour", "from": "vanilla-base" }),
            )
            .unwrap(),
        ),
    )
    .await
    .unwrap();
    let accent = serde_json::json!({ "color.accent": "#0f766e" });
    sakka_db::theme_configs::set(&state.pool, "harbour", "default", "tokens", &accent)
        .await
        .unwrap();
    let _ = set_assignment(
        State(state.clone()),
        Json(AssignBody {
            scope: "homepage".into(),
            theme_slug: "harbour".into(),
        }),
    )
    .await
    .unwrap();

    let error = delete(
        State(state.clone()),
        Extension(admin_auth()),
        Path("harbour".to_string()),
    )
    .await
    .err()
    .expect("an assigned theme is not deleted");

    assert_eq!(error.status(), axum::http::StatusCode::CONFLICT);
    assert!(format!("{error:?}").contains("homepage"), "{error:?}");
    assert!(state.project_dir.join("themes/harbour").is_dir());
    assert_eq!(
        sakka_db::theme_configs::get_all(&state.pool, "harbour")
            .await
            .unwrap()
            .len(),
        1
    );
}
