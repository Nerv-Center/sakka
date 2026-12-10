use super::*;
use crate::api::settings_scoped::patch_space_settings;
use axum::http::StatusCode;
use tempfile::TempDir;

#[tokio::test]
async fn directory_batches_category_counts_without_disclosing_hidden_spaces() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin = create_user(&state, "owner", sakka_db::users::Role::Admin).await;
    let slug = create_space_as_admin(&state, admin, "circle-000").await;
    let base = sakka_db::spaces::get(&state.pool, &slug)
        .await
        .unwrap()
        .unwrap();
    for i in 1..302 {
        let mut row = base.clone();
        row.slug = format!("circle-{i:03}");
        row.name = row.slug.clone();
        row.visibility = match i {
            300 => "private",
            301 => "unlisted",
            _ => "public",
        }
        .parse()
        .unwrap();
        sakka_db::spaces::insert(&state.pool, &row).await.unwrap();
        for j in 0..(i % 3) {
            sakka_db::categories::insert(
                &state.pool,
                &sakka_db::categories::CategoryRow {
                    space: row.slug.clone(),
                    slug: format!("category-{j}"),
                    name: "Category".into(),
                    description: None,
                    icon: None,
                    color: None,
                    sort_order: j,
                },
            )
            .await
            .unwrap();
        }
    }
    let result = serde_json::to_value(
        list(
            State(state.clone()),
            HeaderMap::new(),
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        )
        .await
        .unwrap()
        .0,
    )
    .unwrap();
    let rows = result.as_array().unwrap();
    assert_eq!(rows.len(), 300);
    for (slug, expected) in [
        ("circle-000", 1),
        ("circle-002", 2),
        ("circle-003", 0),
        ("circle-299", 2),
    ] {
        let row = rows.iter().find(|r| r["slug"] == slug).unwrap();
        assert_eq!(row["category_count"], expected, "count for {slug}");
    }
    assert!(
        rows.iter()
            .all(|r| r["slug"] != "circle-300" && r["slug"] != "circle-301")
    );
    let detail = serde_json::to_value(
        get_one(
            State(state),
            Path("circle-002".into()),
            HeaderMap::new(),
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        )
        .await
        .unwrap()
        .0,
    )
    .unwrap();
    assert_eq!(detail["category_count"], 2);
}

/// Build a manifest-keyed PATCH body the way a real `patch_space_settings`
/// caller would — same shape as `settings_scoped.rs::http_tests::patch_body`.
fn patch_body(pairs: &[(&str, serde_json::Value)]) -> serde_json::Map<String, serde_json::Value> {
    let mut m = serde_json::Map::new();
    for (k, v) in pairs {
        m.insert((*k).to_string(), v.clone());
    }
    m
}

#[test]
fn check_card_source_allowlists_known_values() {
    // Known sources pass; empty (= clear) passes; unknown is rejected.
    assert!(check_card_source(Some("auto"), None).is_ok());
    assert!(check_card_source(Some("og"), None).is_ok());
    assert!(check_card_source(Some("video"), None).is_ok());
    assert!(check_card_source(Some("animation"), None).is_ok());
    assert!(check_card_source(Some(""), None).is_ok());
    assert!(check_card_source(None, None).is_ok());
    assert!(check_card_source(Some("garbage"), None).is_err());
    assert!(check_card_source(Some("OG"), None).is_err()); // case-sensitive
    // card_animation: empty (= clear) passes; a curated catalog id passes; an
    // unknown id is rejected.
    assert!(check_card_source(None, Some("")).is_ok());
    assert!(check_card_source(None, Some("aurora")).is_ok());
    assert!(check_card_source(None, Some("nonexistent-fx")).is_err());
}

async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
    let pool = sakka_db::test_support::pool().await;
    Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
}

async fn create_user(state: &AppState, username: &str, role: sakka_db::users::Role) -> i64 {
    let hash = crate::api::auth_core::hash_password("password12345").unwrap();
    sakka_db::users::create(&state.pool, username, &hash, role)
        .await
        .unwrap()
}

fn admin_auth(id: i64) -> AuthUser {
    AuthUser {
        id,
        username: "admin".to_string(),
        role: "admin".to_string(),
    }
}

