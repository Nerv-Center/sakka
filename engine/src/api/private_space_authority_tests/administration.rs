//! Alternate configuration and audit routes obey the same private-space boundary.
use super::*;

#[tokio::test]
async fn generic_theme_configuration_requires_operator() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (admin, token) = create_test_user(&state.pool, "config-admin", Role::Admin).await;
    let app = crate::api::router(state.clone());
    let path = "/theme-configs/component/example";
    let body = serde_json::json!({"color":"red"});
    assert_eq!(
        request(app.clone(), Some(&token), "PUT", path, body.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert!(
        sakka_db::theme_configs::get(&state.pool, "vanilla-base", "component", "example")
            .await
            .unwrap()
            .is_none()
    );
    sakka_db::operators::grant(&state.pool, admin)
        .await
        .unwrap();
    assert_eq!(
        request(app, Some(&token), "PUT", path, body).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn private_theme_assignments_are_hidden_and_require_membership() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    std::fs::create_dir_all(tmp.path().join("themes/review-fixture")).unwrap();
    sakka_db::theme_assignments::set(&state.pool, "space.vault", "review-fixture")
        .await
        .unwrap();
    let (admin, token) = create_test_user(&state.pool, "assignment-admin", Role::Admin).await;
    let app = crate::api::router(state.clone());
    let (_, visible) = request(
        app.clone(),
        Some(&token),
        "GET",
        "/theme-assignments",
        serde_json::json!({}),
    )
    .await;
    assert!(
        !visible.contains("space.vault"),
        "private scope leaked: {visible}"
    );
    let body = serde_json::json!({"scope":"space.vault","theme_slug":"review-fixture"});
    for operator in [false, true] {
        if operator {
            sakka_db::operators::grant(&state.pool, admin)
                .await
                .unwrap();
        }
        assert_eq!(
            request(
                app.clone(),
                Some(&token),
                "PUT",
                "/theme-assignments",
                body.clone()
            )
            .await
            .0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            request(
                app.clone(),
                Some(&token),
                "DELETE",
                "/theme-assignments/space.vault",
                serde_json::json!({})
            )
            .await
            .0,
            StatusCode::NOT_FOUND
        );
    }
    sakka_db::permissions::set(&state.pool, admin, "vault", "space-admin")
        .await
        .unwrap();
    assert_eq!(
        request(app.clone(), Some(&token), "PUT", "/theme-assignments", body)
            .await
            .0,
        StatusCode::OK
    );
    let (_, visible) = request(
        app,
        Some(&token),
        "GET",
        "/theme-assignments",
        serde_json::json!({}),
    )
    .await;
    assert!(visible.contains("space.vault"));
}

#[tokio::test]
async fn general_audit_filters_private_references_before_pagination() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    let (_, outsider) = create_test_user(&state.pool, "audit-outsider", Role::Admin).await;
    let (owner, member) = create_test_user(&state.pool, "audit-owner", Role::Admin).await;
    sakka_db::permissions::set(&state.pool, owner, "vault", "space-admin")
        .await
        .unwrap();
    for (action, kind, id, detail) in [
        ("user.login", "user", "audit-owner", None),
        ("post.update", "post", "vault/general/secret", None),
        (
            "invite.create",
            "invitation",
            "private-invite",
            Some(
                r#"{"space":"vault","email":"private@example.test","message":"Private invitation"}"#,
            ),
        ),
    ] {
        sakka_db::audit::log(
            &state.pool,
            Some(owner),
            action,
            Some(kind),
            Some(id),
            detail,
            None,
        )
        .await
        .unwrap();
    }
    let app = crate::api::router(state.clone());
    for path in [
        "/admin/audit?limit=1".to_string(),
        format!("/admin/audit/user/{owner}?limit=1"),
        "/admin/audit/resource?type=post&id=vault%2Fgeneral%2Fsecret".into(),
    ] {
        let (status, body) = request(
            app.clone(),
            Some(&outsider),
            "GET",
            &path,
            serde_json::json!({}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            !body.contains("vault") && !body.contains("private@example.test"),
            "private audit leaked: {body}"
        );
        if !path.contains("resource") {
            assert!(
                body.contains("user.login"),
                "filter must precede pagination: {body}"
            );
        }
    }
    let (_, body) = request(
        app.clone(),
        Some(&member),
        "GET",
        "/admin/audit",
        serde_json::json!({}),
    )
    .await;
    assert!(body.contains("vault/general/secret") && body.contains("private@example.test"));
    sakka_db::spaces::delete(&state.pool, "vault")
        .await
        .unwrap();
    seed_space(&state.pool, tmp.path(), "vault", "public").await;
    let (_, body) = request(
        app,
        Some(&outsider),
        "GET",
        "/admin/audit",
        serde_json::json!({}),
    )
    .await;
    assert!(
        !body.contains("vault/general/secret"),
        "replacement space inherited old private audit"
    );
}
