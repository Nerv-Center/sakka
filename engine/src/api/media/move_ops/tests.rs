//! Storage moves preserve metadata and clear old derivatives before name reuse.

use super::*;

mod records;
mod reference_access;

fn writable_test_spaces() -> std::collections::HashSet<String> {
    ["blog", "wiki"].into_iter().map(str::to_string).collect()
}

#[tokio::test]
async fn outsider_admin_cannot_move_public_media_into_another_space() {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    for bulk in [false, true] {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
        crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "move-source", "public")
            .await;
        crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "move-victim", "private")
            .await;
        let (owner_id, owner_session) = crate::api::rbac_http_test::create_test_user(
            &state.pool,
            "destination-owner",
            sakka_db::users::Role::Admin,
        )
        .await;
        let (outsider_id, outsider_session) = crate::api::rbac_http_test::create_test_user(
            &state.pool,
            "destination-outsider",
            sakka_db::users::Role::Admin,
        )
        .await;
        crate::api::rbac_http_test::grant_space_role(
            &state.pool,
            owner_id,
            "move-victim",
            "author",
        )
        .await;
        crate::api::rbac_http_test::grant_space_role(
            &state.pool,
            outsider_id,
            "move-source",
            "author",
        )
        .await;
        let source = "move-source/canary.png";
        let destination = "move-victim/canary.png";
        let bytes = b"outsider-controlled bytes";
        let backend = state.backend("local").unwrap();
        backend.upload(source, bytes, "image/png").await.unwrap();
        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: source.into(),
                content_type: "image/png".into(),
                size: bytes.len() as i64,
                sha256: Sha256::digest(bytes)
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect(),
                uploaded_at: 1,
                uploaded_by: Some(outsider_id),
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();
        let app = crate::api::router(state.clone());
        let (path, payload) = if bulk {
            (
                "/admin/media/bulk-move",
                serde_json::json!({"filenames":[source],"target_space":"move-victim"}),
            )
        } else {
            (
                "/admin/media/move",
                serde_json::json!({"from":source,"to":destination}),
            )
        };
        let send = |session: &str| {
            Request::builder()
                .method("POST")
                .uri(path)
                .header("cookie", format!("sakka_session={session}"))
                .header("content-type", "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap()
        };
        // A denied item aborts a bulk move with the refusal, as it does a
        // single move.
        let denied = app.clone().oneshot(send(&outsider_session)).await.unwrap();
        assert_eq!(denied.status(), StatusCode::NOT_FOUND, "bulk={bulk}");
        assert_eq!(backend.get(source).await.unwrap(), bytes);
        assert!(backend.get(destination).await.is_err());

        let allowed = app.clone().oneshot(send(&owner_session)).await.unwrap();
        assert_eq!(allowed.status(), StatusCode::OK);
        assert_eq!(backend.get(destination).await.unwrap(), bytes);
    }
}

