use super::*;

// --- Path traversal (validate_slug from parent mod) ---

#[test]
fn path_traversal_rejected() {
    use super::super::validate_slug;

    assert!(validate_slug("..").is_err(), ".. should be rejected");
    assert!(validate_slug(".").is_err(), ". should be rejected");
    assert!(validate_slug("../etc/passwd").is_err());
    assert!(validate_slug("..\\windows\\system32").is_err());
    assert!(
        validate_slug("foo/bar").is_err(),
        "slash should be rejected"
    );
    assert!(
        validate_slug("foo\\bar").is_err(),
        "backslash should be rejected"
    );
    assert!(validate_slug("").is_err(), "empty slug should be rejected");
    assert!(
        validate_slug("foo\0bar").is_err(),
        "null byte should be rejected"
    );
}

#[test]
fn valid_slugs_accepted() {
    use super::super::validate_slug;

    assert!(validate_slug("hello-world").is_ok());
    assert!(validate_slug("post-123").is_ok());
    assert!(validate_slug("a").is_ok());
    assert!(validate_slug("my_post").is_ok());
}

// --- Usage scanning (filesystem-based) ---

/// Helper: create a .typ file inside content/<space>/<category>/<slug>.typ
fn write_typ(content_dir: &std::path::Path, space: &str, cat: &str, slug: &str, body: &str) {
    let dir = content_dir.join(space).join(cat);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{slug}.typ")), body).unwrap();
}

/// Scan a temp content dir for references to `needle`.
fn scan_usage(content_dir: &std::path::Path, filename: &str) -> Vec<MediaUsage> {
    let needle = format!("\"{}\"", filename);
    let mut results = Vec::new();

    for entry in walkdir::WalkDir::new(content_dir)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("typ") {
            continue;
        }
        let content = std::fs::read_to_string(path).unwrap();
        if !content.contains(&needle) {
            continue;
        }

        let rel = path.strip_prefix(content_dir).unwrap();
        let components: Vec<_> = rel.components().collect();
        if components.len() != 3 {
            continue;
        }

        let space = components[0].as_os_str().to_string_lossy().to_string();
        let category = components[1].as_os_str().to_string_lossy().to_string();
        let slug = path.file_stem().unwrap().to_string_lossy().to_string();

        let title = content
            .lines()
            .find(|l| l.starts_with("// title:"))
            .map(|l| l.trim_start_matches("// title:").trim().to_string())
            .unwrap_or_else(|| slug.clone());

        results.push(MediaUsage {
            space,
            category,
            slug,
            title,
        });
    }
    results
}

#[test]
fn usage_finds_matching_posts() {
    let tmp = tempfile::TempDir::new().unwrap();
    let content = tmp.path();

    write_typ(
        content,
        "blog",
        "tutorials",
        "getting-started",
        "// title: Getting Started Guide\n#media(\"photo.jpg\")",
    );
    write_typ(
        content,
        "blog",
        "general",
        "about",
        "// title: About Us\nSome text with #web-img(\"photo.jpg\") embedded.",
    );
    write_typ(
        content,
        "wiki",
        "guides",
        "overview",
        "// title: Overview\nNo reference to the file here.",
    );

    let results = scan_usage(content, "photo.jpg");
    assert_eq!(results.len(), 2);
    assert!(
        results
            .iter()
            .any(|r| r.slug == "getting-started" && r.title == "Getting Started Guide")
    );
    assert!(
        results
            .iter()
            .any(|r| r.slug == "about" && r.title == "About Us")
    );
}

#[test]
fn usage_returns_empty_when_no_matches() {
    let tmp = tempfile::TempDir::new().unwrap();
    let content = tmp.path();

    write_typ(
        content,
        "blog",
        "posts",
        "hello",
        "// title: Hello World\nNo media here.",
    );

    let results = scan_usage(content, "nonexistent.png");
    assert!(results.is_empty());
}

#[test]
fn usage_title_falls_back_to_slug() {
    let tmp = tempfile::TempDir::new().unwrap();
    let content = tmp.path();

    write_typ(
        content,
        "blog",
        "posts",
        "untitled",
        "No title frontmatter.\n#carousel(\"banner.png\")",
    );

    let results = scan_usage(content, "banner.png");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].title, "untitled");
}

// --- Upload `is_private` default-from-space-visibility ---

