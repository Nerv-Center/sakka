use super::*;

#[cfg(unix)]
#[tokio::test]
async fn deleting_a_card_reads_imported_stylesheets_off_the_runtime_thread() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::{operator_headers, project_state};
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    let theme = tmp.path().join("themes/owned");
    std::fs::create_dir_all(theme.join("static")).unwrap();
    std::fs::write(theme.join("theme.toml"), "name = \"Owned\"\n").unwrap();
    std::fs::write(theme.join("static/style.css"), "@import \"parts.css\";\n").unwrap();
    let headers = operator_headers(&state).await;
    let request = delete_card(
        State(state),
        Extension(admin_auth()),
        headers,
        Path(("owned".into(), "held".into())),
    );
    let removed = crate::test_fifo::assert_reads_off_runtime(
        &theme.join("static/parts.css"),
        b"/* >>> sakka-card:held */\n.space-card--held { color: red; }\n/* <<< sakka-card:held */\n",
        request,
    ).await.unwrap();
    assert!(removed.0.ok);
}

mod child_styles;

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

/// Unrecognized recovery metadata blocks deletion without losing files or settings.
#[tokio::test]
async fn a_delete_with_invalid_recovery_metadata_keeps_the_theme_and_its_settings() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::project_state;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    theme_with_a_setting(&state).await;
    let recovery = state.project_dir.join(".sakka-mutations");
    std::fs::create_dir_all(&recovery).unwrap();
    std::fs::write(recovery.join("format"), b"unknown-format").unwrap();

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
#[tokio::test]
async fn a_delete_whose_settings_cannot_be_removed_puts_the_folder_back() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::project_state;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    theme_with_a_setting(&state).await;
    sakka_db::test_support::reject_write(&state.pool, "theme_configs", "DELETE").await;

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
    patch.insert(
        "site.default_theme".to_string(),
        serde_json::json!("harbour"),
    );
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

/// Theme file and style reads wait for the file without holding the runtime thread.
#[cfg(unix)]
#[tokio::test]
async fn theme_file_reads_leave_the_runtime_thread_free() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::{operator_headers, project_state};
    use crate::test_fifo::assert_reads_off_runtime;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    std::fs::create_dir_all(tmp.path().join("themes/held")).unwrap();
    let manifest = tmp.path().join("themes/held/theme.toml");
    let source = b"name = \"Held\"\n";

    let path = Path(("held".to_string(), "theme.toml".to_string()));
    let file = assert_reads_off_runtime(&manifest, source, get_file(State(state.clone()), path))
        .await
        .unwrap();
    assert_eq!(file.content.as_bytes(), source);

    let headers = operator_headers(&state).await;
    let write = Json(CardWrite {
        spec: Default::default(),
        css: String::new(),
    });
    let path = Path(("held".to_string(), "held-card".to_string()));
    let request = put_card(State(state), Extension(admin_auth()), headers, path, write);
    let written = assert_reads_off_runtime(&manifest, source, request)
        .await
        .unwrap();
    assert_eq!(written.key, "held-card");
    let manifest = std::fs::read_to_string(&manifest).unwrap();
    assert!(manifest.contains("sakka-card:held-card"));
}

/// Card, section and hero catalog reads and previews wait for the theme
/// manifest without holding the runtime thread.
#[cfg(unix)]
#[tokio::test]
async fn theme_catalog_reads_leave_the_runtime_thread_free() {
    use crate::api::themes::catalog::tests::project_state;
    use crate::test_fifo::assert_reads_off_runtime;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    let manifest = tmp.path().join("themes/vanilla-base/theme.toml");
    let source = std::fs::read(&manifest).unwrap();
    let name = || Path("vanilla-base".to_string());
    let pair = |key: &str| Path(("vanilla-base".to_string(), key.to_string()));
    let ok = |response: Response| assert_eq!(response.status(), axum::http::StatusCode::OK);

    let request = get_card_styles(State(state.clone()), name());
    let styles = assert_reads_off_runtime(&manifest, &source, request).await;
    assert!(styles.0.iter().any(|style| style.key == "glass"));
    let request = card_style_preview(State(state.clone()), pair("glass"));
    ok(assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap());
    let request = get_card(State(state.clone()), pair("glass"));
    let card = assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap();
    assert!(!card.0.spec.slots.is_empty());
    let body = Json(CardPreviewRequest {
        key: "glass".into(),
        spec: card.0.spec,
        css: String::new(),
    });
    let request = card_preview(State(state.clone()), name(), body);
    ok(assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap());
    let request = home_spaces_preview(State(state.clone()), name());
    let spaces = assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap();
    assert!(spaces.0.html.contains("home-spaces"));

    let request = get_section_styles(State(state.clone()), name());
    let sections = assert_reads_off_runtime(&manifest, &source, request).await;
    assert!(sections.0.iter().any(|style| style == "grid"));
    let request = section_style_preview(State(state.clone()), pair("grid"));
    ok(assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap());
    let request = get_section(State(state.clone()), pair("grid"));
    let section = assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap();
    let body = Json(SectionPreviewRequest {
        key: "grid".into(),
        spec: section.0.spec,
        css: String::new(),
    });
    let request = section_preview(State(state.clone()), name(), body);
    ok(assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap());

    let request = get_hero_styles(State(state.clone()), name());
    let heroes = assert_reads_off_runtime(&manifest, &source, request).await;
    assert!(heroes.0.iter().any(|(key, _)| key == "focus"));
    let request = get_hero_decorators(State(state.clone()), name());
    let decorators = assert_reads_off_runtime(&manifest, &source, request).await;
    assert!(decorators.0.iter().any(|(key, _)| key == "rune"));
    let request = hero_style_preview(State(state.clone()), pair("focus"));
    ok(assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap());
    let request = hero_decorator_preview(State(state.clone()), pair("rune"));
    ok(assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap());
    let body = Json(HeroPreviewBody {
        props: serde_json::json!({ "hero_style": "focus" }),
    });
    let request = hero_preview(State(state), name(), body);
    let hero = assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap();
    assert!(!hero.0.html.is_empty());
}