fn user_auth(id: i64) -> AuthUser {
    AuthUser {
        id,
        username: "member".to_string(),
        role: "user".to_string(),
    }
}

/// Create a space via the create handler (as a system admin) and return the slug.
async fn create_space_as_admin(state: &Arc<AppState>, admin_id: i64, name: &str) -> String {
    create(
        State(state.clone()),
        Extension(admin_auth(admin_id)),
        creation_headers(&state.pool, admin_id).await,
        Json(CreateSpace {
            name: name.to_string(),
            description: None,
            theme: None,
            space_type: None,
            layout: None,
            sections: None,
            cover: None,
            cover_remix_id: None,
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
            visibility: None,
            default_visibility: None,
            default_license: None,
        }),
    )
    .await
    .expect("create space must succeed")
    .0
    .slug
}

/// The full `update` handler (system admin, used by the space editor) sets a
/// video cover for the highlight card, persists it, and clears it on empty.
#[tokio::test]
async fn update_sets_and_clears_cover_video() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
    let space = create_space_as_admin(&state, admin_id, "reel").await;
    std::fs::create_dir_all(tmp.path().join("media")).unwrap();
    std::fs::write(
        tmp.path().join("media/poster.jpg"),
        crate::compiler_process::tests::support::test_png(64, 64),
    )
    .unwrap();

    let resp = update(
        State(state.clone()),
        Extension(admin_auth(admin_id)),
        Path(space.clone()),
        Json(UpdateSpace {
            name: None,
            description: None,
            theme: None,
            space_type: None,
            layout: None,
            sections: None,
            cover: Some("poster.jpg".into()),
            cover_remix_id: None,
            cover_video: Some("loop.webm".into()),
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
            visibility: None,
            default_visibility: None,
            default_license: None,
            backend_name: None,
            git_remote: None,
        }),
    )
    .await
    .expect("update must succeed");
    assert_eq!(resp.0.cover_video.as_deref(), Some("loop.webm"));

    // Persisted on the row.
    let row = sakka_db::spaces::get(&state.pool, &space)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.cover_video.as_deref(), Some("loop.webm"));

    // An empty string clears the video but leaves the image cover (poster).
    let resp2 = update(
        State(state.clone()),
        Extension(admin_auth(admin_id)),
        Path(space.clone()),
        Json(UpdateSpace {
            name: None,
            description: None,
            theme: None,
            space_type: None,
            layout: None,
            sections: None,
            cover: None,
            cover_remix_id: None,
            cover_video: Some(String::new()),
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
            visibility: None,
            default_visibility: None,
            default_license: None,
            backend_name: None,
            git_remote: None,
        }),
    )
    .await
    .expect("clear update must succeed");
    assert_eq!(resp2.0.cover_video, None);
    assert_eq!(resp2.0.cover.as_deref(), Some("poster.jpg"));
}

// ── patch_space_settings tests (scoped API replacing update_settings) ──

#[tokio::test]
async fn space_admin_can_update_own_space_settings() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
    let space_slug = create_space_as_admin(&state, admin_id, "myspace").await;

    // Grant space-admin role to a regular user
    let sa_id = create_user(&state, "sa", sakka_db::users::Role::User).await;
    sakka_db::permissions::set(&state.pool, sa_id, &space_slug, "space-admin")
        .await
        .unwrap();

    let resp = patch_space_settings(
        State(state.clone()),
        Extension(user_auth(sa_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[
            ("name", serde_json::json!("Updated Name")),
            ("description", serde_json::json!("A new desc")),
            ("default_license", serde_json::json!("CC-BY-4.0")),
        ])),
    )
    .await
    .expect("space-admin update must succeed");

    assert_eq!(
        resp.0.settings.values["name"],
        serde_json::json!("Updated Name")
    );
    assert_eq!(
        resp.0.settings.values["description"],
        serde_json::json!("A new desc")
    );
    assert_eq!(
        resp.0.settings.values["default_license"],
        serde_json::json!("CC-BY-4.0")
    );
}

