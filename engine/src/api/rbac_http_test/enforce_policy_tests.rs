//! Central middleware authorization fixtures.

    use super::*;
    use axum::{
        Router,
        http::StatusCode,
        middleware,
        routing::{get, patch, post},
    };
    use tempfile::TempDir;
    use tower::ServiceExt;

    /// Build a small test app with dummy 200 handlers mounted at REAL policied
    /// paths, protected by enforce_policy + auth_middleware, nested under /api
    /// like prod.
    async fn enforce_app(state: ApiState) -> Router {
        async fn ok() -> StatusCode {
            StatusCode::OK
        }

        let inner = Router::new()
            // Admin-level: POST /home-sections/preview
            .route("/home-sections/preview", post(ok))
            // SpaceAdmin-level: PATCH /settings/space/{space}
            .route("/settings/space/{space}", patch(ok))
            // SpaceAdmin-level: POST /spaces/{space}/invitations
            .route("/spaces/{space}/invitations", post(ok))
            // SpaceAdmin-level: POST /spaces/{space}/members
            .route("/spaces/{space}/members", post(ok))
            // SpaceWrite-level: POST /spaces/{space}/categories
            .route("/spaces/{space}/categories", post(ok))
            // SpaceRead-level: GET /spaces/{space}/posts/light
            .route("/spaces/{space}/posts/light", get(ok))
            .layer(middleware::from_fn_with_state(
                state.clone(),
                enforce_policy,
            ))
            .layer(middleware::from_fn_with_state(
                state.clone(),
                auth_middleware,
            ));

        Router::new().nest("/api", inner)
    }

    #[tokio::test]
    async fn non_admin_on_admin_route_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let (_, token) =
            create_test_user(&state.pool, "user_nonadmin", sakka_db::users::Role::User).await;
        let app = enforce_app(state).await;

        let req = post_request(
            "/api/home-sections/preview",
            Some(&token),
            serde_json::json!({}),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "non-admin must be denied Admin route",
        );
    }

    #[tokio::test]
    async fn admin_on_admin_route_gets_200() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let (_, token) =
            create_test_user(&state.pool, "admin_enforce", sakka_db::users::Role::Admin).await;
        let app = enforce_app(state).await;

        let req = post_request(
            "/api/home-sections/preview",
            Some(&token),
            serde_json::json!({}),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "admin must pass Admin route to dummy handler",
        );
    }

    #[tokio::test]
    async fn non_member_on_space_admin_route_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "myspace", "public").await;
        let (_, token) =
            create_test_user(&state.pool, "outsider_sa", sakka_db::users::Role::User).await;
        let app = enforce_app(state).await;

        let req = patch_request(
            "/api/settings/space/myspace",
            Some(&token),
            serde_json::json!({}),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "non-member must be denied SpaceAdmin route",
        );
    }

    #[tokio::test]
    async fn space_admin_on_space_admin_route_gets_200() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "myspace2", "public").await;
        let (uid, token) =
            create_test_user(&state.pool, "spadmin_enforce", sakka_db::users::Role::User).await;
        grant_space_role(&state.pool, uid, "myspace2", "space-admin").await;
        let app = enforce_app(state).await;

        let req = patch_request(
            "/api/settings/space/myspace2",
            Some(&token),
            serde_json::json!({}),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "space-admin must pass SpaceAdmin route to dummy handler",
        );
    }

    #[tokio::test]
    async fn non_member_on_space_write_route_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "wspace", "public").await;
        let (_, token) =
            create_test_user(&state.pool, "outsider_sw", sakka_db::users::Role::User).await;
        let app = enforce_app(state).await;

        let req = post_request(
            "/api/spaces/wspace/categories",
            Some(&token),
            serde_json::json!({}),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "non-member must be denied SpaceWrite route",
        );
    }

    #[tokio::test]
    async fn space_writer_on_space_write_route_gets_200() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "wspace2", "public").await;
        let (uid, token) =
            create_test_user(&state.pool, "author_enforce", sakka_db::users::Role::User).await;
        grant_space_role(&state.pool, uid, "wspace2", "author").await;
        let app = enforce_app(state).await;

        let req = post_request(
            "/api/spaces/wspace2/categories",
            Some(&token),
            serde_json::json!({}),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "space author must pass SpaceWrite route to dummy handler",
        );
    }

    #[tokio::test]
    async fn non_member_on_private_space_read_route_gets_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "priv_space", "private").await;
        let (_, token) =
            create_test_user(&state.pool, "outsider_sr", sakka_db::users::Role::User).await;
        let app = enforce_app(state).await;

        let req = get_request("/api/spaces/priv_space/posts/light", Some(&token));
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::NOT_FOUND,
            "non-member on private space must get 404 (disclosure invariant)",
        );
    }

    #[tokio::test]
    async fn space_reader_on_private_space_read_route_gets_200() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "priv_space2", "private").await;
        let (uid, token) =
            create_test_user(&state.pool, "reader_enforce", sakka_db::users::Role::User).await;
        grant_space_role(&state.pool, uid, "priv_space2", "reader").await;
        let app = enforce_app(state).await;

        let req = get_request("/api/spaces/priv_space2/posts/light", Some(&token));
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "space reader on private space must pass SpaceRead route to dummy handler",
        );
    }

    // ── Insufficient-role insider tests ───────────────────────────────────────
    // These four tests verify that the middleware rejects members who ARE in a
    // space but hold a role below the required SpaceAdmin tier.  The non-member
    // variants above only prove outsiders are denied; these prove the role
    // threshold is enforced for insiders too.

    /// An editor (member, NOT space-admin) of the space is denied POST
    /// /spaces/{space}/invitations → 403.
    #[tokio::test]
    async fn space_invitations_create_editor_member_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "tech", "public").await;
        let (uid, token) =
            create_test_user(&state.pool, "editor_inv", sakka_db::users::Role::User).await;
        grant_space_role(&state.pool, uid, "tech", "editor").await;
        let app = enforce_app(state).await;

        let req = post_request(
            "/api/spaces/tech/invitations",
            Some(&token),
            serde_json::json!({ "role": "author" }),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "editor (below space-admin) must be denied the invitations create route",
        );
    }

    /// An editor (member, NOT space-admin) of the space is denied POST
    /// /spaces/{space}/members → 403.
    #[tokio::test]
    async fn space_members_invite_editor_member_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "tech2", "public").await;
        let (uid, token) =
            create_test_user(&state.pool, "editor_mem", sakka_db::users::Role::User).await;
        grant_space_role(&state.pool, uid, "tech2", "editor").await;
        // Create the target user so the request is otherwise valid.
        create_test_user(&state.pool, "newbie", sakka_db::users::Role::User).await;
        let app = enforce_app(state).await;

        let req = post_request(
            "/api/spaces/tech2/members",
            Some(&token),
            serde_json::json!({ "username": "newbie", "role": "reader" }),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "editor (below space-admin) must be denied the members invite route",
        );
    }

    /// A reader (member, below space-admin) of a space is denied PATCH
    /// /settings/space/{space} → 403.
    #[tokio::test]
    async fn space_settings_reader_member_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "myspace2", "public").await;
        let (uid, token) =
            create_test_user(&state.pool, "reader_settings", sakka_db::users::Role::User).await;
        grant_space_role(&state.pool, uid, "myspace2", "reader").await;
        let app = enforce_app(state).await;

        let req = patch_request(
            "/api/settings/space/myspace2",
            Some(&token),
            serde_json::json!({ "name": "Hacked" }),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "reader (below space-admin) must be denied the settings update route",
        );
    }

    /// A user who is space-admin of space A is denied PATCH
    /// /settings/space/{B} → 403.  The middleware must not let a space-admin
    /// of one space act on another space.
    #[tokio::test]
    async fn space_settings_cross_space_admin_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "space-a", "public").await;
        seed_space(&state.pool, tmp.path(), "space-b", "public").await;
        let (uid, token) =
            create_test_user(&state.pool, "sa_cross", sakka_db::users::Role::User).await;
        // Grant space-admin only for space-a.
        grant_space_role(&state.pool, uid, "space-a", "space-admin").await;
        let app = enforce_app(state).await;

        // Attempt to update space-b — a different space.
        let req = patch_request(
            "/api/settings/space/space-b",
            Some(&token),
            serde_json::json!({ "name": "Trespass" }),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "space-admin of space-a must not be able to modify space-b settings",
        );
    }
