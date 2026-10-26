//! Router fixtures for admin controls.
use super::*;

// ── POST /home-sections/render ─────────────────────────────────────────────────

/// Recursively copy a directory tree (src → dst). Used to seed the themes
/// directory from the scaffold fixture without an external crate dependency.
#[cfg(test)]
fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &dst.join(entry.file_name()))?;
        } else {
            std::fs::copy(entry.path(), dst.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// Anonymous caller → 401 on POST /home-sections/render.
#[tokio::test]
async fn render_home_endpoint_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = router(state);
    let resp = app
        .oneshot(post_request(
            "/home-sections/render",
            None,
            serde_json::json!({"sections":[],"nav_links":[],"header":{},"footer":{"text":""},"theme":"vanilla-base","mode":"light"}),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// Authenticated non-admin user → 403 on POST /home-sections/render.
#[tokio::test]
async fn render_home_endpoint_non_admin_gets_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "render-nonadmin", sakka_db::users::Role::User).await;
    let app = router(state);
    let resp = app
        .oneshot(post_request(
            "/home-sections/render",
            Some(&token),
            serde_json::json!({"sections":[],"nav_links":[],"header":{},"footer":{"text":""},"theme":"vanilla-base","mode":"light"}),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

/// Admin → 200 with a `{ "token": "..." }` response from POST /home-sections/render.
///
/// Seeds the themes directory from the scaffold fixture so `render_home_preview`
/// can load the vanilla-base templates required by the handler.
#[tokio::test]
async fn render_home_endpoint_admin_returns_token() {
    let tmp = TempDir::new().unwrap();

    // Seed the scaffold themes so TemplateEngine::load can find vanilla-base.
    let scaffold_themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scaffold/themes");
    copy_dir_recursive(&scaffold_themes, &tmp.path().join("themes")).expect("copy scaffold themes");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "render-admin", sakka_db::users::Role::Admin).await;
    let app = router(state);

    let resp = app
        .oneshot(post_request(
            "/home-sections/render",
            Some(&token),
            serde_json::json!({
                "sections": [{"type": "spaces", "card_style": "minimal"}],
                "nav_links": [],
                "header": {},
                "footer": {"text": ""},
                "theme": "vanilla-base",
                "mode": "dark"
            }),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let v: serde_json::Value = serde_json::from_slice(&body).expect("valid JSON");
    assert!(
        v["token"].as_str().is_some(),
        "admin must receive a preview token; got: {v}",
    );
}
#[tokio::test]
async fn customization_policy_admin_round_trips_through_http() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "custom-space", "public").await;
    let (admin_id, admin_token) = create_test_user(
        &state.pool,
        "custom-policy-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let mut space = sakka_db::spaces::get(&state.pool, "custom-space")
        .await
        .unwrap()
        .unwrap();
    space.description = Some("keep this appearance".into());
    sakka_db::spaces::update(&state.pool, "custom-space", &space)
        .await
        .unwrap();
    let app = router(state.clone());

    let default_resp = app
        .clone()
        .oneshot(get_request(
            "/admin/spaces/custom-space/customization-policy",
            Some(&admin_token),
        ))
        .await
        .unwrap();
    assert_eq!(default_resp.status(), StatusCode::OK);
    let default_body: serde_json::Value =
        serde_json::from_slice(&body_bytes(default_resp).await).unwrap();
    assert_eq!(
        default_body,
        serde_json::json!({ "allow_space_admins": true })
    );

    let put_resp = app
        .clone()
        .oneshot(put_request(
            "/admin/spaces/custom-space/customization-policy",
            Some(&admin_token),
            serde_json::json!({ "allow_space_admins": false }),
        ))
        .await
        .unwrap();
    assert_eq!(put_resp.status(), StatusCode::OK);
    let put_body: serde_json::Value = serde_json::from_slice(&body_bytes(put_resp).await).unwrap();
    assert_eq!(put_body, serde_json::json!({ "allow_space_admins": false }));

    let stored_resp = app
        .oneshot(get_request(
            "/admin/spaces/custom-space/customization-policy",
            Some(&admin_token),
        ))
        .await
        .unwrap();
    assert_eq!(stored_resp.status(), StatusCode::OK);
    let stored_body: serde_json::Value =
        serde_json::from_slice(&body_bytes(stored_resp).await).unwrap();
    assert_eq!(
        stored_body,
        serde_json::json!({ "allow_space_admins": false })
    );

    let stored_space = sakka_db::spaces::get(&state.pool, "custom-space")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        stored_space.description.as_deref(),
        Some("keep this appearance")
    );
    let audit = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
    let entry = audit
        .iter()
        .find(|entry| entry.action == sakka_db::audit::actions::SPACE_CUSTOMIZATION_POLICY_UPDATE)
        .expect("customization policy write must be audited");
    assert_eq!(entry.user_id, Some(admin_id));
    assert_eq!(entry.resource_id.as_deref(), Some("custom-space"));
    assert!(entry.detail.as_deref().unwrap_or("").contains("false"));
}

#[tokio::test]
async fn invite_policy_admin_get_returns_effective_ceiling() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "invite-space", "public").await;
    let (_, admin_token) = create_test_user(
        &state.pool,
        "invite-policy-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::INVITE_ROLE_CEILING,
        "author",
    )
    .await
    .unwrap();
    let app = router(state);

    let response = app
        .oneshot(get_request(
            "/admin/spaces/invite-space/invite-policy",
            Some(&admin_token),
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = serde_json::from_slice(&body_bytes(response).await).unwrap();
    assert_eq!(body, serde_json::json!({ "role_ceiling": "author" }));
}

#[tokio::test]
async fn space_admin_cannot_read_or_change_instance_owned_space_policies() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "policy-space", "public").await;
    let (user_id, token) = create_test_user(
        &state.pool,
        "policy-space-admin",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, user_id, "policy-space", "space-admin").await;
    let app = router(state);

    let requests = [
        get_request(
            "/admin/spaces/policy-space/customization-policy",
            Some(&token),
        ),
        put_request(
            "/admin/spaces/policy-space/customization-policy",
            Some(&token),
            serde_json::json!({ "allow_space_admins": false }),
        ),
        get_request("/admin/spaces/policy-space/invite-policy", Some(&token)),
        put_request(
            "/admin/spaces/policy-space/invite-policy",
            Some(&token),
            serde_json::json!({ "role_ceiling": "author" }),
        ),
    ];

    for request in requests {
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn customization_policy_missing_space_and_wrong_type_are_rejected() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "typed-space", "public").await;
    let (_, token) = create_test_user(
        &state.pool,
        "typed-policy-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let app = router(state);

    let missing = app
        .clone()
        .oneshot(get_request(
            "/admin/spaces/missing/customization-policy",
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let wrong_type = app
        .oneshot(put_request(
            "/admin/spaces/typed-space/customization-policy",
            Some(&token),
            serde_json::json!({ "allow_space_admins": "false" }),
        ))
        .await
        .unwrap();
    assert_eq!(wrong_type.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn locked_space_admin_keeps_space_settings_read_access() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "read-only-space", "private").await;
    let (user_id, token) = create_test_user(
        &state.pool,
        "read-only-space-admin",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, user_id, "read-only-space", "space-admin").await;
    sakka_db::settings::set(
        &state.pool,
        &sakka_db::settings::space_customization_key("read-only-space"),
        "false",
    )
    .await
    .unwrap();

    let response = router(state)
        .oneshot(get_request("/settings/space/read-only-space", Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn admin_space_inventory_lists_private_targets_without_granting_member_discovery() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    for (slug, visibility) in [
        ("inventory-public", "public"),
        ("inventory-unlisted", "unlisted"),
        ("inventory-private", "private"),
    ] {
        seed_space(&state.pool, tmp.path(), slug, visibility).await;
    }
    let (_, admin_token) =
        create_test_user(&state.pool, "inventory-admin", sakka_db::users::Role::Admin).await;
    let (_, ordinary_token) =
        create_test_user(&state.pool, "inventory-user", sakka_db::users::Role::User).await;
    let app = router(state);

    let admin_response = app
        .clone()
        .oneshot(get_request("/admin/spaces", Some(&admin_token)))
        .await
        .unwrap();
    assert_eq!(admin_response.status(), StatusCode::OK);
    let mut inventory: Vec<serde_json::Value> =
        serde_json::from_slice(&body_bytes(admin_response).await).unwrap();
    inventory.sort_by(|a, b| a["slug"].as_str().cmp(&b["slug"].as_str()));
    assert_eq!(
        inventory,
        vec![
            serde_json::json!({"slug": "inventory-private", "name": "inventory-private"}),
            serde_json::json!({"slug": "inventory-public", "name": "inventory-public"}),
            serde_json::json!({"slug": "inventory-unlisted", "name": "inventory-unlisted"}),
        ]
    );

    let ordinary_response = app
        .clone()
        .oneshot(get_request("/admin/spaces", Some(&ordinary_token)))
        .await
        .unwrap();
    assert_eq!(ordinary_response.status(), StatusCode::FORBIDDEN);

    let anonymous_response = app
        .oneshot(get_request("/admin/spaces", None))
        .await
        .unwrap();
    assert_eq!(anonymous_response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn robots_preview_returns_effective_flags_for_default_and_preset_policies() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, admin_token) = create_test_user(
        &state.pool,
        "robots-preview-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let app = router(state.clone());

    let cases = [
        (
            "standard",
            serde_json::json!({
                "seo_index": true, "ai_robots": true, "ai_403": false,
                "ai_x_robots": true, "honeypot": false, "tarpit": false,
            }),
        ),
        (
            "open",
            serde_json::json!({
                "seo_index": true, "ai_robots": false, "ai_403": false,
                "ai_x_robots": false, "honeypot": false, "tarpit": false,
            }),
        ),
        (
            "restrictive",
            serde_json::json!({
                "seo_index": true, "ai_robots": true, "ai_403": true,
                "ai_x_robots": true, "honeypot": true, "tarpit": false,
            }),
        ),
        (
            "lockdown",
            serde_json::json!({
                "seo_index": false, "ai_robots": true, "ai_403": true,
                "ai_x_robots": true, "honeypot": true, "tarpit": true,
            }),
        ),
    ];

    for (policy, expected_flags) in cases {
        if policy != "standard" {
            sakka_db::settings::set(&state.pool, sakka_db::settings::CRAWLER_POLICY, policy)
                .await
                .unwrap();
        }
        let response = app
            .clone()
            .oneshot(get_request(
                "/admin/crawlers/robots-preview",
                Some(&admin_token),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body: serde_json::Value = serde_json::from_slice(&body_bytes(response).await).unwrap();
        assert_eq!(body["policy"], policy);
        assert_eq!(body["effective"], expected_flags);
        assert!(
            body["robots_txt"]
                .as_str()
                .is_some_and(|text| !text.is_empty())
        );
    }
}

#[tokio::test]
async fn robots_preview_custom_policy_returns_saved_flags_and_missing_key_defaults() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, admin_token) = create_test_user(
        &state.pool,
        "robots-preview-custom-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    for (key, value) in [
        (sakka_db::settings::CRAWLER_POLICY, "custom"),
        (sakka_db::settings::CRAWLER_SEO_INDEX, "false"),
        (sakka_db::settings::CRAWLER_AI_403, "true"),
        (sakka_db::settings::CRAWLER_TARPIT, "true"),
    ] {
        sakka_db::settings::set(&state.pool, key, value)
            .await
            .unwrap();
    }

    let response = router(state)
        .oneshot(get_request(
            "/admin/crawlers/robots-preview",
            Some(&admin_token),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = serde_json::from_slice(&body_bytes(response).await).unwrap();
    assert_eq!(body["policy"], "custom");
    assert_eq!(
        body["effective"],
        serde_json::json!({
            "seo_index": false,
            "ai_robots": true,
            "ai_403": true,
            "ai_x_robots": true,
            "honeypot": false,
            "tarpit": true,
        })
    );
    assert!(
        body["robots_txt"]
            .as_str()
            .is_some_and(|text| text.contains("Disallow: /"))
    );
}