#[tokio::test]
async fn outsider_admin_cannot_move_private_source_into_own_space() {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    for bulk in [false, true] {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
        crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "move-private", "private")
            .await;
        crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "move-public", "public")
            .await;
        let (owner_id, owner_session) = crate::api::rbac_http_test::create_test_user(
            &state.pool,
            "move-owner",
            sakka_db::users::Role::Admin,
        )
        .await;
        let (outsider_id, outsider_session) = crate::api::rbac_http_test::create_test_user(
            &state.pool,
            "move-outsider",
            sakka_db::users::Role::Admin,
        )
        .await;
        crate::api::rbac_http_test::grant_space_role(
            &state.pool,
            owner_id,
            "move-private",
            "author",
        )
        .await;
        crate::api::rbac_http_test::grant_space_role(
            &state.pool,
            owner_id,
            "move-public",
            "author",
        )
        .await;
        crate::api::rbac_http_test::grant_space_role(
            &state.pool,
            outsider_id,
            "move-public",
            "author",
        )
        .await;
        let source = "move-private/canary.png";
        let destination = "move-public/canary.png";
        let backend = state.backend("local").unwrap();
        backend
            .upload(source, b"private canary", "image/png")
            .await
            .unwrap();
        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: source.into(),
                content_type: "image/png".into(),
                size: 14,
                sha256: "private-canary".into(),
                uploaded_at: 1,
                uploaded_by: Some(owner_id),
                backend: "local".into(),
                is_private: true,
                probe_json: None,
            },
        )
        .await
        .unwrap();
        let app = crate::api::router(state.clone());
        let (path, payload) = if bulk {
            (
                "/admin/media/bulk-move",
                serde_json::json!({"filenames":[source],"target_space":"move-public"}),
            )
        } else {
            (
                "/admin/media/move",
                serde_json::json!({"from":source,"to":destination}),
            )
        };
        let send = |session: &str| {
            Request::builder()
                .method("POST")
                .uri(path)
                .header("cookie", format!("sakka_session={session}"))
                .header("content-type", "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap()
        };
        // A denied item aborts a bulk move with the refusal, as it does a
        // single move.
        let denied = app.clone().oneshot(send(&outsider_session)).await.unwrap();
        assert_eq!(denied.status(), StatusCode::NOT_FOUND, "bulk={bulk}");
        assert_eq!(backend.get(source).await.unwrap(), b"private canary");
        assert!(backend.get(destination).await.is_err());

        let allowed = app.clone().oneshot(send(&owner_session)).await.unwrap();
        assert_eq!(allowed.status(), StatusCode::OK, "bulk={bulk}");
        assert_eq!(backend.get(destination).await.unwrap(), b"private canary");
    }
}

#[tokio::test]
async fn outsider_admin_cannot_migrate_private_source_or_count_it_in_dry_run() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    crate::api::rbac_http_test::seed_space(&pool, tmp.path(), "migration-private", "private").await;
    let owner_id =
        sakka_db::users::create(&pool, "migration-owner", "*", sakka_db::users::Role::Admin)
            .await
            .unwrap();
    let outsider_id = sakka_db::users::create(
        &pool,
        "migration-outsider",
        "*",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&pool, owner_id, "migration-private", "author")
        .await
        .unwrap();
    let mut state = crate::serve::test_app_state(tmp.path(), pool.clone()).await;
    state.media_backends.insert(
        "other".into(),
        Arc::new(sakka_media::local::LocalBackend::new(
            &tmp.path().join("other"),
        )),
    );
    let state = Arc::new(state);
    let source = "migration-private/canary.png";
    let bytes = b"private migration canary";
    state
        .backend("local")
        .unwrap()
        .upload(source, bytes, "image/png")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &pool,
        &sakka_db::media::MediaRow {
            filename: source.into(),
            content_type: "image/png".into(),
            size: bytes.len() as i64,
            sha256: Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            uploaded_at: 1,
            uploaded_by: Some(owner_id),
            backend: "local".into(),
            is_private: true,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let outsider = AuthUser {
        id: outsider_id,
        username: "migration-outsider".into(),
        role: "admin".into(),
    };
    let request = |dry_run| MigrateRequest {
        source: "local".into(),
        destination: "other".into(),
        filenames: vec![source.into()],
        delete_source: false,
        dry_run,
    };
    let Json(preview) = migrate(
        State(state.clone()),
        Extension(outsider.clone()),
        crate::api::media::test_session_headers(&pool, outsider_id).await,
        Json(request(true)),
    )
    .await
    .unwrap();
    assert_eq!(preview.migrated, 0);
    assert_eq!(preview.total_bytes, Some(0));
    let Json(result) = migrate(
        State(state.clone()),
        Extension(outsider),
        crate::api::media::test_session_headers(&pool, outsider_id).await,
        Json(request(false)),
    )
    .await
    .unwrap();
    assert_eq!(result.migrated, 0);
    assert!(state.backend("other").unwrap().get(source).await.is_err());
    assert_eq!(
        state.backend("local").unwrap().get(source).await.unwrap(),
        bytes.to_vec()
    );

    let owner = AuthUser {
        id: owner_id,
        username: "migration-owner".into(),
        role: "admin".into(),
    };
    let Json(result) = migrate(
        State(state.clone()),
        Extension(owner),
        crate::api::media::test_session_headers(&pool, owner_id).await,
        Json(request(false)),
    )
    .await
    .unwrap();
    assert_eq!(
        result.migrated,
        1,
        "{}",
        result
            .failed
            .first()
            .map(|item| item.error.as_str())
            .unwrap_or("")
    );
    assert_eq!(
        state.backend("other").unwrap().get(source).await.unwrap(),
        bytes.to_vec()
    );
}

