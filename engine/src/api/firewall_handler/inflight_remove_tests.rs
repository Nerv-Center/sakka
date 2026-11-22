//! Rule deletions must complete before a later administrator revocation.

#![cfg(feature = "sqlite")]

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use serde_json::json;
use std::sync::Arc;
use tower::ServiceExt;

async fn make_file_firewall_state(path: &std::path::Path) -> Arc<crate::serve::AppState> {
    std::fs::write(
        path.join("sakka.toml"),
        b"title = \"Firewall Test\"\nbase_url = \"http://localhost:8080\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(path.join("content")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let firewall_pool = sakka_db::firewall::init(path).await.unwrap();
    let base = crate::serve::test_app_state(path, pool).await;
    Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("rbac-test-token").unwrap()),
        firewall_pool,
        ..base
    })
}

async fn held_delete_orders_before_password_change(table: &str, ip: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let state = make_file_firewall_state(tmp.path()).await;
    let (_, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        &format!("firewall-delete-{table}-admin"),
        sakka_db::users::Role::Admin,
    )
    .await;
    if table == "allowlist" {
        {
            let mut writer = sakka_db::test_support::rule_writer(&state.pool).await;
            sakka_db::firewall::allow_add(&mut writer, &state.firewall_pool, ip, "synthetic allow")
                .await
                .unwrap();
            writer.commit().await.unwrap();
        }
    } else {
        {
            let mut writer = sakka_db::test_support::rule_writer(&state.pool).await;
            sakka_db::firewall::block_add(&mut writer, &state.firewall_pool, ip, "synthetic block")
                .await
                .unwrap();
            writer.commit().await.unwrap();
        }
    }

    let mut lock = state.firewall_pool.acquire().await.unwrap();
    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut *lock)
        .await
        .unwrap();
    let app = crate::api::router(state.clone());
    let path = format!("/admin/firewall/{table}/{ip}");
    let held_request = Request::builder()
        .method("DELETE")
        .uri(&path)
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held_request).await.unwrap() }
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(
        !held.is_finished(),
        "DELETE must wait for the firewall write lock"
    );
    // The main test database has one connection. A guarded DELETE holds it
    // while waiting on the separate firewall database; the vulnerable route
    // leaves it free. Observe that ordering before starting password change.
    // The write queue is per process, so the DELETE may first wait behind a
    // write from another test, including the other table's run of this one.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut guard_acquired = false;
    while tokio::time::Instant::now() < deadline {
        if tokio::time::timeout(std::time::Duration::from_millis(50), state.pool.acquire())
            .await
            .is_err()
        {
            guard_acquired = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let mut password = tokio::spawn({
        let app = app.clone();
        let session = session.clone();
        async move {
            app.oneshot(crate::api::rbac_http_test::put_request(
                "/auth/password",
                Some(&session),
                json!({"current":"test-password-xyz",
                       "new":"Synthetic-New-Firewall-Delete-Password-4912!"}),
            ))
            .await
            .unwrap()
        }
    });
    let early = tokio::time::timeout(std::time::Duration::from_millis(600), &mut password).await;
    let changed_before_unlock = early.is_ok();
    sqlx::query("ROLLBACK").execute(&mut *lock).await.unwrap();
    let held_response = held.await.unwrap();
    let password_response = match early {
        Ok(joined) => joined.unwrap(),
        Err(_) => password.await.unwrap(),
    };
    assert_eq!(held_response.status(), StatusCode::OK);
    assert_eq!(password_response.status(), StatusCode::OK);
    assert!(
        guard_acquired,
        "DELETE never held current administrator authority"
    );
    assert!(
        !changed_before_unlock,
        "password revocation completed while an admitted DELETE still waited to write"
    );
    let remains = if table == "allowlist" {
        sakka_db::firewall::allow_contains(&state.firewall_pool, ip)
            .await
            .unwrap()
    } else {
        sakka_db::firewall::block_contains(&state.firewall_pool, ip)
            .await
            .unwrap()
    };
    assert!(!remains);
}

#[tokio::test]
async fn allow_delete_finishes_before_password_revocation() {
    held_delete_orders_before_password_change("allowlist", "203.0.113.191").await;
}

#[tokio::test]
async fn block_delete_finishes_before_password_revocation() {
    held_delete_orders_before_password_change("blocklist", "203.0.113.192").await;
}

#[tokio::test]
async fn current_admin_and_global_token_can_still_delete_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let state = make_file_firewall_state(tmp.path()).await;
    let (_, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "firewall-delete-control-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    {
        let mut writer = sakka_db::test_support::rule_writer(&state.pool).await;
        sakka_db::firewall::allow_add(
            &mut writer,
            &state.firewall_pool,
            "203.0.113.201",
            "control",
        )
        .await
        .unwrap();
        writer.commit().await.unwrap();
    }
    {
        let mut writer = sakka_db::test_support::rule_writer(&state.pool).await;
        sakka_db::firewall::block_add(
            &mut writer,
            &state.firewall_pool,
            "203.0.113.202",
            "control",
        )
        .await
        .unwrap();
        writer.commit().await.unwrap();
    }
    let app = crate::api::router(state.clone());
    for (path, cookie, authorization) in [
        (
            "/admin/firewall/allowlist/203.0.113.201",
            Some(session.as_str()),
            None,
        ),
        (
            "/admin/firewall/blocklist/203.0.113.202",
            None,
            Some("Bearer rbac-test-token"),
        ),
    ] {
        let mut request = Request::builder().method("DELETE").uri(path);
        if let Some(cookie) = cookie {
            request = request.header(header::COOKIE, format!("sakka_session={cookie}"));
        }
        if let Some(token) = authorization {
            request = request
                .header(header::AUTHORIZATION, token)
                .extension(crate::api::local_peer());
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
    }
    assert!(
        !sakka_db::firewall::allow_contains(&state.firewall_pool, "203.0.113.201")
            .await
            .unwrap()
    );
    assert!(
        !sakka_db::firewall::block_contains(&state.firewall_pool, "203.0.113.202")
            .await
            .unwrap()
    );
}
