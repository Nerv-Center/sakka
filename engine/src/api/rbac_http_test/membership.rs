//! Router fixtures for membership.
use super::*;

// ── Tests: GET /spaces/{space}/permissions/me ─────────────────────────────────

/// Anonymous caller (no cookie) → 401. The route is on the protected sub-router.
#[tokio::test]
async fn permissions_me_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(get_request("/spaces/some-space/permissions/me", None))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// Authenticated user with no per-space role on a public space → 200,
/// role=null, can_read=true, can_write=false.
#[tokio::test]
async fn permissions_me_no_role_public_space_can_read_not_write() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-perm1", "public").await;
    let (_, token) = create_test_user(&state.pool, "perm-user1", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/spaces/pub-perm1/permissions/me",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(v["role"].is_null(), "no role row → role must be null");
    assert_eq!(
        v["can_read"],
        serde_json::json!(true),
        "public space must be readable"
    );
    assert_eq!(
        v["can_write"],
        serde_json::json!(false),
        "no role → cannot write"
    );
    assert_eq!(v["space_visibility"], serde_json::json!("public"));
}

/// User with explicit reader role on a private space → 200,
/// role="reader", can_read=true, can_write=false.
#[tokio::test]
async fn permissions_me_reader_role_private_space() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-perm1", "private").await;
    let (uid, token) =
        create_test_user(&state.pool, "perm-reader1", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "priv-perm1", "reader").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/spaces/priv-perm1/permissions/me",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["role"], serde_json::json!("reader"));
    assert_eq!(v["can_read"], serde_json::json!(true));
    assert_eq!(v["can_write"], serde_json::json!(false));
}

/// User with author role → can_write=true.
#[tokio::test]
async fn permissions_me_author_role_can_write() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-perm2", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "perm-author1", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "pub-perm2", "author").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/spaces/pub-perm2/permissions/me",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["role"], serde_json::json!("author"));
    assert_eq!(v["can_write"], serde_json::json!(true));
}

/// User with no per-space role on a private space → 404 (don't reveal existence).
#[tokio::test]
async fn permissions_me_no_role_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-perm2", "private").await;
    let (_, token) =
        create_test_user(&state.pool, "perm-norole1", sakka_db::users::Role::User).await;
    // No grant_space_role call

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/spaces/priv-perm2/permissions/me",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "user with no per-space role on private space must get 404"
    );
}

/// System admin with no per-space role on a private space → 404.
/// Admin does NOT auto-grant per-space access (locked RBAC model).
#[tokio::test]
async fn permissions_me_system_admin_no_role_private_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-perm3", "private").await;
    let (_, admin_token) =
        create_test_user(&state.pool, "perm-admin1", sakka_db::users::Role::Admin).await;
    // No per-space role granted

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/spaces/priv-perm3/permissions/me",
            Some(&admin_token),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "system admin with no per-space role must get 404 on private space"
    );
}

// ── Tests: space-admin role delegation over the full stack ───────────────
// These go through router + auth_enforcement + handler. The handler-direct unit
// tests in permissions_handler.rs can't reach auth_enforcement, which used to
// gate these routes `Admin` (blocking space-admins before the handler).

