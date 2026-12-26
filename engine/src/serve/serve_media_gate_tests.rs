use super::*;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use tempfile::TempDir;

mod left_version;
mod other_owner;
mod read_boundary;
mod remote_redirect;
mod scoped_legacy;
mod stored_parts;
mod video_files;

fn anon_request() -> axum::http::Request<axum::body::Body> {
    axum::http::Request::builder()
        .uri("/")
        .body(axum::body::Body::empty())
        .unwrap()
}

#[tokio::test]
async fn copy_only_migration_delete_does_not_expose_old_local_private_bytes() {
    use crate::api::media::move_ops::MigrateRequest;
    use crate::api::media::{delete, migrate};
    use tower::ServiceExt;
    let temporary = TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let id = sakka_db::users::create(&pool, "operator", "*", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    let mut application = test_app_state(temporary.path(), pool.clone()).await;
    application.media_backends.insert(
        "archive".into(),
        std::sync::Arc::new(sakka_media::local::LocalBackend::new(
            &temporary.path().join("archive"),
        )),
    );
    crate::api::media::destination::record_test_local_backend(&mut application, "archive");
    let state = std::sync::Arc::new(application);
    let source = b"%PDF-1.4 private original";
    state
        .default_media_backend()
        .upload_new("private.pdf", source, "application/pdf")
        .await
        .unwrap();
    use sha2::Digest;
    sakka_db::media::upsert(
        &pool,
        &sakka_db::media::MediaRow {
            filename: "private.pdf".into(),
            content_type: "application/pdf".into(),
            size: source.len() as i64,
            sha256: sha2::Sha256::digest(source)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            uploaded_at: 1,
            uploaded_by: Some(id),
            backend: "local".into(),
            is_private: true,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let user = crate::api::auth::AuthUser {
        id,
        username: "operator".into(),
        role: "admin".into(),
    };
    let response = migrate(
        axum::extract::State(state.clone()),
        axum::Extension(user.clone()),
        crate::api::media::test_session_headers(&state.pool, id).await,
        axum::Json(MigrateRequest {
            source: "local".into(),
            destination: "archive".into(),
            filenames: vec!["private.pdf".into()],
            delete_source: false,
            dry_run: false,
        }),
    )
    .await
    .unwrap();
    assert_eq!(response.status, axum::http::StatusCode::OK);
    let result = response.body;
    assert_eq!(result.migrated, 1);
    let axum::Json(deleted) = delete(
        axum::extract::State(state.clone()),
        axum::Extension(user),
        crate::api::media::test_session_headers(&state.pool, id).await,
        axum::extract::Path("private.pdf".into()),
    )
    .await
    .unwrap();
    assert_eq!(deleted.deleted, "private.pdf");
    assert!(
        temporary.path().join("media/private.pdf").exists(),
        "copy-only migration retains source bytes"
    );
    let app = axum::Router::new()
        .route("/media/{*path}", axum::routing::get(serve_media))
        .with_state(state);
    let response = app
        .oneshot(
            axum::http::Request::builder()
                .uri("/media/private.pdf")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::NOT_FOUND,
        "old private source bytes must not fall through to legacy-public serving after indexed-copy deletion"
    );
}

#[tokio::test]
async fn local_endpoint_does_not_serve_bytes_owned_by_another_backend() {
    use tower::ServiceExt;
    let temporary = TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut application = test_app_state(temporary.path(), pool.clone()).await;
    application.media_backends.insert(
        "archive".into(),
        std::sync::Arc::new(sakka_media::local::LocalBackend::new(
            &temporary.path().join("archive"),
        )),
    );
    let state = std::sync::Arc::new(application);
    state
        .default_media_backend()
        .upload_new("shared.pdf", b"old private local bytes", "application/pdf")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &pool,
        &sakka_db::media::MediaRow {
            filename: "shared.pdf".into(),
            content_type: "application/pdf".into(),
            size: 6,
            sha256: "new-public-object".into(),
            uploaded_at: 1,
            uploaded_by: None,
            backend: "archive".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let app = axum::Router::new()
        .route("/media/{*path}", axum::routing::get(serve_media))
        .with_state(state);
    let response = app
        .oneshot(
            axum::http::Request::builder()
                .uri("/media/shared.pdf")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::NOT_FOUND,
        "metadata for another storage root must not authorize stale local bytes"
    );
}

#[tokio::test]
async fn public_media_revalidates_before_visibility_becomes_private() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    let media_dir = tmp.path().join("media");
    std::fs::create_dir_all(&media_dir).unwrap();
    let flag = b"CTF{cached_private_media}";
    std::fs::write(media_dir.join("public.png"), flag).unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "public.png".into(),
            content_type: "image/png".into(),
            size: flag.len() as i64,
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

    let mut res = serve_media(
        axum::extract::State(state.clone()),
        axum::extract::Path("public.png".to_string()),
        anon_request(),
    )
    .await
    .into_response();
    assert_eq!(res.status(), StatusCode::OK);
    apply_cache_headers("/media/public.png", &mut res);
    let policy = res.headers()[axum::http::header::CACHE_CONTROL]
        .to_str()
        .unwrap();
    println!("public media cache policy: {policy}");
    assert_eq!(policy, "public, no-cache");
    let body = axum::body::to_bytes(res.into_body(), 1024).await.unwrap();
    assert_eq!(&body[..], flag);

    sakka_db::media::set_visibility(&state.pool, "public.png", true)
        .await
        .unwrap();
    let res = serve_media(
        axum::extract::State(state),
        axum::extract::Path("public.png".to_string()),
        anon_request(),
    )
    .await
    .into_response();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn private_media_404s_for_anon() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    let space_row = sakka_db::spaces::SpaceRow {
        slug: "secret".into(),
        name: "Secret".into(),
        description: None,
        theme: None,
        space_type: "wiki".into(),
        layout: None,
        cover: None,
        cover_remix_id: None,
        visibility: "private".parse().unwrap(),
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

    let media_dir = tmp.path().join("media").join("secret");
    std::fs::create_dir_all(&media_dir).unwrap();
    std::fs::write(media_dir.join("hidden.png"), b"png-bytes").unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "secret/hidden.png".into(),
            content_type: "image/png".into(),
            size: 10,
            sha256: "deadbeef".into(),
            uploaded_at: 1000,
            uploaded_by: None,
            backend: "local".into(),
            is_private: true,
            probe_json: None,
        },
    )
    .await
    .unwrap();

    let res = serve_media(
        axum::extract::State(state),
        axum::extract::Path("secret/hidden.png".to_string()),
        anon_request(),
    )
    .await
    .into_response();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn private_variant_direct_access_404s_for_anon() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    let space_row = sakka_db::spaces::SpaceRow {
        slug: "secret".into(),
        name: "Secret".into(),
        description: None,
        theme: None,
        space_type: "wiki".into(),
        layout: None,
        cover: None,
        cover_remix_id: None,
        visibility: "private".parse().unwrap(),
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

    // Original is_private file in a private space.
    let media_dir = tmp.path().join("media").join("secret");
    std::fs::create_dir_all(&media_dir).unwrap();
    std::fs::write(media_dir.join("hidden.png"), b"png-bytes").unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "secret/hidden.png".into(),
            content_type: "image/png".into(),
            size: 9,
            sha256: "deadbeef".into(),
            uploaded_at: 1000,
            uploaded_by: None,
            backend: "local".into(),
            is_private: true,
            probe_json: None,
        },
    )
    .await
    .unwrap();

    // Variant file written to disk (simulating the convert pipeline output).
    let variants_dir = media_dir.join(".variants");
    std::fs::create_dir_all(&variants_dir).unwrap();
    std::fs::write(variants_dir.join("hidden.png.webp"), b"webp-bytes").unwrap();

    // Anonymous direct request for the variant must 404 — closes the bypass.
    let res = serve_media(
        axum::extract::State(state),
        axum::extract::Path("secret/.variants/hidden.png.webp".to_string()),
        anon_request(),
    )
    .await
    .into_response();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

/// A private `.webp`/`.avif` ORIGINAL (not a derived variant) carries its own
/// `is_private` media row. Before the fix the serve gate resolved the request
/// to `.png`/`.jpg` candidates only, missed the real `.webp` row, and served
/// the private bytes to anyone. The gate must look up the literal path too.
#[tokio::test]
async fn private_webp_original_404s_for_anon() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    let space_row = sakka_db::spaces::SpaceRow {
        slug: "secret".into(),
        name: "Secret".into(),
        description: None,
        theme: None,
        space_type: "wiki".into(),
        layout: None,
        cover: None,
        cover_remix_id: None,
        visibility: "private".parse().unwrap(),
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

    // A `.webp` uploaded as an ORIGINAL (its own row), not a derived variant.
    let media_dir = tmp.path().join("media").join("secret");
    std::fs::create_dir_all(&media_dir).unwrap();
    std::fs::write(media_dir.join("hidden.webp"), b"webp-bytes").unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "secret/hidden.webp".into(),
            content_type: "image/webp".into(),
            size: 10,
            sha256: "deadbeef".into(),
            uploaded_at: 1000,
            uploaded_by: None,
            backend: "local".into(),
            is_private: true,
            probe_json: None,
        },
    )
    .await
    .unwrap();

    // Anonymous request for the private original must 404, not serve bytes.
    let res = serve_media(
        axum::extract::State(state),
        axum::extract::Path("secret/hidden.webp".to_string()),
        anon_request(),
    )
    .await
    .into_response();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

/// Build a GET request carrying a `sakka_session` cookie for `user_id`.
///
/// Creates a real DB session so `try_extract_auth` resolves the user.
async fn authed_request(
    state: &Arc<AppState>,
    user_id: i64,
) -> axum::http::Request<axum::body::Body> {
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &token, user_id, 604_800)
        .await
        .expect("create session");
    axum::http::Request::builder()
        .uri("/")
        .header("cookie", format!("sakka_session={token}"))
        .body(axum::body::Body::empty())
        .unwrap()
}