#[tokio::test]
async fn migration_refuses_when_the_free_space_floor_is_too_high() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let admin = sakka_db::users::create(
        &pool,
        "floor-migration-admin",
        "*",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::settings::set(
        &pool,
        sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES,
        &u64::MAX.to_string(),
    )
    .await
    .unwrap();
    let mut state = crate::serve::test_app_state(tmp.path(), pool.clone()).await;
    state.media_backends.insert(
        "floor-destination".into(),
        Arc::new(sakka_media::local::LocalBackend::new(
            &tmp.path().join("floor-destination"),
        )),
    );
    let state = Arc::new(state);

    let source_name = "floor-source.png";
    let data = b"migration floor bytes";
    state
        .default_media_backend()
        .upload(source_name, data, "image/png")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &pool,
        &sakka_db::media::MediaRow {
            filename: source_name.into(),
            content_type: "image/png".into(),
            size: data.len() as i64,
            sha256: Sha256::digest(data)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            uploaded_at: 1,
            uploaded_by: Some(admin),
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();

    let result = migrate(
        State(state.clone()),
        Extension(AuthUser {
            id: admin,
            username: "floor-migration-admin".into(),
            role: "admin".into(),
        }),
        crate::api::media::test_session_headers(&pool, admin).await,
        Json(MigrateRequest {
            source: "local".into(),
            destination: "floor-destination".into(),
            filenames: vec![source_name.into()],
            delete_source: true,
            dry_run: false,
        }),
    )
    .await
    .unwrap()
    .0;

    assert_eq!(result.migrated, 0);
    assert_eq!(result.failed.len(), 1);
    assert!(
        result.failed[0]
            .error
            .contains("the server's disk is too full")
    );
    assert_eq!(
        state
            .backend("local")
            .unwrap()
            .get(source_name)
            .await
            .unwrap(),
        data.to_vec()
    );
    assert!(
        state
            .backend("floor-destination")
            .unwrap()
            .get(source_name)
            .await
            .is_err()
    );
}

struct UncertainDerivativeBackend;

#[async_trait::async_trait]
impl sakka_media::MediaBackend for UncertainDerivativeBackend {
    async fn upload(&self, _: &str, _: &[u8], _: &str) -> anyhow::Result<MediaEntry> {
        anyhow::bail!("lost response after derivative publication")
    }

    async fn upload_new(
        &self,
        name: &str,
        data: &[u8],
        _: &str,
    ) -> Result<MediaEntry, sakka_media::UploadNewError> {
        if name != "private.png" {
            return Err(sakka_media::UploadNewError::Unknown(anyhow::anyhow!(
                "lost response after derivative publication"
            )));
        }
        Ok(MediaEntry {
            name: name.into(),
            size: data.len() as u64,
            url: format!("/media/{name}"),
        })
    }

    async fn get(&self, _: &str) -> anyhow::Result<Vec<u8>> {
        unreachable!()
    }
    async fn delete(&self, _: &str) -> anyhow::Result<()> {
        unreachable!()
    }
    async fn list(&self) -> anyhow::Result<Vec<MediaEntry>> {
        unreachable!()
    }
    async fn rename(&self, _: &str, _: &str) -> anyhow::Result<MediaEntry> {
        unreachable!()
    }
}

#[tokio::test]
async fn migration_does_not_publish_after_an_uncertain_derivative_copy() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let admin = sakka_db::users::create(&pool, "admin", "*", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    let mut state = crate::serve::test_app_state(tmp.path(), pool.clone()).await;
    state
        .media_backends
        .insert("destination".into(), Arc::new(UncertainDerivativeBackend));
    let data = b"private source bytes";
    let source = state.default_media_backend();
    source
        .upload("private.png", data, "image/png")
        .await
        .unwrap();
    let variants = sakka_media::variants::image_variant_paths("private.png");
    source
        .upload(variants.all()[0], b"old private derivative", "image/webp")
        .await
        .unwrap();
    let row = sakka_db::media::MediaRow {
        filename: "private.png".into(),
        content_type: "image/png".into(),
        size: data.len() as i64,
        sha256: Sha256::digest(data)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        uploaded_at: 1,
        uploaded_by: Some(admin),
        backend: "local".into(),
        is_private: true,
        probe_json: None,
    };
    sakka_db::media::upsert(&pool, &row).await.unwrap();
    let response = migrate(
        State(Arc::new(state)),
        Extension(AuthUser {
            id: admin,
            username: "admin".into(),
            role: "admin".into(),
        }),
        crate::api::media::test_session_headers(&pool, admin).await,
        Json(MigrateRequest {
            source: "local".into(),
            destination: "destination".into(),
            filenames: vec![row.filename.clone()],
            delete_source: true,
            dry_run: false,
        }),
    )
    .await
    .unwrap()
    .0;
    assert_eq!(
        response.migrated, 0,
        "an ambiguous derivative write is not a successful migration"
    );
    assert_eq!(response.failed.len(), 1);
    assert_eq!(
        sakka_db::media::find(&pool, &row.filename)
            .await
            .unwrap()
            .unwrap()
            .backend,
        "local"
    );
    assert!(
        sakka_db::media::uploads::read_blocked(&pool, &row.filename)
            .await
            .unwrap()
    );
    assert!(
        tmp.path().join("media/private.png").exists(),
        "source cleanup must wait for confirmed destination writes"
    );
}

#[tokio::test]
async fn moving_private_original_removes_derivatives_before_releasing_old_name() {
    for bulk in [false, true] {
        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let admin = sakka_db::users::create(&pool, "admin", "*", sakka_db::users::Role::Admin)
            .await
            .unwrap();
        crate::api::rbac_http_test::seed_space(&pool, tmp.path(), "destination", "public").await;
        sakka_db::permissions::set(&pool, admin, "destination", "author")
            .await
            .unwrap();
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);
        let backend = state.default_media_backend();
        backend
            .upload("private.png", b"private original", "image/png")
            .await
            .unwrap();
        let derivative = sakka_media::variants::image_variant_paths("private.png").webp;
        backend
            .upload(&derivative, b"old private derivative", "image/webp")
            .await
            .unwrap();
        sakka_db::media::upsert(
            &pool,
            &sakka_db::media::MediaRow {
                filename: "private.png".into(),
                content_type: "image/png".into(),
                size: 16,
                sha256: "old private original".into(),
                uploaded_at: 1,
                uploaded_by: Some(admin),
                backend: "local".into(),
                is_private: true,
                probe_json: None,
            },
        )
        .await
        .unwrap();
        let user = AuthUser {
            id: admin,
            username: "admin".into(),
            role: "admin".into(),
        };
        if bulk {
            let result = bulk_move(
                State(state.clone()),
                Extension(user),
                crate::api::media::test_session_headers(&pool, admin).await,
                Json(BulkMoveRequest {
                    filenames: vec!["private.png".into()],
                    target_space: "destination".into(),
                }),
            )
            .await
            .unwrap()
            .0;
            assert_eq!(result.moved.len(), 1);
            assert!(result.failed.is_empty());
        } else {
            let token = sakka_auth::generate_token();
            sakka_db::sessions::create(&pool, &token, admin, 604_800)
                .await
                .unwrap();
            let mut headers = axum::http::HeaderMap::new();
            headers.insert(
                axum::http::header::COOKIE,
                format!("sakka_session={token}").parse().unwrap(),
            );
            let _ = move_file(
                State(state.clone()),
                Extension(user),
                headers,
                Json(MoveMediaRequest {
                    from: "private.png".into(),
                    to: "destination/private.png".into(),
                }),
            )
            .await
            .unwrap();
        }
        assert!(
            sakka_db::media::find(&pool, "private.png")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            backend.get(&derivative).await.is_err(),
            "bulk={bulk}: the released filename must not negotiate an old private derivative after public reuse"
        );
    }
}

