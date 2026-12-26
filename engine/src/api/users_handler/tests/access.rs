//! Account access through the administrative router, including the fields
//! returned after a role change and the limits on permitted actions.

use crate::api::rbac_http_test::{create_test_user, get_request, patch_request};
use axum::http::StatusCode;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

async fn access_json(response: axum::response::Response) -> Value {
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn account_access_round_trip_reports_account_state_and_preserves_other_sessions() {
    use sakka_db::users::Role;

    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (_, actor_token) = create_test_user(&state.pool, "actor", Role::Admin).await;
    let (target, target_token) = create_test_user(&state.pool, "target", Role::User).await;
    let (_, bystander_token) = create_test_user(&state.pool, "bystander", Role::User).await;
    let app = crate::api::router(state.clone());
    let path = format!("/admin/users/{target}/access");

    for disabled in [true, true, false, false] {
        let response = app
            .clone()
            .oneshot(patch_request(
                &path,
                Some(&actor_token),
                json!({ "disabled": disabled }),
            ))
            .await
            .unwrap();
        assert_eq!(
            access_json(response).await,
            json!({ "id": target, "disabled": disabled })
        );
        assert!(
            sakka_db::sessions::find_for_user(&state.pool, &target_token)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            sakka_db::sessions::find_for_user(&state.pool, &bystander_token)
                .await
                .unwrap()
                .is_some()
        );
    }

    let audit = sakka_db::audit::list(&state.pool, 100, 0).await.unwrap();
    for action in [
        sakka_db::audit::actions::USER_DISABLE,
        sakka_db::audit::actions::USER_ENABLE,
    ] {
        assert_eq!(audit.iter().filter(|row| row.action == action).count(), 1);
    }
}

#[tokio::test]
async fn account_access_list_and_role_responses_show_capability_for_the_actor() {
    use sakka_db::users::Role;

    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (actor, token) = create_test_user(&state.pool, "actor", Role::Admin).await;
    let (operator, _) = create_test_user(&state.pool, "operator", Role::Admin).await;
    let (target, _) = create_test_user(&state.pool, "target", Role::User).await;
    sakka_db::operators::grant(&state.pool, operator)
        .await
        .unwrap();
    sakka_db::users::set_disabled_authorized(
        &state.pool,
        target,
        true,
        sakka_db::grant_authority::GrantActor::GlobalToken,
    )
    .await
    .unwrap();
    let app = crate::api::router(state);
    let response = app
        .clone()
        .oneshot(get_request("/admin/users", Some(&token)))
        .await
        .unwrap();
    let list = access_json(response).await;
    let account = |id| {
        list["users"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == json!(id))
            .unwrap()
    };
    assert_eq!(account(actor)["disabled"], false);
    assert_eq!(account(actor)["can_change_access"], false);
    assert_eq!(account(operator)["can_change_access"], false);
    assert_eq!(account(target)["disabled"], true);
    assert_eq!(account(target)["can_change_access"], true);

    let response = app
        .clone()
        .oneshot(patch_request(
            &format!("/admin/users/{operator}/access"),
            Some(&token),
            json!({ "disabled": true }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = app
        .oneshot(patch_request(
            &format!("/admin/users/{target}/role"),
            Some(&token),
            json!({ "role": "admin" }),
        ))
        .await
        .unwrap();
    let body = access_json(response).await;
    assert_eq!(body["role"], "admin");
    assert_eq!(body["disabled"], true);
    assert_eq!(body["can_change_access"], true);
}

#[tokio::test]
async fn account_access_rejects_malformed_and_unauthorized_requests() {
    use sakka_db::users::Role;

    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (admin, admin_token) = create_test_user(&state.pool, "admin", Role::Admin).await;
    let (target, user_token) = create_test_user(&state.pool, "target", Role::User).await;
    let app = crate::api::router(state.clone());

    let mut duplicate = patch_request(
        &format!("/admin/users/{target}/access"),
        Some(&admin_token),
        json!({}),
    );
    *duplicate.body_mut() = axum::body::Body::from(r#"{"disabled":true,"disabled":false}"#);
    let response = app.clone().oneshot(duplicate).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    for (id, token, body, expected) in [
        (
            target,
            None,
            json!({ "disabled": true }),
            StatusCode::UNAUTHORIZED,
        ),
        (
            target,
            Some(user_token.as_str()),
            json!({ "disabled": true }),
            StatusCode::FORBIDDEN,
        ),
        (
            admin,
            Some(admin_token.as_str()),
            json!({ "disabled": true }),
            StatusCode::BAD_REQUEST,
        ),
        (
            i64::MAX,
            Some(admin_token.as_str()),
            json!({ "disabled": true }),
            StatusCode::NOT_FOUND,
        ),
        (
            target,
            Some(admin_token.as_str()),
            json!({}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            target,
            Some(admin_token.as_str()),
            json!({ "disabled": "true" }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            target,
            Some(admin_token.as_str()),
            json!({ "disabled": true, "role": "admin" }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            target,
            Some(admin_token.as_str()),
            json!([true]),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let response = app
            .clone()
            .oneshot(patch_request(
                &format!("/admin/users/{id}/access"),
                token,
                body,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), expected, "request to account {id}");
    }

    let mut request = patch_request(
        &format!("/admin/users/{admin}/access"),
        None,
        json!({ "disabled": true }),
    );
    request.extensions_mut().insert(crate::api::local_peer());
    request.headers_mut().insert(
        axum::http::header::AUTHORIZATION,
        "Bearer rbac-test-token".parse().unwrap(),
    );
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(
        !sakka_db::users::find_by_id(&state.pool, target)
            .await
            .unwrap()
            .unwrap()
            .disabled
    );
}
