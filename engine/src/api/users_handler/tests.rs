mod access;

use super::*;
use crate::api::upload_allowance_handler::{UploadAllowance, UploadAllowanceKind};
use axum::http::StatusCode;
use tempfile::TempDir;

async fn update_role(
    state: State<Arc<AppState>>,
    _actor: Extension<AuthUser>,
    target: Path<i64>,
    payload: Json<UpdateRole>,
) -> Result<Json<UserEntry>, ApiError> {
    super::update_role(
        state,
        Extension(AuthUser {
            id: 0,
            username: "test-global-token".into(),
            role: "admin".into(),
        }),
        target,
        HeaderMap::new(),
        payload,
    )
    .await
}

async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
    let pool = sakka_db::test_support::pool().await;
    Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
}

fn admin_user(id: i64) -> AuthUser {
    AuthUser {
        id,
        role: "admin".into(),
        username: "admin".into(),
    }
}

async fn delete_as(
    state: Arc<AppState>,
    actor_id: i64,
    target_id: i64,
) -> Result<Json<DeletedId>, ApiError> {
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &token, actor_id, 3600).await?;
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::COOKIE,
        format!("sakka_session={token}").parse().unwrap(),
    );
    super::delete(
        State(state),
        Extension(admin_user(actor_id)),
        Path(target_id),
        headers,
    )
    .await
}

#[tokio::test]
async fn test_update_role_changes_user_role() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "testuser",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    let Json(resp) = update_role(
        State(state.clone()),
        Extension(admin_user(1)),
        Path(user_id),
        Json(UpdateRole {
            role: "user".into(),
        }),
    )
    .await
    .unwrap();

    assert_eq!(resp.role, "user");

    // Verify persisted
    let user = sakka_db::users::find_by_id(&state.pool, user_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(user.role, "user");
}

