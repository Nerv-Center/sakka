//! Owned storage completion preserves admission and authority after cancellation.

use super::*;
#[cfg(feature = "sqlite")]
use std::time::Duration;
use tokio::sync::Semaphore;

async fn fixture(root: &std::path::Path) -> (Arc<AppState>, AuthUser, MediaRow, String) {
    let pool = sakka_db::test_support::pool().await;
    let id = sakka_db::users::create(&pool, "uploader", "*", sakka_db::users::Role::User)
        .await
        .unwrap();
    let session = "owned-upload-test-session";
    sakka_db::sessions::create(&pool, session, id, 3600)
        .await
        .unwrap();
    for space in ["vault", "newspace"] {
        crate::api::rbac_http_test::seed_space(&pool, root, space, "public").await;
        sakka_db::permissions::set(&pool, id, space, "author")
            .await
            .unwrap();
    }
    let mut state = crate::serve::test_app_state(root, pool).await;
    state.conversion_semaphore = Arc::new(Semaphore::new(1));
    let row = MediaRow {
        filename: "original.pdf".into(),
        content_type: "application/pdf".into(),
        size: 8,
        sha256: "matching-original".into(),
        uploaded_at: 1,
        uploaded_by: Some(id),
        backend: "local".into(),
        is_private: true,
        probe_json: None,
    };
    (
        Arc::new(state),
        AuthUser {
            id,
            username: "uploader".into(),
            role: "user".into(),
        },
        row,
        sakka_auth::sha256_hex(session),
    )
}

#[tokio::test]
#[cfg(feature = "sqlite")]
async fn cancelled_request_keeps_data_admission_until_owned_storage_completes() {
    let temporary = tempfile::TempDir::new().unwrap();
    let (state, user, row, hash) = fixture(temporary.path()).await;
    let permit = state
        .conversion_semaphore
        .clone()
        .try_acquire_owned()
        .unwrap();
    // The single SQLite connection pauses the detached task before reservation.
    // Polling the request once still spawns that task and transfers its permit.
    let transaction = state.pool.begin().await.unwrap();
    let mut request = Box::pin(store_upload(
        state.clone(),
        row.clone(),
        Bytes::from_static(b"original"),
        permit,
        &user,
        Some(hash),
    ));
    tokio::select! {
        biased;
        result = &mut request => panic!("storage must wait for the database: {}", result.is_ok()),
        _ = tokio::task::yield_now() => {}
    }
    drop(request);
    assert_eq!(state.conversion_semaphore.available_permits(), 0);
    transaction.commit().await.unwrap();

    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let stored = sakka_db::media::find(&state.pool, &row.filename)
                .await
                .unwrap();
            if stored.is_some()
                && !uploads::read_blocked(&state.pool, &row.filename)
                    .await
                    .unwrap()
                && state.conversion_semaphore.available_permits() == 1
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("owned upload must complete after HTTP cancellation");
    assert_eq!(
        state
            .default_media_backend()
            .get(&row.filename)
            .await
            .unwrap(),
        b"original"
    );
}

#[tokio::test]
async fn failed_metadata_reservation_never_writes_backend_bytes() {
    let temporary = tempfile::TempDir::new().unwrap();
    let (state, user, row, hash) = fixture(temporary.path()).await;
    sakka_db::test_support::reject_write(&state.pool, "media", "INSERT").await;
    let permit = state
        .conversion_semaphore
        .clone()
        .try_acquire_owned()
        .unwrap();
    let result = store_upload(
        state.clone(),
        row.clone(),
        Bytes::from_static(b"original"),
        permit,
        &user,
        Some(hash),
    )
    .await;
    assert!(result.is_err());
    assert!(!temporary.path().join("media/original.pdf").exists());
    assert!(
        sakka_db::media::find(&state.pool, &row.filename)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(state.conversion_semaphore.available_permits(), 1);
}

#[cfg(windows)]
#[tokio::test]
async fn upload_rejects_existing_parent_case_alias_before_reservation() {
    let temporary = tempfile::TempDir::new().unwrap();
    let (state, user, mut row, hash) = fixture(temporary.path()).await;
    std::fs::create_dir_all(temporary.path().join("media/Vault")).unwrap();
    row.filename = "vault/new.pdf".into();
    let permit = state
        .conversion_semaphore
        .clone()
        .try_acquire_owned()
        .unwrap();
    let result = store_upload(
        state.clone(),
        row.clone(),
        Bytes::from_static(b"original"),
        permit,
        &user,
        Some(hash),
    )
    .await;
    assert_eq!(
        result.err().expect("parent alias must be rejected").0,
        axum::http::StatusCode::BAD_REQUEST
    );
    assert!(!temporary.path().join("media/Vault/new.pdf").exists());
    assert!(
        sakka_db::media::find(&state.pool, &row.filename)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sakka_db::media::versions::get(&state.pool, &row.filename)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn upload_accepts_new_scoped_directory_and_canonical_spelling() {
    let temporary = tempfile::TempDir::new().unwrap();
    let (state, user, mut row, hash) = fixture(temporary.path()).await;
    for filename in ["newspace/first.pdf", "newspace/second.pdf"] {
        row.filename = filename.into();
        let permit = state
            .conversion_semaphore
            .clone()
            .try_acquire_owned()
            .unwrap();
        let (_, actual, _, permit, claim) = store_upload(
            state.clone(),
            row.clone(),
            Bytes::from_static(b"original"),
            permit,
            &user,
            Some(hash.clone()),
        )
        .await
        .unwrap();
        claim.finish().await.unwrap();
        drop(permit);
        assert_eq!(actual.filename, filename);
        assert_eq!(
            state.default_media_backend().get(filename).await.unwrap(),
            b"original"
        );
    }
}