/// Presentation fields (layout, cover image/video) are settable by a PLAIN
/// space-admin through the narrow settings endpoint — they shape only this
/// space's own look. Regression for the gap where they were stranded on the
/// instance-admin-only space console.
#[tokio::test]
async fn space_admin_can_update_presentation() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
    let space_slug = create_space_as_admin(&state, admin_id, "lookbook").await;
    std::fs::create_dir_all(tmp.path().join("media")).unwrap();
    std::fs::write(
        tmp.path().join("media/poster.jpg"),
        crate::compiler_process::tests::support::test_png(64, 64),
    )
    .unwrap();

    let sa_id = create_user(&state, "sa-pres", sakka_db::users::Role::User).await;
    sakka_db::permissions::set(&state.pool, sa_id, &space_slug, "space-admin")
        .await
        .unwrap();

    let resp = patch_space_settings(
        State(state.clone()),
        Extension(user_auth(sa_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[
            ("layout", serde_json::json!("magazine")),
            ("cover", serde_json::json!("poster.jpg")),
            ("cover_video", serde_json::json!("loop.webm")),
        ])),
    )
    .await
    .expect("space-admin presentation update must succeed");

    assert_eq!(
        resp.0.settings.values["layout"],
        serde_json::json!("magazine")
    );
    assert_eq!(
        resp.0.settings.values["cover"],
        serde_json::json!("poster.jpg")
    );
    assert_eq!(
        resp.0.settings.values["cover_video"],
        serde_json::json!("loop.webm")
    );

    // null clears, matching the scoped API's clear-to-inherit convention
    // (the legacy handler used an empty string for the same outcome).
    let resp = patch_space_settings(
        State(state.clone()),
        Extension(user_auth(sa_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[("cover_video", serde_json::Value::Null)])),
    )
    .await
    .expect("clearing presentation must succeed");
    assert!(resp.0.settings.values.get("cover_video").is_none());
    assert_eq!(
        resp.0.settings.values["cover"],
        serde_json::json!("poster.jpg"),
        "untouched fields persist"
    );

    // A malicious media path is rejected at the boundary — the manifest's
    // `cover`/`cover_video` validate hook (ported from the legacy
    // handler's `validate_media_filename` call as part of this migration,
    // since the scoped write path had no equivalent check before this).
    let err = patch_space_settings(
        State(state.clone()),
        Extension(user_auth(sa_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[(
            "cover",
            serde_json::json!("../../etc/passwd"),
        )])),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::BAD_REQUEST);
}

/// Sections travel the space-admin settings endpoint: explicit list
/// persists, empty list clears back to the preset path. Regression — the
/// field used to exist only on the instance-admin console, so a space
/// admin's Portal editor would have had no write path (serde silently
/// dropping the unknown field).
#[tokio::test]
async fn space_admin_can_edit_sections() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
    let space_slug = create_space_as_admin(&state, admin_id, "frontpage").await;

    let sa_id = create_user(&state, "sa-sections", sakka_db::users::Role::User).await;
    sakka_db::permissions::set(&state.pool, sa_id, &space_slug, "space-admin")
        .await
        .unwrap();

    // Space starts on a named preset…
    let _ = patch_space_settings(
        State(state.clone()),
        Extension(user_auth(sa_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[("layout", serde_json::json!("magazine"))])),
    )
    .await
    .expect("preset update must succeed");

    let sections: Vec<Section> = serde_json::from_value(serde_json::json!([
        { "type": "masthead" },
        { "type": "post_grid", "limit": 6 },
    ]))
    .unwrap();
    let sections_json = serde_json::to_string(&sections).unwrap();

    // …then the editor saves explicit sections and clears the preset in
    // one call — null clears (the scoped API's convention; the legacy
    // handler used an empty string for the same outcome) — leaving a
    // single source of truth.
    let resp = patch_space_settings(
        State(state.clone()),
        Extension(user_auth(sa_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[
            ("sections", serde_json::json!(sections_json)),
            ("layout", serde_json::Value::Null),
        ])),
    )
    .await
    .expect("space-admin sections update must succeed");

    assert_eq!(
        resp.0.settings.values["sections"],
        serde_json::json!(sections_json),
        "sections round-trip through the PATCH response",
    );
    assert!(
        resp.0.settings.values.get("layout").is_none(),
        "explicit sections clear the preset"
    );

    // Persisted, not just echoed — reconstruct the typed SpaceInfo the
    // same way the deleted handler's own response did, off the freshly
    // re-fetched row.
    let row = sakka_db::spaces::get(&state.pool, &space_slug)
        .await
        .unwrap()
        .unwrap();
    let stored = row.sections_json.clone().expect("sections_json persisted");
    assert!(stored.contains("post_grid"));
    let info = space_info_from_row(row, None, 1, true);
    let got = info.sections.as_ref().expect("sections returned");
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].section_type, "masthead");
    assert_eq!(got[1].section_type, "post_grid");

    // null clears sections back to NULL (preset fallback path) — the
    // legacy handler special-cased an empty array for this same outcome;
    // the scoped API's only clearing mechanism is null (already proven
    // above for `layout`), so an empty-array PATCH instead persists a
    // literal `"[]"` rather than falling back to the preset.
    let resp = patch_space_settings(
        State(state.clone()),
        Extension(user_auth(sa_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[("sections", serde_json::Value::Null)])),
    )
    .await
    .expect("clearing sections must succeed");
    assert!(resp.0.settings.values.get("sections").is_none());
    let row = sakka_db::spaces::get(&state.pool, &space_slug)
        .await
        .unwrap()
        .unwrap();
    assert!(row.sections_json.is_none());
}

