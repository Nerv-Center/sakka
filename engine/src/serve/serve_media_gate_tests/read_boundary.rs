//! Exercise pathname identity aliases and replacement after media authorization.

use super::*;
use sakka_db::media::{MediaRow, uploads};
use sha2::Digest;
use tower::ServiceExt;

fn digest(data: &[u8]) -> String {
    sha2::Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

async fn fixture(private: bool) -> (TempDir, Arc<AppState>, crate::api::auth::AuthUser, MediaRow) {
    let temporary = TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let owner = sakka_db::users::create(
        &pool,
        "original-owner",
        "unused",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let state = Arc::new(test_app_state(temporary.path(), pool.clone()).await);
    let source = b"%PDF-1.4 original content";
    state
        .default_media_backend()
        .upload_new("secret.pdf", source, "application/pdf")
        .await
        .unwrap();
    let row = MediaRow {
        filename: "secret.pdf".into(),
        content_type: "application/pdf".into(),
        size: source.len() as i64,
        sha256: digest(source),
        uploaded_at: 1,
        uploaded_by: Some(owner),
        backend: "local".into(),
        is_private: private,
        probe_json: None,
    };
    sakka_db::media::upsert(&pool, &row).await.unwrap();
    let user = crate::api::auth::AuthUser {
        id: owner,
        username: "original-owner".into(),
        role: "admin".into(),
    };
    (temporary, state, user, row)
}

fn app(state: Arc<AppState>) -> axum::Router {
    axum::Router::new()
        .route("/media/{*path}", axum::routing::get(serve_media))
        .with_state(state)
}

fn request(uri: &str) -> axum::http::Request<axum::body::Body> {
    axum::http::Request::builder()
        .uri(uri)
        .body(axum::body::Body::empty())
        .unwrap()
}

#[tokio::test]
async fn anonymous_media_read_cannot_fetch_private_checksum_manifest() {
    let (_temporary, state, _, row) = fixture(true).await;
    let service = app(state);

    let private_file = service
        .clone()
        .oneshot(request("/media/secret.pdf"))
        .await
        .unwrap();
    assert_eq!(private_file.status(), StatusCode::NOT_FOUND);

    let manifest = service
        .oneshot(request("/media/.manifest.json"))
        .await
        .unwrap();
    let status = manifest.status();
    let body = axum::body::to_bytes(manifest.into_body(), 4096)
        .await
        .unwrap();
    assert!(
        status == StatusCode::NOT_FOUND
            && !body
                .windows(row.filename.len())
                .any(|window| window == row.filename.as_bytes()),
        "anonymous read exposed a private filename and checksum through the local media manifest"
    );
}

#[tokio::test]
async fn retained_public_copy_is_hidden_during_a_new_storage_operation() {
    let (_temporary, state, user, original) = fixture(false).await;
    let mut retained = uploads::acquire(
        &state.pool,
        std::slice::from_ref(&original.filename),
        Some(user.id),
        true,
        false,
        false,
    )
    .await
    .unwrap()
    .unwrap();
    let mut transaction = retained.transaction().await.unwrap();
    retained.retain_replica(&mut transaction).await.unwrap();
    retained.release(&mut transaction, true).await.unwrap();
    transaction.commit().await.unwrap();
    retained.committed();
    assert_eq!(
        app(state.clone())
            .oneshot(request("/media/secret.pdf"))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    let pending = uploads::acquire(
        &state.pool,
        &[original.filename],
        Some(user.id),
        true,
        false,
        false,
    )
    .await
    .unwrap()
    .unwrap();
    let response = app(state)
        .oneshot(request("/media/secret.pdf"))
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::NOT_FOUND,
        "a previous verified copy must not authorize bytes during another storage operation"
    );
    pending.finish().await.unwrap();
}

#[tokio::test]
async fn authorized_public_read_cannot_read_a_new_private_upload_at_the_same_name() {
    let (_temporary, state, user, original) = fixture(false).await;
    let reached = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let mut pending = request("/media/secret.pdf");
    pending
        .extensions_mut()
        .insert((reached.clone(), release.clone()));
    let reader = tokio::spawn(app(state.clone()).oneshot(pending));
    reached.notified().await;

    let _ = crate::api::media::delete(
        axum::extract::State(state.clone()),
        axum::Extension(user),
        crate::api::media::test_session_headers(&state.pool, original.uploaded_by.unwrap()).await,
        axum::extract::Path(original.filename.clone()),
    )
    .await
    .unwrap();
    let private_bytes = b"%PDF-1.4 newly uploaded PRIVATE bytes";
    let replacement = MediaRow {
        size: private_bytes.len() as i64,
        sha256: digest(private_bytes),
        uploaded_at: 2,
        is_private: true,
        ..original
    };
    // Use the real upload reservation/publication contract: the replacement
    // is private before any of its bytes are written, never briefly public.
    let (claim, _) = uploads::reserve(&state.pool, &replacement, replacement.uploaded_by, true)
        .await
        .unwrap()
        .unwrap();
    state
        .default_media_backend()
        .upload_new(
            &replacement.filename,
            private_bytes,
            &replacement.content_type,
        )
        .await
        .unwrap();
    uploads::publish(claim, &replacement, replacement.uploaded_by)
        .await
        .unwrap();
    let fresh = app(state.clone())
        .oneshot(request("/media/secret.pdf"))
        .await
        .unwrap();
    assert_eq!(fresh.status(), StatusCode::NOT_FOUND);
    release.notify_one();
    let response = reader.await.unwrap().unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1024)
        .await
        .unwrap();
    assert!(
        status != StatusCode::OK || body.as_ref() != private_bytes,
        "authorization for an old public file returned new private bytes from its reused pathname"
    );
}

#[cfg(windows)]
#[tokio::test]
async fn windows_case_alias_cannot_bypass_private_media_row() {
    let (_temporary, state, _, _) = fixture(true).await;
    let response = app(state)
        .oneshot(request("/media/SECRET.PDF"))
        .await
        .unwrap();
    assert_ne!(
        response.status(),
        StatusCode::OK,
        "case-insensitive storage lookup bypassed case-sensitive private metadata"
    );
}

#[cfg(windows)]
#[tokio::test]
async fn windows_encoded_backslash_cannot_expose_private_variants() {
    let (temporary, state, _, _) = fixture(true).await;
    let variants = temporary.path().join("media/.variants");
    std::fs::create_dir_all(&variants).unwrap();
    std::fs::write(variants.join("secret.png.webp"), b"private derivative").unwrap();
    let response = app(state)
        .oneshot(request("/media/.variants%5Csecret.png.webp"))
        .await
        .unwrap();
    assert_ne!(
        response.status(),
        StatusCode::OK,
        "Windows path separator bypassed the direct private variant gate"
    );
}

#[cfg(windows)]
#[tokio::test]
async fn windows_encoded_backslash_cannot_alias_a_private_original() {
    let (temporary, state, _, original) = fixture(true).await;
    let directory = temporary.path().join("media/scoped");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::rename(
        temporary.path().join("media/secret.pdf"),
        directory.join("secret.pdf"),
    )
    .unwrap();
    let scoped = MediaRow {
        filename: "scoped/secret.pdf".into(),
        ..original
    };
    sakka_db::media::upsert(&state.pool, &scoped).await.unwrap();
    let response = app(state)
        .oneshot(request("/media/scoped%5Csecret.pdf"))
        .await
        .unwrap();
    assert_ne!(
        response.status(),
        StatusCode::OK,
        "Windows path separator bypassed the private original metadata key"
    );
}
