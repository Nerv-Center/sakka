//! Regression coverage for portal settings, section validation and home previews.

use super::*;
use axum::response::IntoResponse;
use tempfile::TempDir;

async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
    let pool = sakka_db::test_support::pool().await;
    Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
}

fn theme_q(theme: Option<&str>) -> axum::extract::Query<ThemeQuery> {
    axum::extract::Query(ThemeQuery {
        theme: theme.map(String::from),
    })
}

fn admin_actor() -> Extension<AuthUser> {
    Extension(AuthUser {
        id: 0,
        username: "global-test-admin".into(),
        role: "admin".into(),
    })
}

async fn operator_actor(state: &AppState) -> (Extension<AuthUser>, HeaderMap) {
    let user_id = sakka_db::users::create(
        &state.pool,
        "home-sections-test-operator",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    let headers = crate::api::settings_scoped::test_headers_for(state, user_id).await;
    (
        Extension(AuthUser {
            id: user_id,
            username: "home-sections-test-operator".into(),
            role: "admin".into(),
        }),
        headers,
    )
}

#[tokio::test]
async fn invalid_nav_links_cannot_partially_update_sections() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // A fresh PostgreSQL database stores the default sections and a fresh
    // SQLite database stores none, so the test starts from its own value.
    sakka_db::settings::set(&state.pool, sakka_db::settings::HOME_SECTIONS, "[]")
        .await
        .unwrap();
    let error = update_portal_config(
        State(state.clone()),
        admin_actor(),
        HeaderMap::new(),
        theme_q(None),
        Json(UpdatePortalConfig {
            sections: Some(vec![serde_json::json!({"type": "spaces"})]),
            nav_links: Some(serde_json::json!({"not": "an array"})),
            header: None,
            footer: None,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(error.status(), axum::http::StatusCode::BAD_REQUEST);
    assert_eq!(
        sakka_db::settings::get(&state.pool, sakka_db::settings::HOME_SECTIONS)
            .await
            .unwrap()
            .as_deref(),
        Some("[]")
    );
}

async fn preview_html(state: Arc<AppState>, token: String) -> String {
    let response =
        crate::api::preview_handler::get_preview(State(state), axum::extract::Path(token))
            .await
            .into_response();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    assert_eq!(
        response.headers()[axum::http::header::CACHE_CONTROL],
        "no-store"
    );
    let html = axum::body::to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    String::from_utf8(html.to_vec()).unwrap()
}

/// The Portal editor's tabs write to the instance settings the BUILD
/// reads — regression for the dead Header/Footer tabs (they wrote
/// theme-keyed rows nothing consumed) and for nav links being lost on a
/// homepage theme switch.
#[tokio::test]
async fn portal_config_round_trips_through_instance_settings() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let _ = update_portal_config(
        State(state.clone()), admin_actor(), HeaderMap::new(), theme_q(None),
        Json(UpdatePortalConfig {
            sections: Some(vec![serde_json::json!({"type": "spaces"})]),
            nav_links: Some(serde_json::json!([{"label": "Docs", "url": "/docs"}])),
            header: Some(serde_json::json!({"logo_url": "logo.png", "logo_position": "right", "logo_size": "small", "show_title": "false"})),
            footer: Some(serde_json::json!({"text": "made with sakka"})),
        }),
    ).await.expect("portal update must succeed");

    // GET echoes it back...
    let Json(cfg) = get_portal_config(State(state.clone()), theme_q(None))
        .await
        .unwrap();
    assert_eq!(cfg.nav_links[0]["label"], "Docs");
    assert_eq!(cfg.header.logo_url, "logo.png");
    assert_eq!(cfg.header.show_title, "false");
    assert_eq!(cfg.footer.text, "made with sakka");

    // ...and the BUILD sees the same values (the live store).
    let ov = sakka_db::settings::get_site_overrides(&state.pool)
        .await
        .unwrap();
    assert_eq!(ov.logo_url.as_deref(), Some("logo.png"));
    assert_eq!(ov.footer_text.as_deref(), Some("made with sakka"));
    assert_eq!(ov.show_title, Some(false));
    assert_eq!(
        sakka_db::settings::home_sections(&state.pool).await,
        r#"[{"type":"spaces"}]"#,
    );
}

/// Settings -> Branding (web/src/pages/settings/BrandingSettings.vue) is
/// now the only writer of header/footer; HomeSectionsPage.vue's save()
/// stopped sending them. That's only safe because the write path treats
/// an absent header/footer as leave-unchanged rather than reset-to-empty
/// — this pins that guarantee down as a regression test.
#[tokio::test]
async fn update_omitting_header_and_footer_leaves_previously_saved_values_untouched() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // First write sets header + footer (as Settings -> Branding does).
    let _ = update_portal_config(
        State(state.clone()), admin_actor(), HeaderMap::new(), theme_q(None),
        Json(UpdatePortalConfig {
            sections: None,
            nav_links: None,
            header: Some(serde_json::json!({"logo_url": "logo.png", "logo_position": "right", "logo_size": "small", "show_title": "false"})),
            footer: Some(serde_json::json!({"text": "made with sakka"})),
        }),
    ).await.expect("first update must succeed");

    // Second write (the portal editor's save path today) sends sections
    // + nav_links only — header/footer both absent.
    let _ = update_portal_config(
        State(state.clone()),
        admin_actor(),
        HeaderMap::new(),
        theme_q(None),
        Json(UpdatePortalConfig {
            sections: Some(vec![serde_json::json!({"type": "spaces"})]),
            nav_links: Some(serde_json::json!([{"label": "Docs", "url": "/docs"}])),
            header: None,
            footer: None,
        }),
    )
    .await
    .expect("second update must succeed");

    let Json(cfg) = get_portal_config(State(state), theme_q(None))
        .await
        .unwrap();
    assert_eq!(
        cfg.header.logo_url, "logo.png",
        "header must survive an update that omits it"
    );
    assert_eq!(cfg.header.logo_position, "right");
    assert_eq!(cfg.header.show_title, "false");
    assert_eq!(
        cfg.footer.text, "made with sakka",
        "footer must survive an update that omits it"
    );
    // The fields that WERE sent on the second write did apply.
    assert_eq!(cfg.nav_links[0]["label"], "Docs");
}

/// Portal data is instance-scoped: the legacy `?theme=` param changes
/// nothing (switching the homepage theme must not lose nav links).
#[tokio::test]
async fn theme_param_is_ignored() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let _ = update_portal_config(
        State(state.clone()),
        admin_actor(),
        HeaderMap::new(),
        theme_q(Some("zine")),
        Json(UpdatePortalConfig {
            sections: None,
            nav_links: Some(serde_json::json!([{"label": "A", "url": "/a"}])),
            header: None,
            footer: None,
        }),
    )
    .await
    .unwrap();

    let Json(a) = get_portal_config(State(state.clone()), theme_q(Some("zine")))
        .await
        .unwrap();
    let Json(b) = get_portal_config(State(state.clone()), theme_q(Some("terminal")))
        .await
        .unwrap();
    let Json(c) = get_portal_config(State(state.clone()), theme_q(None))
        .await
        .unwrap();
    assert_eq!(a.nav_links, b.nav_links);
    assert_eq!(b.nav_links, c.nav_links);
    assert_eq!(a.nav_links[0]["label"], "A");
}

