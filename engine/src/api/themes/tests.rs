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

/// Theme source is an admin editing surface. A hidden marker in a theme must
/// not be readable through the public API, even when the caller knows its path.
#[tokio::test]
async fn anonymous_cannot_read_theme_source_through_router() {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let tmp = tempfile::TempDir::new().unwrap();
    let theme_dir = tmp.path().join("themes/ctf");
    std::fs::create_dir_all(&theme_dir).unwrap();
    std::fs::write(theme_dir.join(".ctf-flag.txt"), "CTF{private_theme_file}").unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let app = crate::api::router(state);

    let request = Request::builder()
        .uri("/themes/ctf/files/.ctf-flag.txt")
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = to_bytes(response.into_body(), 1024).await.unwrap();
    assert!(!String::from_utf8_lossy(&body).contains("CTF{private_theme_file}"));

    let request = Request::builder()
        .uri("/themes/ctf/files")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

// ── delete: the theme's stored settings go with it ─────────────────

#[tokio::test]
async fn a_new_theme_with_a_deleted_themes_name_starts_without_its_settings() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::{operator_headers, project_state};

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

    let _ = create(
        State(state.clone()),
        Extension(admin_auth()),
        operator_headers(&state).await,
        new_theme(),
    )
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
        operator_headers(&state).await,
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

    let _ = create(
        State(state.clone()),
        Extension(admin_auth()),
        operator_headers(&state).await,
        new_theme(),
    )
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
async fn a_theme_assigned_to_a_space_cannot_be_deleted() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::theme_assignments_handler::{AssignBody, set_assignment};
    use crate::api::themes::catalog::tests::{operator_headers, project_state};

    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    let _ = create(
        State(state.clone()),
        Extension(admin_auth()),
        operator_headers(&state).await,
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
    sakka_db::spaces::insert(&state.pool, &space_row("example"))
        .await
        .unwrap();
    let _ = set_assignment(
        State(state.clone()),
        Extension(admin_auth()),
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        Json(AssignBody {
            scope: "space.example".into(),
            theme_slug: "harbour".into(),
        }),
    )
    .await
    .unwrap();

    let error = delete(
        State(state.clone()),
        Extension(admin_auth()),
        Path("harbour".to_string()),
        operator_headers(&state).await,
    )
    .await
    .err()
    .expect("an assigned theme is not deleted");

    assert_eq!(error.status(), axum::http::StatusCode::CONFLICT);
    assert!(
        format!("{error:?}").contains("space 'example'"),
        "{error:?}"
    );
    assert!(state.project_dir.join("themes/harbour").is_dir());
    assert_eq!(
        sakka_db::theme_configs::get_all(&state.pool, "harbour")
            .await
            .unwrap()
            .len(),
        1
    );
}

// ── delete: folder and rows go together, without holding the write lock ──

async fn theme_with_a_setting(state: &Arc<AppState>) {
    use crate::api::settings::tests_support::admin_auth;
    let _ = create(
        State(state.clone()),
        Extension(admin_auth()),
        crate::api::themes::catalog::tests::operator_headers(state).await,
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
}

async fn rows_of_harbour(state: &AppState) -> usize {
    sakka_db::theme_configs::get_all(&state.pool, "harbour")
        .await
        .unwrap()
        .len()
}

/// The folder is moved aside before the rows go, so a folder that can't be
/// moved leaves the theme and its settings as they were.
#[tokio::test]
async fn a_delete_that_cannot_move_the_folder_keeps_the_theme_and_its_settings() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::project_state;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    theme_with_a_setting(&state).await;
    // A file where the trash folder goes makes the move fail.
    std::fs::write(state.project_dir.join(".theme-trash"), "").unwrap();

    let result = delete(
        State(state.clone()),
        Extension(admin_auth()),
        Path("harbour".to_string()),
        crate::api::themes::catalog::tests::operator_headers(&state).await,
    )
    .await;

    assert!(result.is_err());
    assert!(state.project_dir.join("themes/harbour").is_dir());
    assert_eq!(rows_of_harbour(&state).await, 1);
}

/// When the rows can't be deleted, the moved folder is put back.
#[cfg(feature = "sqlite")]
#[tokio::test]
async fn a_delete_whose_settings_cannot_be_removed_puts_the_folder_back() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::project_state;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    theme_with_a_setting(&state).await;
    sqlx::query(
        "CREATE TRIGGER refuse_delete BEFORE DELETE ON theme_configs \
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .execute(&state.pool)
    .await
    .unwrap();

    let result = delete(
        State(state.clone()),
        Extension(admin_auth()),
        Path("harbour".to_string()),
        crate::api::themes::catalog::tests::operator_headers(&state).await,
    )
    .await;

    assert!(result.is_err());
    assert!(
        state
            .project_dir
            .join("themes/harbour/theme.toml")
            .is_file()
    );
    assert_eq!(rows_of_harbour(&state).await, 1);
}

/// The homepage and the site's default pages render with the themes the
/// settings name; deleting either would break the site.
#[tokio::test]
async fn the_theme_the_settings_use_cannot_be_deleted() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::settings_scoped::patch_instance_settings;
    use crate::api::themes::catalog::tests::project_state;

    for (key, place) in [
        ("site.homepage_theme", "the homepage"),
        ("site.default_theme", "the site default"),
    ] {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = project_state(tmp.path()).await;
        theme_with_a_setting(&state).await;
        let mut patch = serde_json::Map::new();
        patch.insert(key.to_string(), serde_json::json!("harbour"));
        let _ = patch_instance_settings(
            crate::api::settings_scoped::test_headers_for(&state, 1).await,
            State(state.clone()),
            Extension(admin_auth()),
            Json(patch),
        )
        .await
        .unwrap();

        let error = delete(
            State(state.clone()),
            Extension(admin_auth()),
            Path("harbour".to_string()),
            crate::api::themes::catalog::tests::operator_headers(&state).await,
        )
        .await
        .err()
        .unwrap_or_else(|| panic!("the theme in {key} is not deleted"));

        assert_eq!(error.status(), axum::http::StatusCode::CONFLICT, "{key}");
        assert!(format!("{error:?}").contains(place), "{key}: {error:?}");
        assert!(state.project_dir.join("themes/harbour").is_dir(), "{key}");
        assert_eq!(rows_of_harbour(&state).await, 1, "{key}");
    }
}