#[tokio::test]
async fn space_admin_can_set_card_identity_and_bad_values_rejected() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
    let space_slug = create_space_as_admin(&state, admin_id, "chapters").await;
    let sa_id = create_user(&state, "sa-card", sakka_db::users::Role::User).await;
    sakka_db::permissions::set(&state.pool, sa_id, &space_slug, "space-admin")
        .await
        .unwrap();

    // Valid: label + hex accent persist.
    let resp = patch_space_settings(
        State(state.clone()),
        Extension(user_auth(sa_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[
            ("card_label", serde_json::json!("Chapter 1")),
            ("accent_color", serde_json::json!("#21bc6b")),
        ])),
    )
    .await
    .expect("valid card identity must save");
    assert_eq!(
        resp.0.settings.values["card_label"],
        serde_json::json!("Chapter 1")
    );
    assert_eq!(
        resp.0.settings.values["accent_color"],
        serde_json::json!("#21bc6b")
    );

    // null clears (the scoped API's clear-to-inherit convention; the
    // legacy handler used an empty string for the same outcome).
    let resp = patch_space_settings(
        State(state.clone()),
        Extension(user_auth(sa_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[("accent_color", serde_json::Value::Null)])),
    )
    .await
    .expect("clear must save");
    assert!(resp.0.settings.values.get("accent_color").is_none());

    // Invalid hex rejected — the manifest's `accent_color` validate hook
    // (ported from the legacy handler's `check_card_identity` as part of
    // this migration).
    let err = patch_space_settings(
        State(state.clone()),
        Extension(user_auth(sa_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[(
            "accent_color",
            serde_json::json!("not-a-color"),
        )])),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::BAD_REQUEST);

    // Over-length label rejected — the manifest's `card_label` validate
    // hook (ported from the legacy handler's `check_card_identity` as
    // part of this migration).
    let err = patch_space_settings(
        State(state.clone()),
        Extension(user_auth(sa_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[(
            "card_label",
            serde_json::json!("x".repeat(41)),
        )])),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::BAD_REQUEST);
}

