use super::*;

#[tokio::test]
async fn outsider_admin_cannot_list_private_space_media() {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Media listing test\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "private-list", "private")
        .await;
    let (owner_id, owner_session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "media-list-owner",
        sakka_db::users::Role::Admin,
    )
    .await;
    let (_, outsider_session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "media-list-outsider",
        sakka_db::users::Role::Admin,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, owner_id, "private-list", "author")
        .await;
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "private-list/canary.png".into(),
            content_type: "image/png".into(),
            size: 7,
            sha256: "private-canary-hash".into(),
            uploaded_at: 1,
            uploaded_by: Some(owner_id),
            backend: "local".into(),
            is_private: true,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let app = crate::api::router(state);
    for (session, expected_count) in [(owner_session, 1), (outsider_session, 0)] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/admin/media?space=private-list")
                    .header("cookie", format!("sakka_session={session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        let entries: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            entries.len(),
            expected_count,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
    }
}

#[tokio::test]
async fn admin_media_pages_count_only_visible_rows() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Media listing test\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "private-list", "private")
        .await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "public-list", "public").await;
    for (filename, uploaded_at, is_private) in [
        ("private-list/hidden.png", 3, true),
        ("public-list/first.png", 2, false),
        ("public-list/second.png", 1, false),
    ] {
        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: filename.into(),
                content_type: "image/png".into(),
                size: 1,
                sha256: "test".into(),
                uploaded_at,
                uploaded_by: None,
                backend: "local".into(),
                is_private,
                probe_json: None,
            },
        )
        .await
        .unwrap();
    }
    for (offset, expected) in [(0, "public-list/first.png"), (1, "public-list/second.png")] {
        let Json(rows) = list_admin(
            State(state.clone()),
            axum::Extension(AuthUser {
                id: 0,
                username: "outside-admin".into(),
                role: "admin".into(),
            }),
            Query(AdminMediaQuery {
                uploader: None,
                post: None,
                space: None,
                backend: None,
                limit: Some(1),
                offset: Some(offset),
            }),
        )
        .await
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].filename, expected);
    }
}

// ── /api/media list privacy: regression tests for the public leak ────
//
// Background: `/api/media` (GET) used to be on the *public* sub-router
// and returned every filesystem entry — including files marked
// `is_private = true` in the DB — to anonymous callers. Two issues:
//   (1) anonymous callers received any listing at all;
//   (2) authenticated callers received private filenames they could
//       not access via the serving endpoint.
//
// Fix: route moved to the protected sub-router, and the handler now
// filters entries through `can_view_private_media` (the same gate
// used by the file-serving endpoint).
//
// The handler reads from the filesystem backend, so these tests write
// real files into the project's `media/` directory in addition to
// inserting DB rows, mirroring what an actual upload would produce.

/// Write `bytes` to `<project>/media/<filename>` and insert a matching
/// DB row, so both halves of the listing pipeline (filesystem + DB)
/// observe the file.
async fn place_media_file(
    state: &AppState,
    filename: &str,
    bytes: &[u8],
    is_private: bool,
    uploaded_by: Option<i64>,
) {
    use sha2::{Digest, Sha256};
    let media_dir = state.project_dir.join("media");
    if let Some(parent) = std::path::Path::new(filename).parent() {
        std::fs::create_dir_all(media_dir.join(parent)).unwrap();
    }
    std::fs::write(media_dir.join(filename), bytes).unwrap();

    let sha = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect::<String>();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: filename.to_string(),
            content_type: "image/png".into(),
            size: bytes.len() as i64,
            sha256: sha,
            uploaded_at: sakka_content::dates::now_seconds(),
            uploaded_by,
            backend: "local".into(),
            is_private,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    // Persist the visibility flag — upsert preserves it on conflict,
    // but on the first insert this is the source of truth.
    sakka_db::media::set_visibility(&state.pool, filename, is_private)
        .await
        .unwrap();
}