/// A minimal space row.
fn space_row(slug: &str) -> sakka_db::spaces::SpaceRow {
    sakka_db::spaces::SpaceRow {
        slug: slug.into(),
        name: slug.into(),
        description: None,
        theme: None,
        space_type: "blog".into(),
        layout: None,
        sections_json: None,
        cover: None,
        cover_remix_id: None,
        visibility: "public".parse().unwrap(),
        default_visibility: None,
        default_license: None,
        sort_order: 0,
        backend_name: None,
        git_remote: None,
        cover_video: None,
        card_label: None,
        accent_color: None,
        card_source: None,
        card_animation: None,
    }
}

// ── Card and section edits on a copy of vanilla-base ──────────────

/// A copy of vanilla-base, built once so its stylesheet is published.
async fn vanilla_copy(tmp: &std::path::Path) -> Arc<AppState> {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::{finish_build, operator_headers, project_state};
    let state = project_state(tmp).await;
    let Json(theme) = create(
        State(state.clone()),
        Extension(admin_auth()),
        operator_headers(&state).await,
        Json(
            serde_json::from_value::<catalog::CreateTheme>(
                serde_json::json!({ "name": "Harbour", "from": "vanilla-base" }),
            )
            .unwrap(),
        ),
    )
    .await
    .unwrap();
    finish_build(&state, &theme.build_id.unwrap()).await;
    // A build publishes only the themes the site uses.
    let mut patch = serde_json::Map::new();
    patch.insert("site.default_theme".to_string(), serde_json::json!("harbour"));
    let _ = crate::api::settings_scoped::patch_instance_settings(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state.clone()),
        Extension(admin_auth()),
        Json(patch),
    )
    .await
    .unwrap();
    state
}