/// Every sections write path rejects invalid payloads. Regression —
/// SECTION_TYPES existed "for validation" but no handler consulted it,
/// so arbitrary type strings and unbounded props landed in sections_json.
#[tokio::test]
async fn sections_validation_guards_all_write_paths() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
    let space_slug = create_space_as_admin(&state, admin_id, "guarded").await;

    let unknown: Vec<Section> =
        serde_json::from_value(serde_json::json!([{ "type": "post_carousel" }])).unwrap();
    let unknown_json = serde_json::to_string(&unknown).unwrap();
    // The manifest's `sections` validate hook (upgraded from a
    // shape-only "is this a JSON array" check to the engine's own
    // `validate_sections` as part of this migration) is what catches
    // this now — previously the scoped PATCH endpoint had no equivalent
    // to `check_sections` and would have accepted this payload.
    let err = patch_space_settings(
        State(state.clone()),
        Extension(admin_auth(admin_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[("sections", serde_json::json!(unknown_json))])),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::BAD_REQUEST);

    let bad_limit: Vec<Section> =
        serde_json::from_value(serde_json::json!([{ "type": "post_grid", "limit": 0 }])).unwrap();
    let err = update(
        State(state.clone()),
        Extension(admin_auth(admin_id)),
        Path(space_slug.clone()),
        Json(UpdateSpace {
            name: None,
            description: None,
            theme: None,
            space_type: None,
            layout: None,
            sections: Some(bad_limit),
            cover: None,
            cover_remix_id: None,
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
            visibility: None,
            default_visibility: None,
            default_license: None,
            backend_name: None,
            git_remote: None,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::BAD_REQUEST);

    // Nothing was persisted by the rejected writes.
    let row = sakka_db::spaces::get(&state.pool, &space_slug)
        .await
        .unwrap()
        .unwrap();
    assert!(row.sections_json.is_none());
}

/// Every type in the catalog must be engine-known; posts/masthead/hero are
/// all offered, with engine-consumed fields only.
#[tokio::test]
async fn section_types_catalog_matches_engine_vocabulary() {
    let catalog = section_types().await.0;
    let names: Vec<&str> = catalog.iter().map(|t| t.name).collect();
    assert_eq!(names, vec!["posts", "masthead", "hero"]);
    for t in &catalog {
        assert!(
            sakka_content::content::space::SECTION_TYPES.contains(&t.name),
            "catalog type '{}' must be engine-known",
            t.name
        );
    }
    // Every field name in the catalog must be one the engine actually consumes.
    // This guards against typo'd magic strings in section_types() going unnoticed
    // (the engine reads them via props.get("...") with no compile-time tie).
    for t in &catalog {
        for f in &t.fields {
            assert!(
                matches!(
                    f.name,
                    "section_style" | "limit"                               // posts
                    | "hero_style" | "decorator" | "source" | "slugs"       // hero
                    | "top_bar" | "sidebar_bg" | "hero_image"
                    | "mascot_size" | "mascot_layer" | "mascot_anchor" | "mascot_flip"
                ),
                "catalog field '{}' on type '{}' is not engine-consumed",
                f.name,
                t.name
            );
        }
    }
    let posts = catalog.iter().find(|t| t.name == "posts").unwrap();
    let style = posts
        .fields
        .iter()
        .find(|f| f.name == "section_style")
        .unwrap();
    assert_eq!(style.field_type, "section_style");
    assert_eq!(style.default, Some(serde_json::json!("grid")));
    let masthead = catalog.iter().find(|t| t.name == "masthead").unwrap();
    assert!(masthead.fields.is_empty());
}

#[tokio::test]
async fn section_types_includes_hero() {
    let Json(defs) = section_types().await;
    let hero = defs.iter().find(|d| d.name == "hero").expect("hero type");
    let names: Vec<_> = hero.fields.iter().map(|f| f.name).collect();
    assert!(names.contains(&"hero_style"));
    assert!(names.contains(&"decorator"));
    assert!(names.contains(&"mascot_size"));
}

#[tokio::test]
async fn system_admin_can_update_space_settings() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
    let space_slug = create_space_as_admin(&state, admin_id, "adminspace").await;

    let resp = patch_space_settings(
        State(state.clone()),
        Extension(admin_auth(admin_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[("name", serde_json::json!("Admin Updated"))])),
    )
    .await
    .expect("system admin must be able to update space settings");

    assert_eq!(
        resp.0.settings.values["name"],
        serde_json::json!("Admin Updated")
    );
}