/// Build a minimal `SpaceRow` with the given slug and visibility.
fn space_row(slug: &str, visibility: &str) -> sakka_db::spaces::SpaceRow {
    sakka_db::spaces::SpaceRow {
        slug: slug.into(),
        name: slug.into(),
        description: None,
        theme: None,
        space_type: "wiki".into(),
        layout: None,
        sections_json: None,
        cover: None,
        cover_remix_id: None,
        visibility: visibility.parse().unwrap(),
        default_visibility: None,
        default_license: None,
        sort_order: 0,
        backend_name: None,
        git_remote: None,
        cover_video: None,
        card_label: None,
        accent_color: None,
        card_source: None,
        card_animation: None,
    }
}

/// Mimic the upload handler's row-write path for a single file: derive
/// `is_private` from the home space and insert via the shared helper.
/// Bypasses multipart parsing and backend upload so the test can focus
/// on the visibility-derivation contract.
async fn upload_for_test(
    pool: &sakka_db::Pool,
    auth_user: &AuthUser,
    filename: &str,
    bytes: &[u8],
) -> anyhow::Result<()> {
    use sha2::{Digest, Sha256};
    let sha = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect::<String>();
    let is_private = derive_is_private_from_space(pool, filename).await;
    insert_uploaded_media_row(
        pool,
        &sakka_db::media::MediaRow {
            filename: filename.to_string(),
            content_type: "image/png".into(),
            size: bytes.len() as i64,
            sha256: sha,
            uploaded_at: chrono::Utc::now().timestamp(),
            uploaded_by: if auth_user.id != 0 {
                Some(auth_user.id)
            } else {
                None
            },
            backend: "local".into(),
            is_private,
            probe_json: None,
        },
    )
    .await
}

#[tokio::test]
async fn upload_to_private_space_defaults_is_private_true() {
    use crate::api::posts::tests::make_state;

    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    sakka_db::spaces::insert(&state.pool, &space_row("private-notes", "private"))
        .await
        .unwrap();

    let user_id = sakka_db::users::create(
        &state.pool,
        "alice_priv",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "private-notes", "author")
        .await
        .unwrap();

    let auth_user = AuthUser {
        id: user_id,
        username: "alice_priv".into(),
        role: "admin".into(),
    };

    upload_for_test(
        &state.pool,
        &auth_user,
        "private-notes/cover.png",
        b"png-bytes",
    )
    .await
    .unwrap();

    let row = sakka_db::media::find(&state.pool, "private-notes/cover.png")
        .await
        .unwrap()
        .unwrap();
    assert!(
        row.is_private,
        "file uploaded to private space should default to is_private=true"
    );
}

#[tokio::test]
async fn upload_to_public_space_defaults_is_private_false() {
    use crate::api::posts::tests::make_state;

    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    sakka_db::spaces::insert(&state.pool, &space_row("public-blog", "public"))
        .await
        .unwrap();

    let user_id = sakka_db::users::create(
        &state.pool,
        "alice_pub",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "public-blog", "author")
        .await
        .unwrap();

    let auth_user = AuthUser {
        id: user_id,
        username: "alice_pub".into(),
        role: "admin".into(),
    };

    upload_for_test(
        &state.pool,
        &auth_user,
        "public-blog/cover.png",
        b"png-bytes",
    )
    .await
    .unwrap();

    let row = sakka_db::media::find(&state.pool, "public-blog/cover.png")
        .await
        .unwrap()
        .unwrap();
    assert!(
        !row.is_private,
        "file uploaded to public space should default to is_private=false"
    );
}

#[tokio::test]
async fn upload_unscoped_defaults_is_private_false() {
    use crate::api::posts::tests::make_state;

    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "carol_un",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let auth_user = AuthUser {
        id: user_id,
        username: "carol_un".into(),
        role: "admin".into(),
    };

    upload_for_test(&state.pool, &auth_user, "global-logo.png", b"png-bytes")
        .await
        .unwrap();

    let row = sakka_db::media::find(&state.pool, "global-logo.png")
        .await
        .unwrap()
        .unwrap();
    assert!(
        !row.is_private,
        "unscoped file should default to is_private=false (public)"
    );
}

// ── set_visibility endpoint ────────────────────────────────────────