/// The published, minified `static/themes/harbour/style.css` after a rebuild.
async fn built_harbour_css(state: &Arc<AppState>) -> String {
    state.build_queue.build().await.unwrap();
    let site = crate::publication::Snapshot::open(&state.output_dir).unwrap();
    std::fs::read_to_string(site.path().join("static/themes/harbour/style.css")).unwrap()
}

async fn card(state: &Arc<AppState>, key: &str) -> CardPayload {
    let Json(card) = get_card(
        State(state.clone()),
        Path(("harbour".to_string(), key.to_string())),
    )
    .await
    .unwrap();
    card
}

/// Editing a built-in card of a vanilla copy replaces the rules that apply.
/// Its block lives in style/cards.css; the edit used to be appended to
/// style.css as a second, unlayered copy, while the old rules kept applying.
#[tokio::test]
async fn a_vanilla_copy_card_edit_replaces_the_built_in_rules() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = vanilla_copy(tmp.path()).await;
    const BEFORE: &str = "justify-content:flex-end;min-height:16rem;overflow:hidden";
    let built = built_harbour_css(&state).await;
    assert!(built.contains(BEFORE));
    let glass_rules = built.matches(".space-card--glass{").count();

    let glass = card(&state, "glass").await;
    assert!(glass.css.contains("min-height: 16rem;"));
    let css = glass.css.replacen("    min-height: 16rem;\n", "", 1);
    let _ = put_card(
        State(state.clone()),
        Extension(crate::api::settings::tests_support::admin_auth()),
        crate::api::themes::catalog::tests::operator_headers(&state).await,
        Path(("harbour".to_string(), "glass".to_string())),
        Json(CardWrite {
            spec: glass.spec,
            css: css.clone(),
        }),
    )
    .await
    .unwrap();

    let built = built_harbour_css(&state).await;
    assert!(
        !built.contains(BEFORE),
        "the removed property still applies"
    );
    assert!(built.contains("justify-content:flex-end;overflow:hidden"));
    assert_eq!(
        built.matches(".space-card--glass{").count(),
        glass_rules,
        "no second copy of the rules"
    );
    assert_eq!(card(&state, "glass").await.css, css.trim());
    let theme = state.project_dir.join("themes/harbour/static");
    assert!(
        !std::fs::read_to_string(theme.join("style.css"))
            .unwrap()
            .contains("sakka-card:")
    );

    let _ = delete_card(
        State(state.clone()),
        Extension(crate::api::settings::tests_support::admin_auth()),
        crate::api::themes::catalog::tests::operator_headers(&state).await,
        Path(("harbour".to_string(), "glass".to_string())),
    )
    .await
    .unwrap();
    let built = built_harbour_css(&state).await;
    assert!(
        !built.contains(".space-card--glass{position:relative"),
        "the deleted card still applies"
    );
    assert!(
        !std::fs::read_to_string(theme.join("style/cards.css"))
            .unwrap()
            .contains("sakka-card:glass")
    );
}

#[tokio::test]
async fn a_vanilla_copy_section_edit_replaces_the_built_in_rules() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = vanilla_copy(tmp.path()).await;
    const RULE: &str = ".section--grid .section-item{display:block;background:var(--card-bg);border:1px solid var(--border);border-radius:var(--radius);box-shadow:var(--shadow);overflow:hidden;text-decoration:none;color:var(--fg);";
    let before = format!("{RULE}padding-bottom:1rem;transition");
    assert!(built_harbour_css(&state).await.contains(&before));

    let Json(grid) = get_section(
        State(state.clone()),
        Path(("harbour".to_string(), "grid".to_string())),
    )
    .await
    .unwrap();
    let css = grid.css.replacen("    padding-bottom: 1rem;\n", "", 1);
    assert_ne!(css, grid.css);
    let _ = put_section(
        State(state.clone()),
        Extension(crate::api::settings::tests_support::admin_auth()),
        crate::api::themes::catalog::tests::operator_headers(&state).await,
        Path(("harbour".to_string(), "grid".to_string())),
        Json(SectionWrite {
            spec: grid.spec,
            css,
        }),
    )
    .await
    .unwrap();
    let built = built_harbour_css(&state).await;
    assert!(
        !built.contains(&before),
        "the removed property still applies"
    );
    assert!(built.contains(&format!("{RULE}transition")));

    let _ = delete_section(
        State(state.clone()),
        Extension(crate::api::settings::tests_support::admin_auth()),
        crate::api::themes::catalog::tests::operator_headers(&state).await,
        Path(("harbour".to_string(), "grid".to_string())),
    )
    .await
    .unwrap();
    assert!(
        !built_harbour_css(&state).await.contains(RULE),
        "the deleted section still applies"
    );
}