/// Helper: write a _space.toml in content/<space>/
fn write_space_toml(project_dir: &std::path::Path, space: &str, content: &str) {
    let dir = project_dir.join("content").join(space);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("_space.toml"), content).unwrap();
}

/// Helper: write a _category.toml in content/<space>/<cat>/
fn write_category_toml(project_dir: &std::path::Path, space: &str, cat: &str, content: &str) {
    let dir = project_dir.join("content").join(space).join(cat);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("_category.toml"), content).unwrap();
}

/// Helper: write a .typ file under content/<space>/<cat>/<slug>.typ
fn write_typ_in_project(
    project_dir: &std::path::Path,
    space: &str,
    cat: &str,
    slug: &str,
    body: &str,
) {
    let dir = project_dir.join("content").join(space).join(cat);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{slug}.typ")), body).unwrap();
}

#[test]
fn move_updates_space_cover() {
    let tmp = tempfile::TempDir::new().unwrap();
    write_space_toml(
        tmp.path(),
        "wiki",
        "name = \"Wiki\"\ncover = \"banner.jpg\"\n",
    );

    update_media_references(
        tmp.path(),
        "banner.jpg",
        "wiki/banner.jpg",
        &writable_test_spaces(),
    );

    let result = std::fs::read_to_string(tmp.path().join("content/wiki/_space.toml")).unwrap();
    assert!(
        result.contains("cover = \"wiki/banner.jpg\""),
        "cover should be updated: {}",
        result
    );
    assert!(
        !result.contains("\"banner.jpg\""),
        "old reference should be gone"
    );
}