#[tokio::test]
async fn test_update_role_rejects_invalid_role() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = update_role(
        State(state),
        Extension(admin_user(1)),
        Path(1),
        Json(UpdateRole {
            role: "superuser".into(),
        }),
    )
    .await
    .err()
    .unwrap_or_else(|| panic!("should be rejected"));

    assert_eq!(err.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_update_role_prevents_demoting_last_admin() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let admin_id = sakka_db::users::create(
        &state.pool,
        "sole_admin",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();

    let err = update_role(
        State(state),
        Extension(admin_user(admin_id)),
        Path(admin_id),
        Json(UpdateRole {
            role: "user".into(),
        }),
    )
    .await
    .err()
    .unwrap_or_else(|| panic!("should be rejected"));

    assert_eq!(err.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_delete_user_removes_from_db() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let admin_id = sakka_db::users::create(
        &state.pool,
        "admin",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let user_id = sakka_db::users::create(
        &state.pool,
        "doomed",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    let Json(resp) = delete_as(state.clone(), admin_id, user_id).await.unwrap();

    assert_eq!(resp.deleted, user_id);
    assert!(
        sakka_db::users::find_by_id(&state.pool, user_id)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn deleting_a_user_rejects_their_warm_cached_admin_session() {
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    let tmp = TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut app_state = crate::serve::test_app_state(tmp.path(), pool.clone()).await;
    app_state.api_token_hash = Some("configured-global-token".into());
    let state = Arc::new(app_state);
    let operator = sakka_db::users::create(&pool, "operator", "*", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    let target = sakka_db::users::create(&pool, "deleted-admin", "*", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &token, target, 3600)
        .await
        .unwrap();
    let app = crate::api::router(state.clone());
    let request = || {
        Request::builder()
            .uri("/admin/users")
            .header("authorization", format!("Bearer {token}"))
            .header("user-agent", "Mozilla/5.0")
            .body(Body::empty())
            .unwrap()
    };

    assert_eq!(
        app.clone().oneshot(request()).await.unwrap().status(),
        StatusCode::OK
    );
    assert!(
        state
            .session_cache
            .get(&sakka_auth::sha256_hex(&token))
            .await
            .is_some()
    );
    let Json(deleted) = delete_as(state.clone(), operator, target).await.unwrap();
    assert_eq!(deleted.deleted, target);

    let response = app.oneshot(request()).await.unwrap();
    assert_eq!(
        response.status(),
        StatusCode::UNAUTHORIZED,
        "deleting an account must revoke its cached admin identity immediately"
    );
}

#[tokio::test]
async fn role_change_on_another_server_rejects_a_warm_admin_session() {
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    let tmp = TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut first_state = crate::serve::test_app_state(tmp.path(), pool.clone()).await;
    first_state.api_token_hash = Some("configured-global-token".into());
    let mut second_state = crate::serve::test_app_state(tmp.path(), pool.clone()).await;
    second_state.api_token_hash = Some("configured-global-token".into());
    let first = crate::api::router(Arc::new(first_state));
    let second = crate::api::router(Arc::new(second_state));

    let owner = sakka_db::users::create(&pool, "owner", "*", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    let target = sakka_db::users::create(&pool, "demoted", "*", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    let owner_token = sakka_auth::generate_token();
    let target_token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &owner_token, owner, 3600)
        .await
        .unwrap();
    sakka_db::sessions::create(&pool, &target_token, target, 3600)
        .await
        .unwrap();
    let admin_request = || {
        Request::builder()
            .uri("/admin/users")
            .header("authorization", format!("Bearer {target_token}"))
            .header("user-agent", "Mozilla/5.0")
            .body(Body::empty())
            .unwrap()
    };

    assert_eq!(
        second
            .clone()
            .oneshot(admin_request())
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let demotion = Request::builder()
        .method("PATCH")
        .uri(format!("/admin/users/{target}/role"))
        .header("authorization", format!("Bearer {owner_token}"))
        .header("content-type", "application/json")
        .header("user-agent", "Mozilla/5.0")
        .body(Body::from(r#"{"role":"user"}"#))
        .unwrap();
    assert_eq!(
        first.oneshot(demotion).await.unwrap().status(),
        StatusCode::OK
    );
    assert_eq!(
        second.oneshot(admin_request()).await.unwrap().status(),
        StatusCode::UNAUTHORIZED,
        "a second server must reject a session revoked by the role change"
    );
}

#[tokio::test]
async fn a_lookup_started_before_revocation_cannot_recache_the_stale_identity() {
    let cache = crate::serve::SessionCache::new();
    let hash = sakka_auth::sha256_hex("revoked-session");
    let (cached, generation) = cache.get_with_generation(&hash).await;
    assert!(cached.is_none());

    // The DB lookup has completed, but its caller has not inserted the
    // loaded identity yet. Revocation must prevent this old result from
    // becoming visible to future requests, even if insertion arrives late.
    let loaded_before_revocation = admin_user(42);
    cache.invalidate_user(42).await;
    assert!(
        !cache
            .insert_if_current(hash.clone(), loaded_before_revocation, generation)
            .await,
        "the caller must reject an identity invalidated during its DB lookup"
    );

    assert!(
        cache.get(&hash).await.is_none(),
        "revocation must reject delayed insertion of an identity read before it"
    );
    let (_, current_generation) = cache.get_with_generation(&hash).await;
    let fresh_identity = AuthUser {
        id: 42,
        username: "demoted".into(),
        role: "user".into(),
    };
    assert!(
        cache
            .insert_if_current(hash.clone(), fresh_identity, current_generation)
            .await
    );
    assert_eq!(cache.get(&hash).await.unwrap().role, "user");
}

#[tokio::test]
async fn logout_rejects_a_session_lookup_started_before_invalidation() {
    let cache = crate::serve::SessionCache::new();
    let hash = sakka_auth::sha256_hex("logged-out-session");
    let (_, generation) = cache.get_with_generation(&hash).await;
    cache.invalidate(&hash).await;
    assert!(
        !cache
            .insert_if_current(hash.clone(), admin_user(42), generation)
            .await
    );
    assert!(cache.get(&hash).await.is_none());
}

#[tokio::test]
async fn ordinary_user_registration_still_issues_a_wan_session() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    sakka_db::users::create(&state.pool, "operator", "*", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    sakka_db::settings::set(&state.pool, sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
    let response = crate::api::auth::register(
        State(state.clone()),
        crate::api::origin_from("8.8.8.8"),
        axum::http::HeaderMap::new(),
        Json(crate::api::auth::RegisterRequest {
            username: "wan-user".into(),
            password: "registration-password123".into(),
            invitation_token: None,
            setup_token: None,
            email: None,
        }),
    )
    .await
    .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let auth: sakka_auth::AuthResponse = serde_json::from_slice(&body).unwrap();
    assert!(
        sakka_db::sessions::find_for_user(&state.pool, &auth.token)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(
        sakka_db::users::find_by_id(&state.pool, auth.user.id)
            .await
            .unwrap()
            .unwrap()
            .role,
        "user"
    );
}

#[tokio::test]
async fn invitation_claim_rejects_a_role_changed_after_registration_preflight() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let hash = sakka_auth::sha256_hex("changed-role-invitation");
    sakka_db::invitations::create(
        &state.pool,
        &sakka_db::invitations::CreateParams {
            token_hash: &hash,
            email: None,
            role: "admin",
            invited_by: None,
            issuer: sakka_db::invitations::Issuer::GlobalToken,
            ttl_secs: 3600,
            identity_type: None,
            identity_value: None,
            scope_type: "site",
            scope_value: None,
            max_uses: 1,
            theme: None,
            message: None,
        },
    )
    .await
    .unwrap();
    let result = sakka_db::admission::admit(
        &state.pool,
        state.firewall_gate(),
        crate::api::origin_from("8.8.8.8").0,
        sakka_db::admission::Grant::Account(sakka_db::admission::NewAccount::Invitation {
            token_hash: &hash,
            expected_role: "user",
            username: "blocked-admin",
            password_hash: "*",
        }),
    )
    .await
    .unwrap();
    assert!(
        matches!(
            result.account(),
            Err(sakka_db::admission::Refusal::InvitationInvalid)
        ),
        "a changed invitation role requires a fresh policy check"
    );
    assert_eq!(
        sakka_db::invitations::find_by_token_hash(&state.pool, &hash)
            .await
            .unwrap()
            .unwrap()
            .use_count,
        0
    );
    assert!(
        sakka_db::users::find_by_username(&state.pool, "blocked-admin")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn admin_invitation_cannot_issue_a_wan_session_without_mfa() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    sakka_db::users::create(&state.pool, "operator", "*", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    let token = "wan-admin-invitation";
    let hash = sakka_auth::sha256_hex(token);
    sakka_db::invitations::create(
        &state.pool,
        &sakka_db::invitations::CreateParams {
            token_hash: &hash,
            email: None,
            role: "admin",
            invited_by: None,
            issuer: sakka_db::invitations::Issuer::GlobalToken,
            ttl_secs: 3600,
            identity_type: None,
            identity_value: None,
            scope_type: "site",
            scope_value: None,
            max_uses: 1,
            theme: None,
            message: None,
        },
    )
    .await
    .unwrap();

    let result = crate::api::auth::register(
        State(state.clone()),
        crate::api::origin_from("8.8.8.8"),
        axum::http::HeaderMap::new(),
        Json(crate::api::auth::RegisterRequest {
            username: "invited-admin".into(),
            password: "registration-password123".into(),
            invitation_token: Some(token.into()),
            setup_token: None,
            email: None,
        }),
    )
    .await;
    assert!(
        matches!(result, Err(ApiError(StatusCode::FORBIDDEN, _))),
        "registration must enforce the same non-local admin MFA floor as login"
    );
    assert!(
        sakka_db::users::find_by_username(&state.pool, "invited-admin")
            .await
            .unwrap()
            .is_none(),
        "a denied registration must not create an unusable account"
    );
    assert_eq!(
        sakka_db::invitations::find_by_token_hash(&state.pool, &hash)
            .await
            .unwrap()
            .unwrap()
            .use_count,
        0,
        "a denied registration must preserve the invitation for an allowed network"
    );
}

#[tokio::test]
async fn test_delete_prevents_self_deletion() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let admin_id = sakka_db::users::create(
        &state.pool,
        "admin",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();

    let err = delete_as(state, admin_id, admin_id)
        .await
        .err()
        .unwrap_or_else(|| panic!("should be rejected"));

    assert_eq!(err.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_delete_prevents_deleting_last_admin() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let admin_id = sakka_db::users::create(
        &state.pool,
        "admin1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();

    // The global token can address an administrator without self-deletion.
    let err = delete(
        State(state),
        Extension(admin_user(0)),
        Path(admin_id),
        HeaderMap::new(),
    )
    .await
    .err()
    .unwrap_or_else(|| panic!("should be rejected"));

    assert_eq!(err.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_list_returns_users_with_providers() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    sakka_db::users::create(
        &state.pool,
        "alice",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::users::create(
        &state.pool,
        "bob",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    let Json(resp) = list(
        State(state),
        Extension(admin_user(0)),
        Query(PaginationQuery {
            limit: None,
            offset: None,
        }),
    )
    .await
    .unwrap();

    assert_eq!(resp.users.len(), 2);
    assert_eq!(resp.total, 2);
}

#[tokio::test]
async fn users_list_includes_upload_usage_and_allowance() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_DEFAULT_ALLOWANCE_BYTES,
        "1000",
    )
    .await
    .unwrap();

    let default_id = sakka_db::users::create(
        &state.pool,
        "upload-default",
        "*",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let unlimited_id = sakka_db::users::create(
        &state.pool,
        "upload-unlimited",
        "*",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let bytes_id = sakka_db::users::create(
        &state.pool,
        "upload-bytes",
        "*",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    use sakka_db::grant_authority::GrantActor;
    use sakka_db::media::upload_limits::{Allowance, set_allowance_authorized};
    set_allowance_authorized(
        &state.pool,
        unlimited_id,
        Allowance::Unlimited,
        GrantActor::GlobalToken,
    )
    .await
    .unwrap();
    set_allowance_authorized(
        &state.pool,
        bytes_id,
        Allowance::Bytes(2_097_152),
        GrantActor::GlobalToken,
    )
    .await
    .unwrap();

    for (id, filename, size) in [
        (default_id, "upload-default.png", 111),
        (unlimited_id, "upload-unlimited.png", 222),
        (bytes_id, "upload-bytes.png", 333),
    ] {
        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: filename.to_owned(),
                content_type: "image/png".to_owned(),
                size,
                sha256: format!("sha-{filename}"),
                uploaded_at: 1,
                uploaded_by: Some(id),
                backend: "local".to_owned(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();
    }

    let Json(response) = list(
        State(state),
        Extension(admin_user(0)),
        Query(PaginationQuery {
            limit: None,
            offset: None,
        }),
    )
    .await
    .unwrap();
    assert_eq!(response.default_upload_allowance_bytes, Some(1000));

    let entry = |username: &str| {
        response
            .users
            .iter()
            .find(|user| user.username == username)
            .unwrap()
    };
    assert_eq!(entry("upload-default").upload_used_bytes, 111);
    assert_eq!(
        entry("upload-default").upload_allowance,
        UploadAllowance {
            kind: UploadAllowanceKind::Default,
            bytes: None,
        }
    );
    assert_eq!(entry("upload-unlimited").upload_used_bytes, 222);
    assert_eq!(
        entry("upload-unlimited").upload_allowance,
        UploadAllowance {
            kind: UploadAllowanceKind::None,
            bytes: None,
        }
    );
    assert_eq!(entry("upload-bytes").upload_used_bytes, 333);
    assert_eq!(
        entry("upload-bytes").upload_allowance,
        UploadAllowance {
            kind: UploadAllowanceKind::Bytes,
            bytes: Some(2_097_152),
        }
    );
}

/// `?limit=-1` must clamp to the floor (1), not fall through to SQLite's
/// negative-LIMIT-means-unbounded behavior.
#[tokio::test]
async fn test_list_clamps_negative_limit() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    for i in 0..5u8 {
        sakka_db::users::create(
            &state.pool,
            &format!("user{i}"),
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
    }

    let Json(resp) = list(
        State(state),
        Extension(admin_user(0)),
        Query(PaginationQuery {
            limit: Some(-1),
            offset: Some(-1),
        }),
    )
    .await
    .unwrap();

    assert_eq!(
        resp.users.len(),
        1,
        "negative limit must clamp to the floor (1), not disable the cap"
    );
    assert_eq!(resp.total, 5, "total must still report the true count");
}

#[tokio::test]
async fn concurrent_admin_demotions_cannot_remove_the_last_admin() {
    use axum::body::Body;
    use axum::http::{Method, Request, header};
    use tower::ServiceExt;

    let tmp = TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let (a, b) = tokio::join!(
        sakka_db::users::create(
            &pool,
            "admin-a",
            "synthetic-hash",
            sakka_db::users::Role::Admin
        ),
        sakka_db::users::create(
            &pool,
            "admin-b",
            "synthetic-hash",
            sakka_db::users::Role::Admin
        ),
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    let a_token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &a_token, a, 3600)
        .await
        .unwrap();
    let state = Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("global-test-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool.clone()).await
    });
    let app = crate::api::router(state);

    // Both requests authenticate before either body is complete, as in
    // the release exploit. They then race the count and role update.
    let mut held = Vec::new();
    for target in [b, a] {
        let (tx, rx) = tokio::sync::mpsc::channel::<Result<axum::body::Bytes, std::io::Error>>(2);
        tx.send(Ok(axum::body::Bytes::from_static(b"{")))
            .await
            .unwrap();
        let request = Request::builder()
            .method(Method::PATCH)
            .uri(format!("/admin/users/{target}/role"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, format!("sakka_session={a_token}"))
            .body(Body::from_stream(
                tokio_stream::wrappers::ReceiverStream::new(rx),
            ))
            .unwrap();
        let app = app.clone();
        held.push((
            tx,
            tokio::spawn(async move { app.oneshot(request).await.unwrap() }),
        ));
    }
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    for (tx, _) in &held {
        tx.send(Ok(axum::body::Bytes::from_static(b"\"role\":\"user\"}")))
            .await
            .unwrap();
    }
    let mut statuses = Vec::new();
    for (tx, response) in held {
        drop(tx);
        statuses.push(response.await.unwrap().status());
    }
    eprintln!("racing admin demotions: {statuses:?}");
    assert_eq!(sakka_db::users::count_admins(&pool).await.unwrap(), 1);
    assert_eq!(statuses.iter().filter(|s| **s == StatusCode::OK).count(), 1);
}