// ── Style edits on a child theme: the inherited stylesheet stays ──

/// A rule of vanilla-base's `style/shell.css`, as the build minifies it.
const INHERITED_SELECTOR: &str = ".sakka-site-header-title:has(.sakka-site-header-logo)";

/// A site whose default theme is `theme`, set up by `add_theme`.
async fn site_on_theme(
    tmp: &std::path::Path,
    theme: &str,
    add_theme: impl FnOnce(&std::path::Path),
) -> Arc<AppState> {
    use crate::api::settings::tests_support::admin_auth;
    let state = crate::api::themes::catalog::tests::project_state(tmp).await;
    add_theme(&state.project_dir.join("themes").join(theme));
    let mut patch = serde_json::Map::new();
    patch.insert("site.default_theme".to_string(), serde_json::json!(theme));
    let _ = crate::api::settings_scoped::patch_instance_settings(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state.clone()),
        Extension(admin_auth()),
        Json(patch),
    )
    .await
    .unwrap();
    state
}

/// A site on `terminal`, which inherits vanilla-base and has no `static/`.
async fn terminal_site(tmp: &std::path::Path) -> Arc<AppState> {
    site_on_theme(tmp, "terminal", |theme| {
        let scaffold = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        crate::commands::copy_dir_recursive(&scaffold.join("scaffold/themes/terminal"), theme)
            .unwrap();
        assert!(!theme.join("static").exists());
    })
    .await
}

async fn edit_card(state: &Arc<AppState>, theme: &str, key: &str, css: &str) {
    let Json(base) = get_card(
        State(state.clone()),
        Path(("vanilla-base".to_string(), key.to_string())),
    )
    .await
    .unwrap();
    let _ = put_card(
        State(state.clone()),
        Extension(crate::api::settings::tests_support::admin_auth()),
        crate::api::themes::catalog::tests::operator_headers(state).await,
        Path((theme.to_string(), key.to_string())),
        Json(CardWrite {
            spec: base.spec,
            css: css.to_string(),
        }),
    )
    .await
    .unwrap();
}

fn theme_source(state: &AppState, theme: &str, file: &str) -> String {
    let path = state.project_dir.join("themes").join(theme).join(file);
    std::fs::read_to_string(path).unwrap()
}

/// The published `static/themes/<theme>/style.css` after a rebuild.
async fn built_theme_css(state: &Arc<AppState>, theme: &str) -> String {
    state.build_queue.build().await.unwrap();
    let site = crate::publication::Snapshot::open(&state.output_dir).unwrap();
    let path = format!("static/themes/{theme}/style.css");
    std::fs::read_to_string(site.path().join(path)).unwrap()
}

#[tokio::test]
async fn a_child_theme_style_edit_keeps_the_inherited_rules() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = terminal_site(tmp.path()).await;

    edit_card(
        &state,
        "terminal",
        "glass",
        ".space-card--glass { outline-offset: 7px; }",
    )
    .await;

    let built = built_theme_css(&state, "terminal").await;
    assert!(
        built.contains(INHERITED_SELECTOR),
        "the inherited rules are gone: {} bytes published",
        built.len()
    );
    assert!(built.contains("outline-offset:7px"), "the edit is missing");

    // The child's file starts as the inherited text, so its imports stay valid
    // and keep resolving to vanilla's part files.
    let own = theme_source(&state, "terminal", "static/style.css");
    let inherited = theme_source(&state, "vanilla-base", "static/style.css");
    assert!(own.starts_with(&inherited), "{own}");
    assert!(
        own[inherited.len()..].contains("@layer theme {\n/* >>> sakka-card:glass */"),
        "{own}"
    );
    assert!(!built.contains("@import"), "imports stay inlined");
}