#[tokio::test]
async fn space_settings_update_clears_override_when_sent_null() {
    // Regression: sending `null` for default_license / default_visibility
    // must clear the existing DB override (set the column to NULL). The
    // legacy handler used an empty string for this same outcome
    // (`Some("")`); the scoped API's clearing mechanism is `null` instead
    // — the frontend adapter that still exposes the old field names
    // translates `''` to `null` before calling the scoped PATCH for
    // exactly this reason, so `null` is what a real save actually sends
    // today. Previously (legacy) the frontend omitted empty values
    // entirely (undefined → omitted by JSON.stringify), so the backend's
    // `if let Some(…)` branch never fired and the old value stayed in the
    // DB — this test originally pinned that the explicit-empty-string
    // case (as opposed to an omitted field) still clears.
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
    let space_slug = create_space_as_admin(&state, admin_id, "clear-test").await;

    // Seed the space with known override values.
    let mut row = sakka_db::spaces::get(&state.pool, &space_slug)
        .await
        .unwrap()
        .expect("space must exist after creation");
    row.default_license = Some("CC-BY-4.0".to_string());
    row.default_visibility = Some("unlisted".to_string());
    sakka_db::spaces::update(&state.pool, &space_slug, &row)
        .await
        .unwrap();

    // Grant space-admin to a regular user.
    let sa_id = create_user(&state, "sa-clear", sakka_db::users::Role::User).await;
    sakka_db::permissions::set(&state.pool, sa_id, &space_slug, "space-admin")
        .await
        .unwrap();

    // Call patch_space_settings with null — the backend must clear both columns.
    let _ = patch_space_settings(
        State(state.clone()),
        Extension(user_auth(sa_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[
            ("default_visibility", serde_json::Value::Null),
            ("default_license", serde_json::Value::Null),
        ])),
    )
    .await
    .expect("clearing overrides via null must succeed");

    // Re-fetch from DB: both columns must be None (cleared).
    let after = sakka_db::spaces::get(&state.pool, &space_slug)
        .await
        .unwrap()
        .expect("space must still exist after settings update");

    assert!(
        after.default_license.is_none(),
        "default_license must be cleared when sent as null; got {:?}",
        after.default_license,
    );
    assert!(
        after.default_visibility.is_none(),
        "default_visibility must be cleared when sent as null; got {:?}",
        after.default_visibility,
    );
}

#[tokio::test]
async fn space_settings_update_preserves_infra_fields() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
    let space_slug = create_space_as_admin(&state, admin_id, "infra-check").await;

    // Seed the infrastructure fields that the narrow endpoint must NOT touch.
    let mut row = sakka_db::spaces::get(&state.pool, &space_slug)
        .await
        .unwrap()
        .expect("space must exist after creation");
    row.git_remote = Some("origin-mirror".to_string());
    row.backend_name = Some("cdn-east".to_string());
    row.space_type = "wiki".to_string();
    row.cover = Some("hero.jpg".to_string());
    row.layout = Some("wide".to_string());
    sakka_db::spaces::update(&state.pool, &space_slug, &row)
        .await
        .unwrap();

    // Grant a regular user space-admin on this space.
    let sa_id = create_user(&state, "sa-infra", sakka_db::users::Role::User).await;
    sakka_db::permissions::set(&state.pool, sa_id, &space_slug, "space-admin")
        .await
        .unwrap();

    // The space-admin renames the space — nothing else.
    // We re-fetch from DB below, so the returned response is intentionally discarded.
    let _ = patch_space_settings(
        State(state.clone()),
        Extension(user_auth(sa_id)),
        Path(space_slug.clone()),
        Json(patch_body(&[("name", serde_json::json!("Renamed"))])),
    )
    .await
    .expect("space-admin settings update must succeed");

    // Re-fetch and verify: name changed, infra fields untouched.
    let after = sakka_db::spaces::get(&state.pool, &space_slug)
        .await
        .unwrap()
        .expect("space must still exist after settings update");

    assert_eq!(
        after.name, "Renamed",
        "name must be updated by narrow endpoint"
    );
    assert_eq!(
        after.git_remote.as_deref(),
        Some("origin-mirror"),
        "git_remote must not be wiped by narrow settings update"
    );
    assert_eq!(
        after.backend_name.as_deref(),
        Some("cdn-east"),
        "backend_name must not be wiped by narrow settings update"
    );
    assert_eq!(
        after.space_type, "wiki",
        "space_type must not be wiped by narrow settings update"
    );
    assert_eq!(
        after.cover.as_deref(),
        Some("hero.jpg"),
        "cover must not be wiped by narrow settings update"
    );
    assert_eq!(
        after.layout.as_deref(),
        Some("wide"),
        "layout must not be wiped by narrow settings update"
    );
}