#[tokio::test]
async fn set_visibility_endpoint_toggles_to_private() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    let space_row = sakka_db::spaces::SpaceRow {
        slug: "blog".into(),
        name: "Blog".into(),
        description: None,
        theme: None,
        space_type: "blog".into(),
        layout: None,
        cover: None,
        cover_remix_id: None,
        visibility: "public".parse().unwrap(),
        default_visibility: None,
        default_license: None,
        sort_order: 0,
        backend_name: None,
        git_remote: None,
        sections_json: None,
        cover_video: None,
        card_label: None,
        accent_color: None,
        card_source: None,
        card_animation: None,
    };
    sakka_db::spaces::insert(&state.pool, &space_row)
        .await
        .unwrap();
    let user_id = sakka_db::users::create(
        &state.pool,
        "alice",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "blog", "author")
        .await
        .unwrap();

    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "blog/photo.png".into(),
            content_type: "image/png".into(),
            size: 100,
            sha256: "deadbeef".into(),
            uploaded_at: 1000,
            uploaded_by: Some(user_id),
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();

    let auth = crate::api::auth::AuthUser {
        id: user_id,
        username: "alice".into(),
        role: "admin".into(),
    };
    let res = set_visibility(
        axum::extract::State(state.clone()),
        axum::Extension(auth),
        axum::extract::Path("blog/photo.png".into()),
        axum::Json(SetVisibilityRequest { is_private: true }),
    )
    .await
    .expect("set_visibility should succeed");
    assert!(res.0.is_private);

    let row = sakka_db::media::find(&state.pool, "blog/photo.png")
        .await
        .unwrap()
        .unwrap();
    assert!(row.is_private);
}

#[tokio::test]
async fn set_visibility_endpoint_rejects_unauthenticated() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "test.png".into(),
            content_type: "image/png".into(),
            size: 100,
            sha256: "deadbeef".into(),
            uploaded_at: 1000,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();

    let anon = crate::api::auth::AuthUser {
        id: 0,
        username: "".into(),
        role: "".into(),
    };
    let err = set_visibility(
        axum::extract::State(state.clone()),
        axum::Extension(anon),
        axum::extract::Path("test.png".into()),
        axum::Json(SetVisibilityRequest { is_private: true }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn set_visibility_endpoint_rejects_non_space_writer() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    let space_row = sakka_db::spaces::SpaceRow {
        slug: "blog".into(),
        name: "Blog".into(),
        description: None,
        theme: None,
        space_type: "blog".into(),
        layout: None,
        cover: None,
        cover_remix_id: None,
        visibility: "public".parse().unwrap(),
        default_visibility: None,
        default_license: None,
        sort_order: 0,
        backend_name: None,
        git_remote: None,
        sections_json: None,
        cover_video: None,
        card_label: None,
        accent_color: None,
        card_source: None,
        card_animation: None,
    };
    sakka_db::spaces::insert(&state.pool, &space_row)
        .await
        .unwrap();
    let alice_id = sakka_db::users::create(
        &state.pool,
        "alice",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, alice_id, "blog", "author")
        .await
        .unwrap();

    let bob_id = sakka_db::users::create(
        &state.pool,
        "bob",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    // Bob has NO role in "blog".

    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "blog/photo.png".into(),
            content_type: "image/png".into(),
            size: 100,
            sha256: "deadbeef".into(),
            uploaded_at: 1000,
            uploaded_by: Some(alice_id),
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();

    let bob_auth = crate::api::auth::AuthUser {
        id: bob_id,
        username: "bob".into(),
        role: "admin".into(),
    };
    let err = set_visibility(
        axum::extract::State(state.clone()),
        axum::Extension(bob_auth),
        axum::extract::Path("blog/photo.png".into()),
        axum::Json(SetVisibilityRequest { is_private: true }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn set_visibility_endpoint_returns_404_for_missing_file() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    let user_id = sakka_db::users::create(
        &state.pool,
        "alice",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let auth = crate::api::auth::AuthUser {
        id: user_id,
        username: "alice".into(),
        role: "admin".into(),
    };

    let err = set_visibility(
        axum::extract::State(state.clone()),
        axum::Extension(auth),
        axum::extract::Path("nonexistent.png".into()),
        axum::Json(SetVisibilityRequest { is_private: true }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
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
            uploaded_at: chrono::Utc::now().timestamp(),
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
                uploaded_at: 1000 + i as i64,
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
        Query(AdminMediaQuery {
            uploader: None,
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