#[tokio::test]
async fn a_child_theme_section_edit_keeps_the_inherited_rules() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = terminal_site(tmp.path()).await;
    let Json(grid) = get_section(
        State(state.clone()),
        Path(("vanilla-base".to_string(), "grid".to_string())),
    )
    .await
    .unwrap();

    let _ = put_section(
        State(state.clone()),
        Extension(crate::api::settings::tests_support::admin_auth()),
        crate::api::themes::catalog::tests::operator_headers(&state).await,
        Path(("terminal".to_string(), "grid".to_string())),
        Json(SectionWrite {
            spec: grid.spec,
            css: ".section--grid { outline-offset: 7px; }".to_string(),
        }),
    )
    .await
    .unwrap();

    let built = built_theme_css(&state, "terminal").await;
    assert!(
        built.contains(INHERITED_SELECTOR),
        "the inherited rules are gone: {} bytes published",
        built.len()
    );
    assert!(built.contains("outline-offset:7px"), "the edit is missing");
}

/// A later edit finds the child's file instead of copying the inherited text
/// over it: the same block is replaced, another one is added.
#[tokio::test]
async fn a_second_child_theme_edit_keeps_the_first() {
    use sakka_content::render::pages::read_card_css;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = terminal_site(tmp.path()).await;
    let first = ".space-card--glass { outline-offset: 7px; }";
    edit_card(&state, "terminal", "glass", first).await;
    edit_card(
        &state,
        "terminal",
        "glass",
        ".space-card--glass { outline-offset: 8px; }",
    )
    .await;
    edit_card(
        &state,
        "terminal",
        "goo",
        ".space-card--goo { outline-offset: 9px; }",
    )
    .await;

    let own = theme_source(&state, "terminal", "static/style.css");
    let inherited = theme_source(&state, "vanilla-base", "static/style.css");
    assert!(own.starts_with(&inherited), "{own}");
    assert_eq!(own.matches(&inherited).count(), 1, "{own}");
    assert_eq!(
        own.matches("/* >>> sakka-card:glass */").count(),
        1,
        "{own}"
    );
    assert!(!own.contains(first), "{own}");

    let themes = state.project_dir.join("themes");
    assert_eq!(
        read_card_css(&themes, "terminal", "glass"),
        ".space-card--glass { outline-offset: 8px; }",
        "the editor reads back the saved block, not vanilla's copy"
    );

    let built = built_theme_css(&state, "terminal").await;
    assert!(built.contains(INHERITED_SELECTOR));
    assert!(built.contains("outline-offset:8px"));
    assert!(built.contains("outline-offset:9px"));
    assert!(!built.contains("outline-offset:7px"));
}

/// Removing the block leaves the child's imports, so the theme keeps vanilla's
/// rules, and the card falls back to vanilla's own block.
#[tokio::test]
async fn removing_a_child_theme_block_keeps_the_inherited_rules() {
    use sakka_content::render::pages::read_card_css;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = terminal_site(tmp.path()).await;
    edit_card(
        &state,
        "terminal",
        "glass",
        ".space-card--glass { outline-offset: 7px; }",
    )
    .await;

    let _ = delete_card(
        State(state.clone()),
        Extension(crate::api::settings::tests_support::admin_auth()),
        crate::api::themes::catalog::tests::operator_headers(&state).await,
        Path(("terminal".to_string(), "glass".to_string())),
    )
    .await
    .unwrap();

    let own = theme_source(&state, "terminal", "static/style.css");
    let inherited = theme_source(&state, "vanilla-base", "static/style.css");
    assert!(own.starts_with(&inherited), "{own}");
    assert!(!own.contains("sakka-card:glass"), "{own}");

    let themes = state.project_dir.join("themes");
    assert!(read_card_css(&themes, "terminal", "glass").contains("min-height: 16rem;"));

    let built = built_theme_css(&state, "terminal").await;
    assert!(built.contains(INHERITED_SELECTOR));
    assert!(!built.contains("outline-offset:7px"));
}