/// Create a user and (optionally) grant them a role in a space.
async fn make_user(
    state: &AppState,
    username: &str,
    space: Option<(&str, &str)>, // (space_slug, role)
) -> AuthUser {
    let uid = sakka_db::users::create(
        &state.pool,
        username,
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    if let Some((slug, role)) = space {
        sakka_db::permissions::set(&state.pool, uid, slug, role)
            .await
            .unwrap();
    }
    AuthUser {
        id: uid,
        username: username.into(),
        role: "user".into(),
    }
}

#[tokio::test]
async fn list_filters_private_space_files_for_non_member() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    sakka_db::spaces::insert(&state.pool, &space_row("public-blog", "public"))
        .await
        .unwrap();
    sakka_db::spaces::insert(&state.pool, &space_row("private-notes", "private"))
        .await
        .unwrap();

    // Uploader of the private file is some other user.
    let owner = make_user(&state, "owner", Some(("private-notes", "author"))).await;
    place_media_file(
        &state,
        "public-blog/cover.png",
        b"public-bytes",
        false,
        Some(owner.id),
    )
    .await;
    place_media_file(
        &state,
        "private-notes/secret.pdf",
        b"secret-bytes",
        true,
        Some(owner.id),
    )
    .await;

    // A logged-in viewer with no membership in private-notes.
    let viewer = make_user(&state, "viewer", None).await;

    let resp = list(axum::extract::State(state), axum::Extension(viewer))
        .await
        .unwrap();
    let names: Vec<String> = resp.0.iter().map(|e| e.name.clone()).collect();
    assert!(
        names.contains(&"public-blog/cover.png".to_string()),
        "public file must be listed"
    );
    assert!(
        !names.contains(&"private-notes/secret.pdf".to_string()),
        "private filename must NOT leak to a non-member: got {names:?}"
    );
}

#[tokio::test]
async fn list_includes_private_space_files_for_member() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    sakka_db::spaces::insert(&state.pool, &space_row("private-notes", "private"))
        .await
        .unwrap();

    let owner = make_user(&state, "owner", Some(("private-notes", "author"))).await;
    place_media_file(
        &state,
        "private-notes/secret.pdf",
        b"x",
        true,
        Some(owner.id),
    )
    .await;

    // A second member of the space — `reader` role is enough for a private
    // space (matches the serving endpoint's policy).
    let reader = make_user(&state, "reader", Some(("private-notes", "reader"))).await;

    let resp = list(axum::extract::State(state), axum::Extension(reader))
        .await
        .unwrap();
    let names: Vec<String> = resp.0.iter().map(|e| e.name.clone()).collect();
    assert!(
        names.contains(&"private-notes/secret.pdf".to_string()),
        "space members must still see private files in their spaces: got {names:?}"
    );
}

#[tokio::test]
async fn list_includes_filesystem_entries_without_db_rows() {
    // Files that exist on disk but have no `media` row (e.g. legacy
    // assets, theme scaffolding placed out-of-band) are treated as
    // public — same as how the file-serving endpoint resolves them.
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;

    std::fs::create_dir_all(state.project_dir.join("media")).unwrap();
    std::fs::write(state.project_dir.join("media").join("legacy.png"), b"x").unwrap();

    let user = make_user(&state, "viewer", None).await;
    let resp = list(axum::extract::State(state), axum::Extension(user))
        .await
        .unwrap();
    let names: Vec<String> = resp.0.iter().map(|e| e.name.clone()).collect();
    assert!(
        names.contains(&"legacy.png".to_string()),
        "filesystem entries without DB rows must be returned (treated as public)"
    );
}

// ── apply_presigned_url: the GET /api/media (`list`) URL rewrite ─────
//
// `list()` gets its entries (URL included) from the backend's own
// `list()` call rather than from `backend_base_url`, so it needs its own
// small helper rather than `resolve_media_url`. These test the helper in
// isolation — no DB, no AppState, no network.