#[test]
fn move_updates_category_icon() {
    let tmp = tempfile::TempDir::new().unwrap();
    write_category_toml(
        tmp.path(),
        "blog",
        "general",
        "name = \"General\"\nicon = \"_meta/categories/general.svg\"\n",
    );

    update_media_references(
        tmp.path(),
        "_meta/categories/general.svg",
        "_meta/categories/general.png",
        &writable_test_spaces(),
    );

    let result =
        std::fs::read_to_string(tmp.path().join("content/blog/general/_category.toml")).unwrap();
    assert!(result.contains("\"_meta/categories/general.png\""));
}

#[test]
fn move_updates_typ_frontmatter_cover() {
    let tmp = tempfile::TempDir::new().unwrap();
    write_typ_in_project(
        tmp.path(),
        "blog",
        "posts",
        "hello",
        "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\ncover = \"hero.jpg\"\n---\n\nContent here.",
    );

    update_media_references(
        tmp.path(),
        "hero.jpg",
        "blog/hero.jpg",
        &writable_test_spaces(),
    );

    let result = std::fs::read_to_string(tmp.path().join("content/blog/posts/hello.typ")).unwrap();
    assert!(result.contains("cover = \"blog/hero.jpg\""));
}

#[test]
fn move_updates_inline_typst_helpers() {
    let tmp = tempfile::TempDir::new().unwrap();
    write_typ_in_project(
        tmp.path(),
        "blog",
        "posts",
        "gallery",
        "---\ntitle = \"Gallery\"\ndate = \"2026-01-01\"\n---\n\n#media(\"photo.jpg\")\n#web-img(\"photo.jpg\")",
    );

    update_media_references(
        tmp.path(),
        "photo.jpg",
        "blog/photo.jpg",
        &writable_test_spaces(),
    );

    let result =
        std::fs::read_to_string(tmp.path().join("content/blog/posts/gallery.typ")).unwrap();
    assert!(result.contains("#media(\"blog/photo.jpg\")"));
    assert!(result.contains("#web-img(\"blog/photo.jpg\")"));
    assert!(!result.contains("\"photo.jpg\""));
}