async fn read_card(state: &Arc<AppState>, theme: &str, key: &str) -> String {
    let Json(card) = get_card(
        State(state.clone()),
        Path((theme.to_string(), key.to_string())),
    )
    .await
    .unwrap();
    card.css
}

async fn read_section(state: &Arc<AppState>, theme: &str, key: &str) -> String {
    let Json(section) = get_section(
        State(state.clone()),
        Path((theme.to_string(), key.to_string())),
    )
    .await
    .unwrap();
    section.css
}

/// The card and section editors show the block that applies, whether or not
/// the theme has been edited, so a save starts from the rules in force.
#[tokio::test]
async fn a_child_theme_reads_the_block_that_applies_before_and_after_an_edit() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = terminal_site(tmp.path()).await;
    let glass = read_card(&state, "vanilla-base", "glass").await;
    let grid = read_section(&state, "vanilla-base", "grid").await;
    assert!(glass.contains("min-height: 16rem;"), "{glass}");
    assert!(grid.contains("padding-bottom: 1rem;"), "{grid}");

    assert_eq!(
        read_card(&state, "terminal", "glass").await,
        glass,
        "unedited"
    );
    assert_eq!(
        read_section(&state, "terminal", "grid").await,
        grid,
        "unedited"
    );

    edit_card(
        &state,
        "terminal",
        "goo",
        ".space-card--goo { outline-offset: 9px; }",
    )
    .await;

    assert_eq!(
        read_card(&state, "terminal", "glass").await,
        glass,
        "edited"
    );
    assert_eq!(
        read_section(&state, "terminal", "grid").await,
        grid,
        "edited"
    );
    assert_eq!(
        read_card(&state, "terminal", "goo").await,
        ".space-card--goo { outline-offset: 9px; }"
    );
}

/// A saved block in a part file the child overrides is what the editor reads,
/// so a save cannot replace rules the editor never showed. Blocks the child
/// does not override still read as inherited.
#[tokio::test]
async fn a_child_theme_reads_its_own_part_file() {
    const OWN: &str = ".space-card--glass { color: red; }";
    let tmp = tempfile::TempDir::new().unwrap();
    let state = site_on_theme(tmp.path(), "mine", |theme| {
        std::fs::create_dir_all(theme.join("static/style")).unwrap();
        std::fs::write(
            theme.join("theme.toml"),
            "name = \"Mine\"\ninherits = \"vanilla-base\"\n",
        )
        .unwrap();
        std::fs::write(
            theme.join("static/style/cards.css"),
            format!("/* >>> sakka-card:glass */\n{OWN}\n/* <<< sakka-card:glass */\n"),
        )
        .unwrap();
    })
    .await;
    let grid = read_section(&state, "vanilla-base", "grid").await;

    assert_eq!(read_card(&state, "mine", "glass").await, OWN);
    assert_eq!(read_section(&state, "mine", "grid").await, grid);

    edit_card(
        &state,
        "mine",
        "glass",
        ".space-card--glass { color: blue; }",
    )
    .await;

    assert_eq!(
        read_card(&state, "mine", "glass").await,
        ".space-card--glass { color: blue; }"
    );
    assert!(
        !state
            .project_dir
            .join("themes/mine/static/style.css")
            .exists(),
        "the ancestor's entry keeps applying"
    );
}

/// A delete reaches a block in a part file the child overrides and does not
/// create a `style.css`; the ancestor's entry keeps applying.
#[tokio::test]
async fn deleting_a_block_from_a_child_themes_part_file_removes_it() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = site_on_theme(tmp.path(), "mine", |theme| {
        std::fs::create_dir_all(theme.join("static/style")).unwrap();
        std::fs::write(
            theme.join("theme.toml"),
            "name = \"Mine\"\ninherits = \"vanilla-base\"\n",
        )
        .unwrap();
        std::fs::write(
            theme.join("static/style/cards.css"),
            "/* >>> sakka-card:glass */\n.space-card--glass { color: red; }\n/* <<< sakka-card:glass */\n",
        )
        .unwrap();
    })
    .await;

    let _ = delete_card(
        State(state.clone()),
        Extension(crate::api::settings::tests_support::admin_auth()),
        crate::api::themes::catalog::tests::operator_headers(&state).await,
        Path(("mine".to_string(), "glass".to_string())),
    )
    .await
    .unwrap();

    assert!(!theme_source(&state, "mine", "static/style/cards.css").contains("sakka-card:glass"));
    assert!(
        !state
            .project_dir
            .join("themes/mine/static/style.css")
            .exists(),
        "no copy of the ancestor's entry"
    );
    assert!(
        built_theme_css(&state, "mine")
            .await
            .contains(INHERITED_SELECTOR)
    );
}