#[tokio::test]
async fn apply_presigned_url_is_a_noop_for_local_backend() {
    let tmp = tempfile::TempDir::new().unwrap();
    let backend: Arc<dyn sakka_media::MediaBackend> =
        Arc::new(sakka_media::local::LocalBackend::new(tmp.path()));
    let mut entry = MediaEntry {
        name: "secret.png".into(),
        size: 4,
        url: "/media/secret.png".into(),
    };

    apply_presigned_url(&mut entry, &backend).await;

    assert_eq!(
        entry.url, "/media/secret.png",
        "local backend keeps the app-gated /media path — its fail-closed fallback \
         equals the URL list() produced, so a value-preserving no-op"
    );
}

#[cfg(feature = "s3")]
#[tokio::test]
async fn apply_presigned_url_signs_for_s3_backend() {
    let config = sakka_content::config::BackendConfig {
        backend_type: "s3".into(),
        endpoint: Some("https://s3.example.com".into()),
        bucket: Some("test-bucket".into()),
        region: Some("us-west-2".into()),
        access_key: Some("AKIATEST".into()),
        secret_key: Some("secrettest".into()),
        public_url: Some("https://cdn.example.com".into()),
        path_style: false,
    };
    let backend: Arc<dyn sakka_media::MediaBackend> = Arc::new(
        sakka_media::s3::S3Backend::from_backend_config(&config, "remote")
            .expect("valid s3 backend config"),
    );
    let mut entry = MediaEntry {
        name: "space/secret.png".into(),
        size: 4,
        url: "https://cdn.example.com/space/secret.png".into(),
    };

    apply_presigned_url(&mut entry, &backend).await;

    assert!(
        entry.url.contains("X-Amz-Signature="),
        "S3 backend must rewrite the URL to a signed one, got: {}",
        entry.url
    );
}

// ── list_admin pagination clamp ───────────────────────────────────────
//
// `?limit=-1` must clamp to the floor (1), not fall through to SQLite's
// negative-LIMIT-means-unbounded behavior.

#[tokio::test]
async fn list_admin_clamps_negative_limit() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    // list_admin resolves each entry's URL through SiteConfig, so it needs
    // a minimal sakka.toml — the bare TempDir from make_state has none.
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test Site\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();

    for i in 0..5u8 {
        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: format!("photo-{i}.png"),
                content_type: "image/png".into(),
                size: 100,
                sha256: format!("sha{i}"),
                uploaded_at: 1000 + i64::from(i),
                uploaded_by: None,
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();
    }

    let Json(entries) = list_admin(
        State(state),
        axum::Extension(AuthUser {
            id: 0,
            username: "listing-test-admin".into(),
            role: "admin".into(),
        }),
        Query(AdminMediaQuery {
            uploader: None,
            post: None,
            space: None,
            backend: None,
            limit: Some(-1),
            offset: Some(-1),
        }),
    )
    .await
    .unwrap();

    assert_eq!(
        entries.len(),
        1,
        "negative limit must clamp to the floor (1), not disable the cap"
    );
}

// ── resolve_media_url: is_private × backend-kind routing ─────────────
//
// `--features s3` only. `S3Backend::presigned_url` (proven to actually
// sign in sakka-media's own test suite) is exercised here through the
// routing logic the list handlers depend on: a private row on a
// non-local backend must be signed; a public row, or any row on the
// local backend (which always serves through the app's own gated
// `/media/{path}` route), must keep the plain backend URL unchanged.
#[cfg(feature = "s3")]
mod resolve_media_url_tests {
    use super::*;
    use sakka_content::config::BackendConfig;

    fn s3_backend_config() -> BackendConfig {
        BackendConfig {
            backend_type: "s3".into(),
            endpoint: Some("https://s3.example.com".into()),
            bucket: Some("test-bucket".into()),
            region: Some("us-west-2".into()),
            access_key: Some("AKIATEST".into()),
            secret_key: Some("secrettest".into()),
            public_url: Some("https://cdn.example.com".into()),
            path_style: false,
        }
    }

    fn local_backend_config() -> BackendConfig {
        BackendConfig {
            backend_type: "local".into(),
            endpoint: None,
            bucket: None,
            region: None,
            access_key: None,
            secret_key: None,
            public_url: None,
            path_style: false,
        }
    }