fn space_with_default(name: &str, default_visibility: Option<&str>) -> CreateSpace {
    CreateSpace {
        name: name.to_string(),
        description: None,
        theme: None,
        space_type: None,
        layout: None,
        sections: None,
        cover: None,
        cover_remix_id: None,
        cover_video: None,
        card_label: None,
        accent_color: None,
        card_source: None,
        card_animation: None,
        visibility: None,
        default_visibility: default_visibility.map(str::to_string),
        default_license: None,
    }
}

fn default_update(default_visibility: &str) -> UpdateSpace {
    UpdateSpace {
        name: None,
        description: None,
        theme: None,
        space_type: None,
        layout: None,
        sections: None,
        cover: None,
        cover_remix_id: None,
        cover_video: None,
        card_label: None,
        accent_color: None,
        card_source: None,
        card_animation: None,
        visibility: None,
        default_visibility: Some(default_visibility.to_string()),
        default_license: None,
        backend_name: None,
        git_remote: None,
    }
}

async fn stored_default(state: &AppState, slug: &str) -> Option<String> {
    sakka_db::spaces::get(&state.pool, slug)
        .await
        .unwrap()
        .expect("space exists")
        .default_visibility
}

/// The space default feeds a new post's visibility, so the space editor's
/// create and update accept only public, unlisted or private. An empty value
/// means no default, as it already did on update.
#[tokio::test]
async fn space_default_visibility_accepts_only_the_three_values() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;

    for (n, value) in ["members", "Private", " public"].into_iter().enumerate() {
        let name = format!("refused-{n}");
        let Err(error) = create(
            State(state.clone()),
            Extension(admin_auth(admin_id)),
            creation_headers(&state.pool, admin_id).await,
            Json(space_with_default(&name, Some(value))),
        )
        .await
        else {
            panic!("create accepted default visibility {value:?}");
        };
        assert_eq!(error.0, StatusCode::BAD_REQUEST, "{value:?}");
        assert_eq!(
            error.1,
            "Default visibility must be public, unlisted or private"
        );
        assert!(
            !sakka_db::spaces::exists(&state.pool, &name).await.unwrap(),
            "create stored a space with default visibility {value:?}"
        );
    }
    let Json(cleared) = create(
        State(state.clone()),
        Extension(admin_auth(admin_id)),
        creation_headers(&state.pool, admin_id).await,
        Json(space_with_default("cleared", Some(""))),
    )
    .await
    .unwrap();
    assert_eq!(cleared.default_visibility, None);
    assert_eq!(stored_default(&state, "cleared").await, None);

    let space = create_space_as_admin(&state, admin_id, "defaults").await;
    for value in ["members", "Private"] {
        let Err(error) = update(
            State(state.clone()),
            Extension(admin_auth(admin_id)),
            Path(space.clone()),
            Json(default_update(value)),
        )
        .await
        else {
            panic!("update accepted default visibility {value:?}");
        };
        assert_eq!(error.0, StatusCode::BAD_REQUEST, "{value:?}");
    }
    assert_eq!(stored_default(&state, &space).await, None);
    for value in ["public", "unlisted", "private"] {
        let Json(info) = update(
            State(state.clone()),
            Extension(admin_auth(admin_id)),
            Path(space.clone()),
            Json(default_update(value)),
        )
        .await
        .unwrap();
        assert_eq!(info.default_visibility.as_deref(), Some(value));
        assert_eq!(stored_default(&state, &space).await.as_deref(), Some(value));
    }
    let Json(info) = update(
        State(state.clone()),
        Extension(admin_auth(admin_id)),
        Path(space.clone()),
        Json(default_update("")),
    )
    .await
    .unwrap();
    assert_eq!(info.default_visibility, None);
    assert_eq!(stored_default(&state, &space).await, None);
}