#[tokio::test]
async fn update_rejects_bad_sections_and_nav_links() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = update_portal_config(
        State(state.clone()),
        admin_actor(),
        HeaderMap::new(),
        theme_q(None),
        Json(UpdatePortalConfig {
            sections: Some(vec![serde_json::json!({"type": "bogus"})]),
            nav_links: None,
            header: None,
            footer: None,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);

    let err = update_portal_config(
        State(state),
        admin_actor(),
        HeaderMap::new(),
        theme_q(None),
        Json(UpdatePortalConfig {
            sections: None,
            nav_links: Some(serde_json::json!({"not": "an array"})),
            header: None,
            footer: None,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

#[test]
fn home_hero_type_def_exposes_catalog_fields() {
    let defs = section_type_defs();
    let hero = defs.iter().find(|d| d.name == "hero").expect("hero type");
    let names: Vec<&str> = hero.fields.iter().map(|f| f.name).collect();
    assert!(names.contains(&"hero_style"));
    assert!(names.contains(&"decorator"));
    assert!(names.contains(&"source"));
    assert!(names.contains(&"mascot_size"));
    assert!(
        !names.contains(&"slugs"),
        "home hero has no picked-by-slug source"
    );
    let source = hero.fields.iter().find(|f| f.name == "source").unwrap();
    assert_eq!(source.options, vec!["spaces", "recent"]);
}

#[test]
fn home_validate_rejects_bad_hero_source_and_mascot() {
    let bad_source = vec![serde_json::json!({"type":"hero","source":"picked"})];
    assert!(
        validate_sections(&bad_source).is_err(),
        "picked is not a home source"
    );
    let bad_mascot = vec![serde_json::json!({"type":"hero","mascot_size":"huge"})];
    assert!(validate_sections(&bad_mascot).is_err());
    let ok = vec![
        serde_json::json!({"type":"hero","source":"recent","mascot_size":"xl","sidebar_bg":"solid"}),
    ];
    assert!(validate_sections(&ok).is_ok());
}

#[test]
fn home_validate_rejects_out_of_range_hero_limit() {
    let zero = vec![serde_json::json!({"type":"hero","source":"spaces","limit":0})];
    assert!(
        validate_sections(&zero).is_err(),
        "limit 0 is below the 1..=100 bound"
    );
    let over = vec![serde_json::json!({"type":"hero","source":"spaces","limit":101})];
    assert!(
        validate_sections(&over).is_err(),
        "limit 101 is above the 1..=100 bound"
    );
    let ok = vec![serde_json::json!({"type":"hero","source":"spaces","limit":50})];
    assert!(
        validate_sections(&ok).is_ok(),
        "limit 50 is within the 1..=100 bound"
    );
}

/// `preview_home` (the "server preview" button) must enforce the same
/// section cap as the write paths and the render-to-token endpoint before
/// ever rendering. Regression — `preview_home` skipped `validate_sections`
/// entirely, so an authenticated admin could drive an unbounded synchronous
/// render with an arbitrarily long sections list. The cap is checked before
/// the project loads, so this needs no scaffold.
#[tokio::test]
async fn preview_endpoint_rejects_too_many_sections() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let sections: Vec<serde_json::Value> = (0..21)
        .map(|_| serde_json::json!({ "type": "spaces" }))
        .collect();
    let err = preview_home(
        State(state),
        admin_actor(),
        HeaderMap::new(),
        theme_q(None),
        Json(UpdateSections { sections }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

/// Without `validate_sections`, a CSS-injection `bg_color` would reach
/// the rendered server preview.
#[tokio::test]
async fn preview_endpoint_rejects_malformed_bg_color() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let sections = vec![serde_json::json!({
        "type": "spaces", "bg_color": "red;position:fixed"
    })];
    let err = preview_home(
        State(state),
        admin_actor(),
        HeaderMap::new(),
        theme_q(None),
        Json(UpdateSections { sections }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn preview_home_returns_retrievable_html_without_mutating_public_output() {
    let tmp = TempDir::new().unwrap();
    crate::commands::init(tmp.path(), Some("Preview Test".into())).unwrap();
    let public = tmp.path().join("public");
    std::fs::create_dir_all(&public).unwrap();
    let homepage = public.join("index.html");
    let legacy_preview = public.join("_home-preview.html");
    std::fs::write(&homepage, "published homepage").unwrap();
    std::fs::write(&legacy_preview, "existing public preview").unwrap();
    let state = make_state(tmp.path()).await;

    let (actor, headers) = operator_actor(&state).await;
    let Json(result) = preview_home(
        State(state.clone()),
        actor.clone(),
        headers.clone(),
        theme_q(None),
        Json(UpdateSections {
            sections: vec![serde_json::json!({ "type": "spaces" })],
        }),
    )
    .await
    .expect("server preview must render successfully");

    assert!(
        std::fs::read_to_string(&homepage).unwrap() == "published homepage",
        "server preview must not overwrite the published homepage"
    );
    assert!(
        std::fs::read_to_string(&legacy_preview).unwrap() == "existing public preview",
        "server preview must not overwrite files in public output"
    );
    let json = serde_json::to_value(result).unwrap();
    let token = json["token"]
        .as_str()
        .expect("server preview must return a token");
    let html = preview_html(state, token.to_string()).await;
    assert!(
        html.contains(r#"data-scope="homepage""#),
        "token serves the production home template"
    );
}

/// The server-side Portal preview renders the PRODUCTION home template
/// ("home.html") — "exactly what visitors see". Regression for the preview
/// rendering a non-existent "test-home.html" and 500ing instead.
#[tokio::test]
async fn preview_home_renders_the_production_home_template() {
    let tmp = TempDir::new().unwrap();
    // A full scaffold project: preview_home reloads themes + content from
    // project_dir, so the temp must carry both.
    crate::commands::init(tmp.path(), Some("Preview Test".into())).unwrap();
    std::fs::create_dir_all(tmp.path().join("public")).unwrap();
    let state = make_state(tmp.path()).await;

    let (actor, headers) = operator_actor(&state).await;
    let Json(response) = preview_home(
        State(state.clone()),
        actor.clone(),
        headers.clone(),
        theme_q(None),
        Json(UpdateSections {
            sections: vec![serde_json::json!({ "type": "spaces" })],
        }),
    )
    .await
    .expect("server preview must render home.html, not a missing test-home.html");

    assert!(
        !tmp.path().join("public/_home-preview.html").exists(),
        "server preview must not create a public preview file"
    );
    let html = preview_html(state, response.token).await;
    assert!(
        html.contains(r#"data-scope="homepage""#),
        "preview must be the production homepage render",
    );
}

/// `render_home` only ever renders `home.html` through the HOME theme's
/// own engine — card data and the catalog read theme manifests directly
/// from disk, not through the TemplateEngine. This endpoint used to load
/// `graph.unique_themes()` (every space's theme, site-wide) strictly, so
/// a completely unrelated space's broken or dangling theme 500'd the
/// home preview even though `render_home` never touched it. Regression:
/// a second space assigned to a theme with no directory on disk at all
/// must not stop the home preview from rendering.
#[tokio::test]
async fn preview_home_survives_an_unrelated_dangling_theme() {
    let tmp = TempDir::new().unwrap();
    crate::commands::init(tmp.path(), Some("Preview Test".into())).unwrap();
    std::fs::create_dir_all(tmp.path().join("public")).unwrap();

    // A second space assigned to a theme that doesn't exist on disk at
    // all. Not the home theme, so render_home never touches it directly
    // — it was only ever reachable through the old unique_themes() scan.
    let broken_space = tmp.path().join("content").join("elsewhere");
    std::fs::create_dir_all(&broken_space).unwrap();
    std::fs::write(
        broken_space.join("_space.toml"),
        "name = \"Elsewhere\"\ntheme = \"ghost\"\n",
    )
    .unwrap();

    let state = make_state(tmp.path()).await;

    let (actor, headers) = operator_actor(&state).await;
    let Json(response) = preview_home(
        State(state.clone()),
        actor.clone(),
        headers.clone(),
        theme_q(None),
        Json(UpdateSections {
            sections: vec![serde_json::json!({ "type": "spaces" })],
        }),
    )
    .await
    .expect("an unrelated space's dangling theme must not fail the home preview");

    assert!(
        !tmp.path().join("public/_home-preview.html").exists(),
        "server preview must not create a public preview file"
    );
    let html = preview_html(state, response.token).await;
    assert!(
        html.contains(r#"data-scope="homepage""#),
        "preview must still be the production homepage render:\n{html}"
    );
}

/// Render both homepage previews of `sections` and return their HTML: the
/// Portal editor's live frame and the server preview it opens in a tab.
async fn home_previews(state: &Arc<AppState>, sections: Vec<serde_json::Value>) -> [String; 2] {
    let (actor, headers) = operator_actor(&state).await;
    let Json(server) = preview_home(
        State(state.clone()),
        actor.clone(),
        headers.clone(),
        theme_q(None),
        Json(UpdateSections {
            sections: sections.clone(),
        }),
    )
    .await
    .expect("server preview renders");
    let Json(live) = render_home_endpoint(
        State(state.clone()),
        actor,
        headers,
        Json(RenderHome {
            sections,
            nav_links: vec![],
            header: serde_json::Value::Null,
            footer: serde_json::Value::Null,
            theme: String::new(),
            mode: "light".into(),
        }),
    )
    .await
    .expect("live preview renders");
    [
        preview_html(state.clone(), live.token).await,
        preview_html(state.clone(), server.token).await,
    ]
}

/// Previews run with an opaque origin, where the new-post button can only
/// fail: it called the API from origin `null`.
#[tokio::test]
async fn home_previews_leave_out_the_new_post_button() {
    let tmp = TempDir::new().unwrap();
    crate::commands::init(tmp.path(), Some("Preview Test".into())).unwrap();
    std::fs::create_dir_all(tmp.path().join("public")).unwrap();
    let state = make_state(tmp.path()).await;

    for html in home_previews(&state, vec![serde_json::json!({ "type": "spaces" })]).await {
        assert!(html.contains(r#"data-scope="homepage""#));
        assert!(!html.contains("sakka-fab.js"), "{html}");
    }
}

/// Spaces created in the admin exist only as database rows. The previews read
/// `_space.toml` files instead of the rows the published homepage is built
/// from, so they showed slugs as names, badged every space a blog and listed
/// private spaces.
#[tokio::test]
async fn home_previews_list_spaces_as_the_published_homepage_does() {
    let tmp = TempDir::new().unwrap();
    crate::commands::init(tmp.path(), Some("Preview Test".into())).unwrap();
    std::fs::create_dir_all(tmp.path().join("public")).unwrap();
    let state = make_state(tmp.path()).await;
    for (slug, name, space_type, visibility) in [
        ("release-notes", "Release notes", "blog", "public"),
        ("field-guide", "Field guide", "wiki", "public"),
        ("team-handbook", "Team handbook", "wiki", "private"),
    ] {
        std::fs::create_dir_all(tmp.path().join("content").join(slug).join("general")).unwrap();
        sakka_db::spaces::insert(
            &state.pool,
            &sakka_db::spaces::SpaceRow {
                slug: slug.into(),
                name: name.into(),
                description: None,
                theme: None,
                space_type: space_type.into(),
                layout: None,
                sections_json: None,
                cover: None,
                cover_remix_id: None,
                visibility: visibility.parse().unwrap(),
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
            },
        )
        .await
        .unwrap();
    }

    for html in home_previews(&state, vec![serde_json::json!({ "type": "spaces" })]).await {
        assert!(html.contains(">Release notes<"), "display name:\n{html}");
        assert!(!html.contains(">release-notes<"), "slug as name:\n{html}");
        assert!(
            html.contains(r#"href="/wikis/field-guide/""#),
            "a wiki is listed as a wiki:\n{html}"
        );
        assert!(
            !html.contains("team-handbook") && !html.contains("Team handbook"),
            "a private space is listed:\n{html}"
        );
    }
}

#[test]
fn validate_rejects_malformed_bg_color() {
    let bad = vec![serde_json::json!({"type":"spaces","bg_color":"red;position:fixed"})];
    assert!(
        validate_sections(&bad).is_err(),
        "CSS-injection bg_color must be rejected"
    );
    let hex = vec![serde_json::json!({"type":"spaces","bg_color":"#1a2b3c"})];
    assert!(validate_sections(&hex).is_ok(), "a hex color is allowed");
    let named = vec![serde_json::json!({"type":"text","bg_color":"rebeccapurple"})];
    assert!(
        validate_sections(&named).is_ok(),
        "a CSS named color is allowed"
    );
}

/// `home.html` interpolates `section.sticky_height` raw into an inline
/// `style="min-height:{{ sticky_height }};"` — Tera's autoescape does not
/// cover `; : ( )`, so an unconstrained value is a stored-CSS-injection
/// vector on the public home page. Only a bare CSS length may pass.
#[test]
fn validate_rejects_malformed_sticky_height() {
    let bad = vec![serde_json::json!({
        "type": "spaces", "sticky": true,
        "sticky_height": "200vh;position:fixed;inset:0"
    })];
    assert!(
        validate_sections(&bad).is_err(),
        "CSS-injection sticky_height must be rejected"
    );
    for good in ["200vh", "640px", "50%"] {
        let ok = vec![serde_json::json!({
            "type": "spaces", "sticky": true, "sticky_height": good
        })];
        assert!(validate_sections(&ok).is_ok(), "'{good}' must be accepted");
    }
}

/// `bg_image` is not currently populated from this JSON by the renderer
/// (`sakka_content::render::pages` hardcodes it to `None`), but
/// `home.html` already interpolates `section.bg_image` raw into
/// `background-image:url('/media/{{ bg_image }}')` — the same
/// raw-into-`style` sink `sticky_height` and `bg_color` reach. Validate it
/// now, at the write boundary, so it can't ship unguarded the day it's
/// wired up (mirrors the `background_image` guard in
/// `sakka_content::content::space::validate_sections` for the identical
/// pattern on space landing pages).
#[test]
fn validate_rejects_css_injection_in_bg_image() {
    let bad = vec![serde_json::json!({
        "type": "spaces",
        "bg_image": "x');position:fixed;inset:0;background:red;--x:url('"
    })];
    assert!(
        validate_sections(&bad).is_err(),
        "CSS-injection bg_image must be rejected"
    );
    let ok = vec![serde_json::json!({"type":"spaces","bg_image":"cover.jpg"})];
    assert!(
        validate_sections(&ok).is_ok(),
        "a plain filename is allowed"
    );
}

/// The render-to-token preview endpoint enforces the same section cap as the
/// write paths: validate_sections runs before any rendering. Regression —
/// the endpoint skipped validation, so an admin could drive an unbounded
/// synchronous render with an arbitrarily long sections list. The cap is
/// checked before the project loads, so this needs no scaffold.
#[tokio::test]
async fn render_endpoint_rejects_too_many_sections() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let sections: Vec<serde_json::Value> = (0..21)
        .map(|_| serde_json::json!({ "type": "spaces" }))
        .collect();
    let err = render_home_endpoint(
        State(state),
        admin_actor(),
        HeaderMap::new(),
        Json(RenderHome {
            sections,
            nav_links: vec![],
            header: serde_json::Value::Null,
            footer: serde_json::Value::Null,
            theme: String::new(),
            mode: "light".into(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

/// The field schema carries the editor's grouping contract: purpose groups,
/// segmented-control hints, collapsible groups, and conditional visibility -
/// and fields that opt into none of it serialize WITHOUT the new keys, so
/// the payload stays what older clients expect.
#[test]
fn hero_field_schema_carries_groups_and_conditions() {
    let defs = section_type_defs();
    let hero = defs.iter().find(|d| d.name == "hero").unwrap();
    let json = serde_json::to_value(&hero.fields).unwrap();
    let fields = json.as_array().unwrap();
    let by_name = |n: &str| fields.iter().find(|f| f["name"] == n).unwrap();

    assert_eq!(by_name("hero_image")["group"], "Mascot");
    assert_eq!(by_name("hero_image")["collapsible"], true);
    assert_eq!(by_name("mascot_size")["control"], "segmented");
    assert_eq!(by_name("source")["group"], "Content");
    assert_eq!(by_name("top_bar")["group"], "Band");

    // Ungrouped fields serialize without any of the new keys.
    for key in ["group", "control", "hint", "show_when", "collapsible"] {
        assert!(
            by_name("hero_style").get(key).is_none(),
            "hero_style must not carry {key}"
        );
    }

    // Shared layout fields: Band group + the conditional scroll distance.
    let layout = serde_json::to_value(layout_fields()).unwrap();
    let sticky_h = layout
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "sticky_height")
        .unwrap();
    assert_eq!(sticky_h["group"], "Band");
    assert_eq!(sticky_h["show_when"]["field"], "sticky");
    assert_eq!(sticky_h["show_when"]["eq"], true);
}

// ── Posts section merge (recent_posts + featured_posts -> posts+source) ──

/// The editor catalog exposes one "posts" type with a source toggle, not
/// two separate legacy types — count/space only make sense while
/// source="recent", slugs only while source="featured".
#[test]
fn posts_type_def_replaces_the_legacy_pair_with_a_source_toggle() {
    let defs = section_type_defs();
    assert!(
        defs.iter().any(|d| d.name == "posts"),
        "the merged posts type must be in the catalog"
    );
    assert!(
        !defs.iter().any(|d| d.name == "recent_posts"),
        "recent_posts is no longer a distinct editor type"
    );
    assert!(
        !defs.iter().any(|d| d.name == "featured_posts"),
        "featured_posts is no longer a distinct editor type"
    );

    let posts = defs.iter().find(|d| d.name == "posts").unwrap();
    let names: Vec<&str> = posts.fields.iter().map(|f| f.name).collect();
    for expected in ["source", "layout", "title", "count", "space", "slugs"] {
        assert!(
            names.contains(&expected),
            "posts fields must include {expected}"
        );
    }

    let by_name = |n: &str| posts.fields.iter().find(|f| f.name == n).unwrap();

    let source = by_name("source");
    assert_eq!(source.label, "Source");
    assert_eq!(source.field_type, "select");
    assert_eq!(source.default, Some(serde_json::json!("recent")));
    assert_eq!(source.options, vec!["recent", "featured"]);

    // count/space only apply while source="recent"; slugs only while source="featured".
    for recent_only in ["count", "space"] {
        let sw = by_name(recent_only)
            .show_when
            .as_ref()
            .unwrap_or_else(|| panic!("{recent_only} needs show_when"));
        assert_eq!(sw.field, "source");
        assert_eq!(sw.eq, serde_json::json!("recent"));
    }
    let slugs_sw = by_name("slugs")
        .show_when
        .as_ref()
        .expect("slugs needs show_when");
    assert_eq!(slugs_sw.field, "source");
    assert_eq!(slugs_sw.eq, serde_json::json!("featured"));

    // title has no show_when: it's shared by both sources.
    assert!(
        by_name("title").show_when.is_none(),
        "title applies to both sources"
    );
}

/// `recent_posts`/`featured_posts` are retired from the editor's type
/// catalog but never retired as a stored/written shape — any existing
/// homepage config and any raw API writer keeps validating forever.
#[test]
fn valid_types_accepts_posts_and_keeps_legacy_names_valid_forever() {
    for t in ["posts", "recent_posts", "featured_posts"] {
        let sections = vec![serde_json::json!({"type": t})];
        assert!(
            validate_sections(&sections).is_ok(),
            "'{t}' must remain a valid section type"
        );
    }
}

/// `posts.source` is validated at the write boundary the same way hero's
/// own `source` field already is (`str_enum` above) — an invalid value
/// is rejected with a 400 instead of only being caught by the render-side
/// clamp (`resolve_home_sections` in `sakka-content`, which still clamps
/// defensively regardless: belt and braces). The legacy `recent_posts`/
/// `featured_posts` names never carry an explicit `source` in normal use
/// — it's implied by the type name — so a stray `source` key on one of
/// them is never validated; `resolve_home_sections` only reads `source`
/// for the `"posts"` type, so it would be inert there anyway.
#[test]
fn home_validate_rejects_bad_posts_source_but_leaves_legacy_names_unvalidated() {
    let bad = vec![serde_json::json!({"type":"posts","source":"bogus"})];
    assert!(
        validate_sections(&bad).is_err(),
        "an invalid posts source must be rejected"
    );

    let recent = vec![serde_json::json!({"type":"posts","source":"recent"})];
    assert!(
        validate_sections(&recent).is_ok(),
        "source:\"recent\" is valid"
    );
    let featured = vec![serde_json::json!({"type":"posts","source":"featured","slugs":[]})];
    assert!(
        validate_sections(&featured).is_ok(),
        "source:\"featured\" is valid"
    );

    let legacy_recent = vec![serde_json::json!({"type":"recent_posts","source":"bogus"})];
    assert!(
        validate_sections(&legacy_recent).is_ok(),
        "recent_posts never validates a source field"
    );
    let legacy_featured = vec![serde_json::json!({"type":"featured_posts","source":"bogus"})];
    assert!(
        validate_sections(&legacy_featured).is_ok(),
        "featured_posts never validates a source field"
    );
}

#[test]
fn normalize_legacy_posts_converts_both_legacy_shapes_and_carries_fields() {
    let input = vec![
        serde_json::json!({"type":"recent_posts","count":3,"space":"blog","layout":"list","bg_color":"#fff"}),
        serde_json::json!({"type":"featured_posts","title":"Staff Picks","slugs":["a/b/c"],"layout":"masonry"}),
    ];
    let out = normalize_legacy_posts(input);

    assert_eq!(out[0]["type"], "posts");
    assert_eq!(out[0]["source"], "recent");
    assert_eq!(out[0]["count"], 3, "recent_posts fields carry through");
    assert_eq!(out[0]["space"], "blog");
    assert_eq!(out[0]["layout"], "list");
    assert_eq!(out[0]["bg_color"], "#fff");

    assert_eq!(out[1]["type"], "posts");
    assert_eq!(out[1]["source"], "featured");
    assert_eq!(
        out[1]["title"], "Staff Picks",
        "featured_posts fields carry through"
    );
    assert_eq!(out[1]["slugs"][0], "a/b/c");
    assert_eq!(out[1]["layout"], "masonry");
}

#[test]
fn normalize_legacy_posts_passes_through_stored_posts_and_other_types_unchanged() {
    let input = vec![
        serde_json::json!({"type":"posts","source":"featured","slugs":["x/y/z"]}),
        serde_json::json!({"type":"spaces","card_style":"chapter"}),
        serde_json::json!({"type":"hero","source":"spaces"}),
    ];
    let out = normalize_legacy_posts(input.clone());
    assert_eq!(
        out, input,
        "a stored \"posts\" section, and unrelated types, must pass through byte-identical"
    );
}

/// End-to-end: a homepage saved before this feature (legacy-typed
/// sections stored) reads back through the editor's GET endpoint as the
/// merged shape. Stored data itself is untouched — this is a response-only
/// transform (the editor writes the new shape back on its own save).
#[tokio::test]
async fn get_home_sections_normalizes_legacy_stored_sections() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (actor, headers) = operator_actor(&state).await;

    let _ = update_home_sections(
        State(state.clone()), actor, headers, theme_q(None),
        Json(UpdateSections { sections: vec![
            serde_json::json!({"type":"recent_posts","count":3,"space":"blog","layout":"list"}),
            serde_json::json!({"type":"featured_posts","title":"Staff Picks","slugs":["a/b/c"]}),
        ] }),
    ).await.expect("seeding legacy sections must succeed: recent_posts/featured_posts stay valid");

    let Json(resp) = get_home_sections(State(state.clone()), theme_q(None))
        .await
        .unwrap();
    assert_eq!(resp.sections[0]["type"], "posts");
    assert_eq!(resp.sections[0]["source"], "recent");
    assert_eq!(resp.sections[0]["count"], 3);
    assert_eq!(resp.sections[0]["space"], "blog");
    assert_eq!(resp.sections[1]["type"], "posts");
    assert_eq!(resp.sections[1]["source"], "featured");
    assert_eq!(resp.sections[1]["title"], "Staff Picks");

    // The stored row itself was never rewritten by the GET. (Keys
    // serialize alphabetically — serde_json::Value's map is a BTreeMap
    // in this workspace, not insertion-ordered.)
    assert_eq!(
        sakka_db::settings::home_sections(&state.pool).await,
        r#"[{"count":3,"layout":"list","space":"blog","type":"recent_posts"},{"slugs":["a/b/c"],"title":"Staff Picks","type":"featured_posts"}]"#,
    );
}

/// Same normalization, through `GET /api/portal/config` — the two GET
/// endpoints must agree on shape since both read the same stored row.
#[tokio::test]
async fn get_portal_config_normalizes_legacy_stored_sections() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (actor, headers) = operator_actor(&state).await;

    let _ = update_home_sections(
        State(state.clone()),
        actor,
        headers,
        theme_q(None),
        Json(UpdateSections {
            sections: vec![serde_json::json!({"type":"recent_posts"})],
        }),
    )
    .await
    .unwrap();

    let Json(cfg) = get_portal_config(State(state), theme_q(None))
        .await
        .unwrap();
    assert_eq!(cfg.sections[0]["type"], "posts");
    assert_eq!(cfg.sections[0]["source"], "recent");
}
