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

#[tokio::test]
async fn crawler_observation_audit_is_visible_but_unknown_crawler_events_stay_restricted() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (admin, token) = create_test_user(&state.pool, "crawler-auditor", Role::Admin).await;
    for (action, resource_id, detail) in [
        (
            "crawler.observation",
            None,
            r#"{"reason":"requests","counts":{"requests":3,"documents":1,"bytes":128,"concurrent":0}}"#,
        ),
        (
            "crawler.unknown",
            None,
            r#"{"document":"vault/general/private-canary"}"#,
        ),
        (
            "crawler.observation",
            Some("vault/general/private-canary"),
            r#"{"reason":"requests"}"#,
        ),
    ] {
        sakka_db::audit::log(
            &state.pool,
            Some(admin),
            action,
            Some("crawler"),
            resource_id,
            Some(detail),
            Some("203.0.113.20"),
        )
        .await
        .unwrap();
    }

    let app = crate::api::router(state);
    for path in [
        "/admin/audit?limit=1".to_string(),
        format!("/admin/audit/user/{admin}?limit=1"),
    ] {
        let (status, body) = request(
            app.clone(),
            Some(&token),
            "GET",
            &path,
            serde_json::json!({}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let entries: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(entries.as_array().unwrap().len(), 1, "{path}: {body}");
        assert_eq!(entries[0]["action"], "crawler.observation");
        let detail: serde_json::Value =
            serde_json::from_str(entries[0]["detail"].as_str().unwrap()).unwrap();
        assert_eq!(detail["counts"]["requests"], 3);
        assert!(!body.contains("private-canary"), "{path}: {body}");
    }
}

#[tokio::test]
async fn logs_leave_out_private_space_events_in_entries_total_and_totals() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    let (_, outsider) = create_test_user(&state.pool, "logs-outsider", Role::Admin).await;
    let (owner, member) = create_test_user(&state.pool, "logs-owner", Role::Admin).await;
    sakka_db::permissions::set(&state.pool, owner, "vault", "space-admin")
        .await
        .unwrap();
    for (action, kind, id, detail) in [
        ("user.login", "user", "logs-owner", None),
        ("post.update", "post", "vault/general/secret", None),
        (
            "invite.create",
            "invitation",
            "private-invite",
            Some(r#"{"space":"vault","email":"private@example.test"}"#),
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
    let app = crate::api::router(state);
    let path = "/admin/logs?category=audit&days=1&totals=1";
    let read = |token: String| {
        let app = app.clone();
        async move {
            let (status, body) =
                request(app, Some(&token), "GET", path, serde_json::json!({})).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            serde_json::from_str::<serde_json::Value>(&body).unwrap()
        }
    };
    let out = read(outsider).await;
    let mem = read(member).await;
    for marker in ["vault/general/secret", "private@example.test"] {
        assert!(!out.to_string().contains(marker), "{out}");
        assert!(mem.to_string().contains(marker), "{mem}");
    }
    for field in ["/total", "/totals/audit"] {
        let count = |body: &serde_json::Value| body.pointer(field).unwrap().as_i64().unwrap();
        assert_eq!(count(&mem) - count(&out), 2);
    }
}

#[tokio::test]
async fn logs_audit_total_equals_the_rows_its_pages_return() {
    use crate::api::rbac_http_test::seed_post_with_file;
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(&state.pool, "logs-reader", Role::Admin).await;
    let (other, _) = create_test_user(&state.pool, "logs-writer", Role::User).await;
    seed_space(&state.pool, tmp.path(), "blog", "public").await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    for (space, slug) in [
        ("blog", "live"),
        ("blog", "draft"),
        ("blog", "gone"),
        ("vault", "secret"),
        ("blog", "second"),
        ("blog", "third"),
    ] {
        if slug != "gone" {
            seed_post_with_file(
                &state.pool,
                tmp.path(),
                space,
                "news",
                slug,
                other,
                slug == "draft",
                "public",
            )
            .await;
        }
        let id = format!("{space}/news/{slug}");
        sakka_db::audit::log(
            &state.pool,
            Some(other),
            "post.update",
            Some("post"),
            Some(&id),
            None,
            None,
        )
        .await
        .unwrap();
    }
    let app = crate::api::router(state);
    let base = "/admin/logs?category=audit&days=1&limit=2&q=post.update";
    let mut path = base.to_string();
    let mut ids = Vec::new();
    for _ in 0..3 {
        let (status, text) = request(
            app.clone(),
            Some(&token),
            "GET",
            &path,
            serde_json::json!({}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{text}");
        let page: serde_json::Value = serde_json::from_str(&text).unwrap();
        if ids.is_empty() {
            assert_eq!(page["total"], 3);
        }
        for row in page["entries"].as_array().unwrap() {
            ids.push(row["audit"]["resource_id"].as_str().unwrap().to_owned());
        }
        let Some(cursor) = page["next_cursor"].as_str() else {
            break;
        };
        path = format!(
            "{base}&list={}&cursor={cursor}",
            page["list"].as_str().unwrap()
        );
    }
    ids.sort();
    assert_eq!(
        ids,
        ["blog/news/live", "blog/news/second", "blog/news/third"]
    );
}