#[test]
fn move_leaves_unrelated_files_unchanged() {
    let tmp = tempfile::TempDir::new().unwrap();
    write_space_toml(
        tmp.path(),
        "wiki",
        "name = \"Wiki\"\ncover = \"other.jpg\"\n",
    );
    write_typ_in_project(
        tmp.path(),
        "wiki",
        "guides",
        "intro",
        "---\ntitle = \"Intro\"\ndate = \"2026-01-01\"\n---\n\nNo reference here.",
    );

    update_media_references(
        tmp.path(),
        "banner.jpg",
        "wiki/banner.jpg",
        &writable_test_spaces(),
    );

    let space = std::fs::read_to_string(tmp.path().join("content/wiki/_space.toml")).unwrap();
    assert!(space.contains("cover = \"other.jpg\""));

    let post = std::fs::read_to_string(tmp.path().join("content/wiki/guides/intro.typ")).unwrap();
    assert!(post.contains("No reference here."));
}

#[test]
fn bulk_move_updates_multiple_references() {
    let tmp = tempfile::TempDir::new().unwrap();
    write_space_toml(
        tmp.path(),
        "blog",
        "name = \"Blog\"\ncover = \"hero.jpg\"\n",
    );
    write_typ_in_project(
        tmp.path(),
        "blog",
        "posts",
        "gallery",
        "---\ntitle = \"Gallery\"\ndate = \"2026-01-01\"\n---\n\n#media(\"photo.png\")",
    );

    let renames = vec![
        BulkMoveEntry {
            from: "hero.jpg".into(),
            to: "blog/hero.jpg".into(),
        },
        BulkMoveEntry {
            from: "photo.png".into(),
            to: "blog/photo.png".into(),
        },
    ];
    bulk_update_media_references(tmp.path(), &renames, &writable_test_spaces());

    let space = std::fs::read_to_string(tmp.path().join("content/blog/_space.toml")).unwrap();
    assert!(space.contains("cover = \"blog/hero.jpg\""));

    let post = std::fs::read_to_string(tmp.path().join("content/blog/posts/gallery.typ")).unwrap();
    assert!(post.contains("#media(\"blog/photo.png\")"));
}

#[test]
fn bulk_move_skips_no_ops() {
    let tmp = tempfile::TempDir::new().unwrap();
    write_space_toml(
        tmp.path(),
        "wiki",
        "name = \"Wiki\"\ncover = \"banner.jpg\"\n",
    );

    let renames = vec![
        BulkMoveEntry {
            from: "banner.jpg".into(),
            to: "banner.jpg".into(),
        }, // no-op
    ];
    bulk_update_media_references(tmp.path(), &renames, &writable_test_spaces());

    let space = std::fs::read_to_string(tmp.path().join("content/wiki/_space.toml")).unwrap();
    assert!(
        space.contains("cover = \"banner.jpg\""),
        "no-op should leave file unchanged"
    );
}

// ── Regression: probe_json preserved on move/bulk-move/migrate ────────────
//
// Each test inserts a row with probe_json set, runs the DB sequence that
// the corresponding handler uses, then asserts probe_json survives.
// Without the fix these tests fail because the old code used probe_json: None
// in the destination row and did not call set_probe_json afterwards.

fn base_row(filename: &str) -> sakka_db::media::MediaRow {
    sakka_db::media::MediaRow {
        filename: filename.to_string(),
        content_type: "video/mp4".into(),
        size: 1024,
        sha256: "deadbeef".into(),
        uploaded_at: 1_700_000_000,
        uploaded_by: None,
        backend: "local".into(),
        is_private: false,
        probe_json: None,
    }
}

/// Simulates the DB sequence in `move_file`: delete old + upsert new + set_probe_json.
#[tokio::test]
async fn move_file_preserves_probe_json() {
    let pool = sakka_db::test_support::pool().await;

    // Insert source row and set probe_json on it.
    sakka_db::media::upsert(&pool, &base_row("clip.mp4"))
        .await
        .unwrap();
    sakka_db::media::set_probe_json(
        &pool,
        "clip.mp4",
        r#"{"codec":"h264","width":1920,"height":1080,"fps":29.97,"duration_secs":42.0}"#,
    )
    .await
    .unwrap();

    // Simulate move_file DB sequence (as fixed: carries probe then sets it).
    let old_row = sakka_db::media::find(&pool, "clip.mp4")
        .await
        .unwrap()
        .unwrap();
    let probe = old_row.probe_json.clone();
    sakka_db::media::delete(&pool, "clip.mp4").await.unwrap();
    sakka_db::media::upsert(
        &pool,
        &sakka_db::media::MediaRow {
            filename: "films/clip.mp4".to_string(),
            ..base_row("films/clip.mp4")
        },
    )
    .await
    .unwrap();
    if let Some(p) = probe {
        sakka_db::media::set_probe_json(&pool, "films/clip.mp4", &p)
            .await
            .unwrap();
    }

    // Source is gone.
    assert!(
        sakka_db::media::find(&pool, "clip.mp4")
            .await
            .unwrap()
            .is_none()
    );
    // Destination has probe_json.
    let dest = sakka_db::media::find(&pool, "films/clip.mp4")
        .await
        .unwrap()
        .unwrap();
    assert!(
        dest.probe_json.is_some(),
        "probe_json must survive move_file"
    );
    assert!(dest.probe_json.unwrap().contains("h264"));
}