/// The manifest and token reads behind the token editor wait for the theme
/// manifest without holding the runtime thread.
#[cfg(unix)]
#[tokio::test]
async fn theme_token_reads_leave_the_runtime_thread_free() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::{operator_headers, project_state};
    use crate::api::themes::tokens::{self, ScopeQuery};
    use crate::test_fifo::assert_reads_off_runtime;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    let themes = tmp.path().join("themes");
    let manifest = themes.join("vanilla-base/theme.toml");
    let source = std::fs::read(&manifest).unwrap();
    let name = || Path("vanilla-base".to_string());
    let scope = || {
        axum::extract::Query(ScopeQuery {
            scope: "default".into(),
        })
    };

    let request = tokens::get_manifest(State(state.clone()), name());
    let read = assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap();
    assert!(read.0.editable.contains_key("color.paper"));
    let request = tokens::get_tokens(State(state.clone()), name(), scope());
    let read = assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap();
    assert!(read.0.values.contains_key("color.paper"));
    let headers = operator_headers(&state).await;
    let body = Json(serde_json::from_value(serde_json::json!({ "light": {} })).unwrap());
    let request = tokens::put_tokens(
        State(state.clone()),
        Extension(admin_auth()),
        headers,
        name(),
        scope(),
        body,
    );
    let saved = assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap();
    assert_eq!(saved.0.saved, 0);

    let request = {
        let (pool, themes) = (state.pool.clone(), themes.clone());
        async move { tokens::resolve_scope_css(&pool, &themes, "vanilla-base", "default").await }
    };
    let css = assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap();
    assert!(css.is_empty());
    let request = {
        let (pool, themes) = (state.pool.clone(), themes.clone());
        let site = crate::site_themes::SiteThemes {
            default: "vanilla-base".into(),
            homepage: "vanilla-base".into(),
        };
        async move { tokens::collect_theme_overrides(&pool, &themes, &site, "vanilla-base").await }
    };
    assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap();
}

/// The structure editor's manifest reads wait for the file without holding
/// the runtime thread.
#[cfg(unix)]
#[tokio::test]
async fn theme_structure_reads_leave_the_runtime_thread_free() {
    use crate::api::settings::tests_support::admin_auth;
    use crate::api::themes::catalog::tests::{operator_headers, project_state};
    use crate::api::themes::structure;
    use crate::api::themes::tokens::ScopeQuery;
    use crate::test_fifo::assert_reads_off_runtime;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = project_state(tmp.path()).await;
    let manifest = tmp.path().join("themes/vanilla-base/theme.toml");
    let source = std::fs::read(&manifest).unwrap();
    let name = || Path("vanilla-base".to_string());
    let scope = || {
        axum::extract::Query(ScopeQuery {
            scope: "default".into(),
        })
    };

    let request = structure::get_structure(State(state.clone()), name(), scope());
    let read = assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap();
    assert!(read.0.overrides.is_empty());
    let headers = operator_headers(&state).await;
    let body = Json(std::collections::BTreeMap::new());
    let request = structure::put_structure(
        State(state.clone()),
        Extension(admin_auth()),
        headers,
        name(),
        scope(),
        body,
    );
    let saved = assert_reads_off_runtime(&manifest, &source, request)
        .await
        .unwrap();
    assert_eq!(saved.0.saved, 0);
}