    /// Build an `AppState` with a "remote" S3 backend registered
    /// alongside the default "local" one, plus a matching `MediaConfig`
    /// so `resolve_media_url`'s `backend_base_url` /
    /// `backend_kind_for_name` calls resolve both names. `presign_get` is
    /// a pure local HMAC (SigV4) op, so building a real `S3Backend` here
    /// makes no network call.
    async fn state_with_s3_backend(
        tmp: &std::path::Path,
    ) -> (Arc<AppState>, sakka_content::config::MediaConfig) {
        let pool = sakka_db::test_support::pool().await;
        let mut state = crate::serve::test_app_state(tmp, pool).await;

        let s3_backend =
            sakka_media::s3::S3Backend::from_backend_config(&s3_backend_config(), "remote")
                .expect("valid s3 backend config");
        state.media_backends.insert(
            "remote".to_string(),
            Arc::new(s3_backend) as Arc<dyn sakka_media::MediaBackend>,
        );

        let mut media_config = sakka_content::config::MediaConfig::default();
        media_config
            .backends
            .insert("local".to_string(), local_backend_config());
        media_config
            .backends
            .insert("remote".to_string(), s3_backend_config());

        (Arc::new(state), media_config)
    }

    #[tokio::test]
    async fn private_row_on_s3_backend_gets_presigned_url() {
        let tmp = tempfile::TempDir::new().unwrap();
        let (state, media_config) = state_with_s3_backend(tmp.path()).await;

        let url =
            resolve_media_url(&state, &media_config, "remote", "space/secret.png", true).await;

        assert!(
            url.contains("X-Amz-Signature="),
            "private row on a non-local backend must get a signed URL, got: {url}"
        );
    }

    #[tokio::test]
    async fn public_row_on_s3_backend_keeps_plain_url() {
        let tmp = tempfile::TempDir::new().unwrap();
        let (state, media_config) = state_with_s3_backend(tmp.path()).await;

        let url =
            resolve_media_url(&state, &media_config, "remote", "space/public.png", false).await;

        assert_eq!(
            url, "https://cdn.example.com/space/public.png",
            "public row must keep the plain public URL unchanged, got: {url}"
        );
    }

    #[tokio::test]
    async fn private_row_on_local_backend_keeps_media_path() {
        let tmp = tempfile::TempDir::new().unwrap();
        let (state, media_config) = state_with_s3_backend(tmp.path()).await;

        let url = resolve_media_url(&state, &media_config, "local", "space/secret.png", true).await;

        assert_eq!(
            url, "/media/space/secret.png",
            "private row on the local backend must keep the app-gated /media path, got: {url}"
        );
    }

    #[tokio::test]
    async fn public_row_on_local_backend_keeps_media_path() {
        let tmp = tempfile::TempDir::new().unwrap();
        let (state, media_config) = state_with_s3_backend(tmp.path()).await;

        let url =
            resolve_media_url(&state, &media_config, "local", "space/public.png", false).await;

        assert_eq!(url, "/media/space/public.png");
    }

    #[tokio::test]
    async fn private_row_on_unregistered_s3_backend_fails_closed_to_gated_path() {
        let tmp = tempfile::TempDir::new().unwrap();
        let (state, mut media_config) = state_with_s3_backend(tmp.path()).await;

        // Declared as an s3-typed backend in config, but never inserted into
        // state.media_backends (e.g. it failed to construct at startup).
        // resolve_media_url must fail CLOSED — route through the gated /media
        // path, NOT the raw public bucket URL, which would expose the private
        // object — instead of panicking or breaking the whole list response.
        media_config.backends.insert(
            "ghost-s3".to_string(),
            BackendConfig {
                public_url: Some("https://ghost-cdn.example.com".into()),
                ..s3_backend_config()
            },
        );

        let url =
            resolve_media_url(&state, &media_config, "ghost-s3", "space/secret.png", true).await;

        assert_eq!(
            url, "/media/space/secret.png",
            "a private row whose backend isn't registered must fail closed to the gated /media \
             path, not the raw public URL, got: {url}"
        );
    }
}
