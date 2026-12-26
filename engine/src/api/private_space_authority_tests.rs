//! Ordinary administration never confers authority over a private space.
mod administration;
use crate::api::rbac_http_test::{create_test_user, make_state, seed_space};
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use sakka_db::users::Role;
use tempfile::TempDir;
use tower::ServiceExt;

async fn request(
    app: axum::Router,
    token: Option<&str>,
    method: &str,
    path: &str,
    body: serde_json::Value,
) -> (StatusCode, String) {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json");
    if let Some(token) = token {
        req = req.header("cookie", format!("sakka_session={token}"));
    }
    let response = app
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    (
        status,
        String::from_utf8(
            to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap(),
    )
}

#[tokio::test]
async fn private_space_management_requires_explicit_space_admin() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    let (admin, admin_token) = create_test_user(&state.pool, "admin", Role::Admin).await;
    let (reader, reader_token) = create_test_user(&state.pool, "reader", Role::User).await;
    let (owner, owner_token) = create_test_user(&state.pool, "owner", Role::User).await;
    let (_, outsider) = create_test_user(&state.pool, "outsider", Role::User).await;
    sakka_db::permissions::set(&state.pool, reader, "vault", "reader")
        .await
        .unwrap();
    sakka_db::permissions::set(&state.pool, owner, "vault", "space-admin")
        .await
        .unwrap();
    let app = crate::api::router(state.clone());
    for token in [
        None,
        Some(outsider.as_str()),
        Some(admin_token.as_str()),
        Some(reader_token.as_str()),
    ] {
        for (method, path, body) in [
            (
                "GET",
                "/admin/spaces/vault/permissions".into(),
                serde_json::json!({}),
            ),
            (
                "PUT",
                format!("/admin/spaces/vault/permissions/{admin}"),
                serde_json::json!({"role":"reader"}),
            ),
            (
                "PATCH",
                "/settings/space/vault".into(),
                serde_json::json!({"visibility":"public"}),
            ),
            (
                "PUT",
                "/spaces/vault".into(),
                serde_json::json!({"visibility":"public"}),
            ),
            (
                "POST",
                "/admin/posts/vault/general/secret/share".into(),
                serde_json::json!({"ttl_hours":1}),
            ),
            (
                "POST",
                "/spaces/vault/invitations".into(),
                serde_json::json!({"role":"reader"}),
            ),
        ] {
            let (status, text) = request(app.clone(), token, method, &path, body).await;
            assert!(
                matches!(
                    status,
                    StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
                ),
                "{method} {path}: {status}: {text}"
            );
        }
    }
    assert!(
        sakka_db::permissions::get(&state.pool, admin, "vault")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        sakka_db::spaces::get(&state.pool, "vault")
            .await
            .unwrap()
            .unwrap()
            .visibility
            .as_str(),
        "private"
    );
    assert_eq!(
        request(
            app,
            Some(&owner_token),
            "GET",
            "/admin/spaces/vault/permissions",
            serde_json::json!({})
        )
        .await
        .0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn private_roster_and_trash_are_not_admin_discovery_surfaces() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    let (_, token) = create_test_user(&state.pool, "admin", Role::Admin).await;
    let (owner, _) = create_test_user(&state.pool, "owner", Role::User).await;
    sakka_db::permissions::set(&state.pool, owner, "vault", "space-admin")
        .await
        .unwrap();
    let trash = tmp.path().join(".trash/vault/general");
    std::fs::create_dir_all(&trash).unwrap();
    std::fs::write(
        trash.join("secret.typ"),
        "+++\ntitle = \"Private canary\"\ndate = \"2026-01-01\"\n+++\nsecret",
    )
    .unwrap();
    let app = crate::api::router(state.clone());
    assert_eq!(
        request(
            app.clone(),
            Some(&token),
            "GET",
            "/spaces/vault/members",
            serde_json::json!({})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    for path in ["/trash", "/admin/spaces", "/spaces", "/admin/invitations"] {
        let (_, body) = request(
            app.clone(),
            Some(&token),
            "GET",
            path,
            serde_json::json!({}),
        )
        .await;
        assert!(!body.contains("Private canary"), "{path}: {body}");
        assert!(!body.contains("\"slug\":\"vault\""), "{path}: {body}");
    }
    let (status, _) = request(
        app,
        Some(&token),
        "POST",
        "/admin/invitations",
        serde_json::json!({"scope_type":"space","scope_value":"vault"}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn private_authoring_ticket_requires_membership_even_for_admin() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    let (_, token) = create_test_user(&state.pool, "admin", Role::Admin).await;
    let (status, _) = request(
        crate::api::router(state),
        Some(&token),
        "POST",
        "/auth/lsp-ticket",
        serde_json::json!({"space":"vault"}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn upgrade_reports_private_spaces_without_assigning_an_owner() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "orphan", "private").await;
    seed_space(&state.pool, tmp.path(), "public", "public").await;
    let (admin, _) = create_test_user(&state.pool, "admin", Role::Admin).await;
    assert_eq!(
        sakka_db::permissions::private_spaces_without_admins(&state.pool)
            .await
            .unwrap(),
        vec!["orphan"]
    );
    assert!(
        sakka_db::permissions::get(&state.pool, admin, "orphan")
            .await
            .unwrap()
            .is_none()
    );
    sakka_db::permissions::set(&state.pool, admin, "orphan", "space-admin")
        .await
        .unwrap();
    assert!(
        sakka_db::permissions::private_spaces_without_admins(&state.pool)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_private_space_whose_only_admin_is_disabled_is_reported() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    let (first, _) = create_test_user(&state.pool, "first", Role::User).await;
    let (second, _) = create_test_user(&state.pool, "second", Role::User).await;
    for user in [first, second] {
        sakka_db::permissions::set(&state.pool, user, "vault", "space-admin")
            .await
            .unwrap();
    }
    for (disabled, reported) in [(first, vec![]), (second, vec!["vault"])] {
        sqlx::query("UPDATE users SET disabled = TRUE WHERE id = $1")
            .bind(disabled)
            .execute(&state.pool)
            .await
            .unwrap();
        assert_eq!(
            sakka_db::permissions::private_spaces_without_admins(&state.pool)
                .await
                .unwrap(),
            reported
        );
    }
}

#[tokio::test]
async fn invitation_pagination_and_counts_exclude_private_scopes() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    let (admin, token) = create_test_user(&state.pool, "admin", Role::Admin).await;
    for (scope, value, key) in [
        ("space", Some("vault"), "private-invite"),
        ("post", Some("vault/general/secret"), "private-post-invite"),
        ("site", None, "site-invite"),
    ] {
        sakka_db::invitations::create(
            &state.pool,
            &sakka_db::invitations::CreateParams {
                token_hash: key,
                email: None,
                role: "reader",
                invited_by: None,
                issuer: sakka_db::invitations::Issuer::GlobalToken,
                ttl_secs: 3600,
                identity_type: None,
                identity_value: None,
                scope_type: scope,
                scope_value: value,
                max_uses: 1,
                theme: None,
                message: None,
            },
        )
        .await
        .unwrap();
    }
    let app = crate::api::router(state.clone());
    let (status, body) = request(
        app.clone(),
        Some(&token),
        "GET",
        "/admin/invitations?limit=1",
        serde_json::json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let body: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["counts"]["active"], 1);
    assert_eq!(body["invitations"][0]["token_hash"], "site-invite");
    sakka_db::permissions::set(&state.pool, admin, "vault", "space-admin")
        .await
        .unwrap();
    let (_, body) = request(
        app,
        Some(&token),
        "GET",
        "/admin/invitations?limit=1",
        serde_json::json!({}),
    )
    .await;
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap()["counts"]["active"],
        3
    );
}