/// A theme whose parent is not installed cannot be saved: the admin learns why
/// and nothing is written that would hide the parent's stylesheet later.
#[tokio::test]
async fn a_style_edit_on_a_theme_with_a_missing_parent_is_refused() {
    const MANIFEST: &str = "name = \"Orphan\"\ninherits = \"gone\"\n";
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::themes::catalog::tests::project_state(tmp.path()).await;
    let theme = state.project_dir.join("themes/orphan");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join("theme.toml"), MANIFEST).unwrap();
    let Json(glass) = get_card(
        State(state.clone()),
        Path(("vanilla-base".to_string(), "glass".to_string())),
    )
    .await
    .unwrap();
    let Json(grid) = get_section(
        State(state.clone()),
        Path(("vanilla-base".to_string(), "grid".to_string())),
    )
    .await
    .unwrap();

    let card_error = put_card(
        State(state.clone()),
        Extension(crate::api::settings::tests_support::admin_auth()),
        crate::api::themes::catalog::tests::operator_headers(&state).await,
        Path(("orphan".to_string(), "glass".to_string())),
        Json(CardWrite {
            spec: glass.spec,
            css: ".g {}".to_string(),
        }),
    )
    .await
    .err()
    .expect("the card write is refused");
    let section_error = put_section(
        State(state.clone()),
        Extension(crate::api::settings::tests_support::admin_auth()),
        crate::api::themes::catalog::tests::operator_headers(&state).await,
        Path(("orphan".to_string(), "grid".to_string())),
        Json(SectionWrite {
            spec: grid.spec,
            css: ".g {}".to_string(),
        }),
    )
    .await
    .err()
    .expect("the section write is refused");

    for error in [card_error, section_error] {
        assert_eq!(error.status(), axum::http::StatusCode::CONFLICT);
        assert!(format!("{error:?}").contains("not installed"), "{error:?}");
    }
    assert!(!theme.join("static").exists(), "nothing is written");
    assert_eq!(
        std::fs::read_to_string(theme.join("theme.toml")).unwrap(),
        MANIFEST
    );
}

/// A child theme's own `style.css` is a deliberate replacement of the parent's:
/// an edit adds to it and brings nothing in.
#[tokio::test]
async fn a_child_theme_with_its_own_stylesheet_is_edited_in_place() {
    const OWN: &str = ".mine-rule { color: red; }\n";
    let tmp = tempfile::TempDir::new().unwrap();
    let state = site_on_theme(tmp.path(), "mine", |theme| {
        std::fs::create_dir_all(theme.join("static")).unwrap();
        std::fs::write(
            theme.join("theme.toml"),
            "name = \"Mine\"\ninherits = \"vanilla-base\"\n",
        )
        .unwrap();
        std::fs::write(theme.join("static/style.css"), OWN).unwrap();
    })
    .await;

    edit_card(
        &state,
        "mine",
        "glass",
        ".space-card--glass { outline-offset: 7px; }",
    )
    .await;

    assert_eq!(
        theme_source(&state, "mine", "static/style.css"),
        format!(
            "{OWN}\n@layer theme {{\n/* >>> sakka-card:glass */\n\
             .space-card--glass {{ outline-offset: 7px; }}\n/* <<< sakka-card:glass */\n}}\n"
        )
    );
    let built = built_theme_css(&state, "mine").await;
    assert!(built.contains(".mine-rule{"));
    assert!(built.contains("outline-offset:7px"));
    assert!(!built.contains(INHERITED_SELECTOR));
}