/// A space-admin manages roles in their OWN space through the full stack.
#[tokio::test]
async fn permissions_space_admin_manages_own_space_via_http() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "team", "public").await;
    let (sa_id, sa_token) = create_test_user(&state.pool, "sa", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, sa_id, "team", "space-admin").await;
    let (target_id, _) = create_test_user(&state.pool, "target", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(put_request(
            &format!("/admin/spaces/team/permissions/{target_id}"),
            Some(&sa_token),
            serde_json::json!({ "role": "author" }),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "space-admin must manage roles in own space through router + auth_enforcement"
    );
}

/// A per-space author (not space-admin) is rejected at the handler (403),
/// even though auth_enforcement now admits the authenticated request.
#[tokio::test]
async fn permissions_non_space_admin_blocked_via_http() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "team2", "public").await;
    let (uid, token) = create_test_user(&state.pool, "nobody", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "team2", "author").await; // author, not space-admin
    let (target_id, _) =
        create_test_user(&state.pool, "target2", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(put_request(
            &format!("/admin/spaces/team2/permissions/{target_id}"),
            Some(&token),
            serde_json::json!({ "role": "reader" }),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

/// `GET /spaces/{space}/members`: anonymous → 401; a writer lists every member
/// of the space, the caller included.
#[tokio::test]
async fn space_members_writer_lists_co_members_anon_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "team3", "public").await;
    let (wid, wtoken) = create_test_user(&state.pool, "writer", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, wid, "team3", "author").await;
    let (oid, _) = create_test_user(&state.pool, "other", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, oid, "team3", "reader").await;

    let resp = router(state.clone())
        .oneshot(get_request("/spaces/team3/members", None))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    let resp = router(state)
        .oneshot(get_request("/spaces/team3/members", Some(&wtoken)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let members: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let names: Vec<&str> = members
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["username"].as_str())
        .collect();
    assert!(
        names.contains(&"other"),
        "writer sees co-member; got {names:?}"
    );
    assert!(
        names.contains(&"writer"),
        "includes the caller; got {names:?}"
    );
}

/// `GET /admin/git-remotes`: the route is registered and admin-gated.
/// Regression — the git_remotes routes had been left unwired (handlers + DB
/// existed, but no route registered them and they were absent from the auth
/// allow-list), so the git settings tab 401'd and the client logged the admin
/// out. Anonymous → 401; a non-admin → 403; a system admin → 200.
#[tokio::test]
async fn admin_git_remotes_route_is_wired_and_admin_gated() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_aid, atoken) = create_test_operator(&state.pool, "gradmin").await;
    let (_uid, utoken) = create_test_user(&state.pool, "gruser", sakka_db::users::Role::User).await;

    let resp = router(state.clone())
        .oneshot(get_request("/admin/git-remotes", None))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "anonymous → 401");

    let resp = router(state.clone())
        .oneshot(get_request("/admin/git-remotes", Some(&utoken)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN, "non-admin → 403");

    let resp = router(state)
        .oneshot(get_request("/admin/git-remotes", Some(&atoken)))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "admin → 200 (route must be wired)"
    );
    let body = body_bytes(resp).await;
    let remotes: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(
        remotes.as_array().unwrap().is_empty(),
        "no remotes configured yet"
    );
}

// ── Tests: GET /spaces/{space}/members (space-write gate) ────────────────────

/// GET /spaces/{space}/members: reader (non-writer) in the space is denied.
/// The gate is require_space_write (with admin bypass inline), so readers get
/// forbidden — only authors/editors/space-admins and system-admins may list members.
#[tokio::test]
async fn space_members_reader_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (rid, rtoken) =
        create_test_user(&state.pool, "sm-reader", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, rid, "sm-space", "reader").await;

    let resp = router(state)
        .oneshot(get_request("/spaces/sm-space/members", Some(&rtoken)))
        .await
        .unwrap();

    assert!(
        !resp.status().is_success(),
        "reader (non-writer) must be denied from listing space members; got {}",
        resp.status()
    );
}

// ── Tests: DELETE /spaces/{space}/{category}/posts/{slug}/shares/{username} ────

/// Non-author cannot remove a share (require_post_author returns 404).
/// Complements draft_author_can_share_non_author_cannot which covers GET and POST.
#[tokio::test]
async fn remove_share_non_author_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "rs-space", "public").await;
    let (author_id, _) =
        create_test_user(&state.pool, "rs-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "rs-space", "author").await;
    let (_, non_author_token) =
        create_test_user(&state.pool, "rs-nonauthor", sakka_db::users::Role::User).await;
    seed_post(
        &state.pool,
        "rs-space",
        "general",
        "my-draft",
        author_id,
        true,
        "private",
    )
    .await;

    let req = axum::http::Request::builder()
        .method("DELETE")
        .uri("/spaces/rs-space/general/posts/my-draft/shares/someone")
        .header("cookie", format!("sakka_session={non_author_token}"))
        .header("content-type", "application/json")
        .body(axum::body::Body::from("{}"))
        .unwrap();
    let resp = router(state).oneshot(req).await.unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "non-author must get 404 when trying to remove a share (no existence leak)"
    );
}

// ── Tests: POST /auth/lsp-ticket ──────────────────────────────────────────────

/// Authenticated user with no write role in the requested space → 403.
///
/// The handler gate reads the space from the request body and checks whether
/// the caller has a write role (author / editor / admin) in that space. A
/// reader-role user must be denied. This test would fail-open (return 2xx) if
/// the per-space write gate were dropped from the handler.
#[tokio::test]
async fn lsp_ticket_no_write_role_gets_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "lsp-space", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "lsp-reader", sakka_db::users::Role::User).await;
    // Grant reader role — below the write threshold; no ticket should be issued.
    grant_space_role(&state.pool, uid, "lsp-space", "reader").await;

    let app = router(state);
    let resp = app
        .oneshot(post_request(
            "/auth/lsp-ticket",
            Some(&token),
            serde_json::json!({ "space": "lsp-space" }),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "reader must be refused an LSP ticket for the space (per-space write gate)"
    );
}