#[tokio::test]
async fn private_media_response_has_no_store_cache_control() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;

    // Space with visibility=private so has_any_role_in_space suffices.
    let space_row = sakka_db::spaces::SpaceRow {
        slug: "vault".into(),
        name: "Vault".into(),
        description: None,
        theme: None,
        space_type: "wiki".into(),
        layout: None,
        cover: None,
        cover_remix_id: None,
        visibility: "private".parse().unwrap(),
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

    let hash = sakka_auth::hash_password("pw").expect("hash");
    let user_id = sakka_db::users::create(&state.pool, "alice", &hash, sakka_db::users::Role::User)
        .await
        .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "vault", "author")
        .await
        .unwrap();

    // File on disk + private media row.
    let media_dir = tmp.path().join("media").join("vault");
    std::fs::create_dir_all(&media_dir).unwrap();
    std::fs::write(media_dir.join("secret.bin"), b"bytes").unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "vault/secret.bin".into(),
            content_type: "application/octet-stream".into(),
            size: 5,
            sha256: "deadbeef".into(),
            uploaded_at: 1000,
            uploaded_by: Some(user_id),
            backend: "local".into(),
            is_private: true,
            probe_json: None,
        },
    )
    .await
    .unwrap();

    let req = authed_request(&state, user_id).await;
    let res = serve_media(
        axum::extract::State(state),
        axum::extract::Path("vault/secret.bin".to_string()),
        req,
    )
    .await
    .into_response();

    assert_eq!(res.status(), StatusCode::OK);
    let cc = res
        .headers()
        .get(axum::http::header::CACHE_CONTROL)
        .expect("Cache-Control must be present for a private-file response")
        .to_str()
        .unwrap();
    assert!(
        cc.contains("private") && cc.contains("no-store"),
        "expected 'private, no-store' for private-file response; got {cc:?}",
    );
}

#[tokio::test]
async fn public_media_response_has_no_cache_control_header() {
    // Public files must NOT receive Cache-Control inside serve_media so that
    // the outer middleware can apply its public, immutable default.
    let tmp = TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    let media_dir = tmp.path().join("media");
    std::fs::create_dir_all(&media_dir).unwrap();
    std::fs::write(media_dir.join("public.bin"), b"bytes").unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "public.bin".into(),
            content_type: "application/octet-stream".into(),
            size: 5,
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

    let res = serve_media(
        axum::extract::State(state),
        axum::extract::Path("public.bin".to_string()),
        anon_request(),
    )
    .await
    .into_response();

    assert_eq!(res.status(), StatusCode::OK);
    assert!(
        res.headers()
            .get(axum::http::header::CACHE_CONTROL)
            .is_none(),
        "serve_media must not set Cache-Control on public-file responses; \
             the outer middleware applies its immutable default. got {:?}",
        res.headers().get(axum::http::header::CACHE_CONTROL),
    );
}