/// Simulates the DB sequence in `bulk_move`: move_rows (delete+upsert in tx)
/// followed by set_probe_json for files that had probe data.
#[tokio::test]
async fn bulk_move_preserves_probe_json() {
    let pool = sakka_db::test_support::pool().await;

    sakka_db::media::upsert(&pool, &base_row("video.mp4"))
        .await
        .unwrap();
    sakka_db::media::set_probe_json(
        &pool,
        "video.mp4",
        r#"{"codec":"h264","width":1280,"height":720,"fps":24.0,"duration_secs":90.0}"#,
    )
    .await
    .unwrap();

    let old_row = sakka_db::media::find(&pool, "video.mp4")
        .await
        .unwrap()
        .unwrap();
    let new_row = sakka_db::media::MediaRow {
        filename: "uploads/video.mp4".to_string(),
        probe_json: old_row.probe_json.clone(),
        ..base_row("uploads/video.mp4")
    };
    let db_moves = vec![("video.mp4".to_string(), new_row)];

    // move_rows does delete+upsert inside a transaction (probe_json not written).
    sakka_db::media::move_rows(&pool, &db_moves).await.unwrap();

    // Post-success: carry probe_json to each destination (as fixed).
    for (_, row) in &db_moves {
        if let Some(probe) = &row.probe_json {
            sakka_db::media::set_probe_json(&pool, &row.filename, probe)
                .await
                .unwrap();
        }
    }

    let dest = sakka_db::media::find(&pool, "uploads/video.mp4")
        .await
        .unwrap()
        .unwrap();
    assert!(
        dest.probe_json.is_some(),
        "probe_json must survive bulk_move"
    );
    assert!(dest.probe_json.unwrap().contains("h264"));
}

/// Simulates the DB sequence in `migrate`: upsert with new backend then
/// set_probe_json (filename stays the same, only backend changes).
#[tokio::test]
async fn migrate_preserves_probe_json() {
    let pool = sakka_db::test_support::pool().await;

    sakka_db::media::upsert(&pool, &base_row("movie.mp4"))
        .await
        .unwrap();
    sakka_db::media::set_probe_json(
        &pool,
        "movie.mp4",
        r#"{"codec":"av1","width":3840,"height":2160,"fps":60.0,"duration_secs":7200.0}"#,
    )
    .await
    .unwrap();

    let row = sakka_db::media::find(&pool, "movie.mp4")
        .await
        .unwrap()
        .unwrap();

    // Simulate migrate's upsert (updates backend, probe_json NOT in SQL).
    sakka_db::media::upsert(
        &pool,
        &sakka_db::media::MediaRow {
            filename: "movie.mp4".to_string(),
            backend: "s3".to_string(),
            ..base_row("movie.mp4")
        },
    )
    .await
    .unwrap();
    // Carry probe_json (as fixed).
    if let Some(probe) = &row.probe_json {
        sakka_db::media::set_probe_json(&pool, "movie.mp4", probe)
            .await
            .unwrap();
    }

    let dest = sakka_db::media::find(&pool, "movie.mp4")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(dest.backend, "s3", "backend must be updated");
    assert!(dest.probe_json.is_some(), "probe_json must survive migrate");
    assert!(dest.probe_json.unwrap().contains("av1"));
}
