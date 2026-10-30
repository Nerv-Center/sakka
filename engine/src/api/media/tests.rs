use super::*;

mod revocation;
mod usage_access;
mod zip_access;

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
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &token, user_id, 604_800)
        .await
        .unwrap();
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::COOKIE,
        format!("sakka_session={token}").parse().unwrap(),
    );
    let res = set_visibility(
        axum::extract::State(state.clone()),
        axum::Extension(auth),
        headers,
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
        axum::http::HeaderMap::new(),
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
        axum::http::HeaderMap::new(),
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
        axum::http::HeaderMap::new(),
        axum::extract::Path("nonexistent.png".into()),
        axum::Json(SetVisibilityRequest { is_private: true }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
}

mod listing;
