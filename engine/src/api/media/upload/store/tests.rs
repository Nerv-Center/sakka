//! Owned storage completion preserves admission and authority after cancellation.

use super::*;
use crate::api::media::destination::lease::DestinationLease;
use crate::api::media::destination::lease_named;
use crate::api::media::upload::UploadAdmission;
use axum::body::Bytes;
use tokio::sync::Semaphore;

async fn fixture(root: &std::path::Path) -> (Arc<AppState>, AuthUser, MediaRow, String) {
    std::fs::write(
        root.join("sakka.toml"),
        "title = 'Upload test'\nbase_url = ''\n",
    )
    .unwrap();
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

async fn admit(state: &AppState, row: &MediaRow) -> UploadAdmission {
    let gate = crate::mutation_store::recovery::read(&state.project_dir, &state.pool)
        .await
        .unwrap();
    UploadAdmission {
        destination: lease_named(state, &gate, &row.backend).await.unwrap(),
        permit: state
            .conversion_semaphore
            .clone()
            .try_acquire_owned()
            .unwrap(),
    }
}

fn new_file(row: &MediaRow, admission: UploadAdmission) -> NewFile {
    NewFile {
        row: row.clone(),
        data: Bytes::from_static(b"original"),
        admission,
        limits: Default::default(),
    }
}

#[tokio::test]
async fn cancelled_request_keeps_admission_and_destination_until_owned_storage_completes() {
    let temporary = tempfile::TempDir::new().unwrap();
    let (state, user, row, hash) = fixture(temporary.path()).await;
    let admission = admit(&state, &row).await;
    // Occupy this fixture's connections to pause the detached task before reservation.
    // Polling the request once still spawns that task and transfers its permit.
    let mut connections = Vec::new();
    for _ in 0..state.pool.options().get_max_connections() {
        connections.push(state.pool.acquire().await.unwrap());
    }
    let mut request = Box::pin(store_upload(
        state.clone(),
        new_file(&row, admission),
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
    assert!(matches!(
        DestinationLease::exclusive(temporary.path(), &row.backend).await,
        Err(error) if error.status() == axum::http::StatusCode::CONFLICT
    ));
    drop(connections);

    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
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
    assert!(
        DestinationLease::exclusive(temporary.path(), &row.backend)
            .await
            .is_ok()
    );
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
    let admission = admit(&state, &row).await;
    let result = store_upload(state.clone(), new_file(&row, admission), &user, Some(hash)).await;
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
    let admission = admit(&state, &row).await;
    let result = store_upload(state.clone(), new_file(&row, admission), &user, Some(hash)).await;
    assert_eq!(
        result.expect_err("parent alias must be rejected").0,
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
        let admission = admit(&state, &row).await;
        let entry = store_upload(
            state.clone(),
            new_file(&row, admission),
            &user,
            Some(hash.clone()),
        )
        .await
        .unwrap();
        assert_eq!(entry.name, filename);
        assert_eq!(state.conversion_semaphore.available_permits(), 1);
        assert_eq!(
            state.default_media_backend().get(filename).await.unwrap(),
            b"original"
        );
    }
}

async fn http_fixture(root: &std::path::Path) -> Arc<AppState> {
    let (state, _, _, _) = fixture(root).await;
    sakka_db::settings::set(&state.pool, sakka_db::settings::MEDIA_CONVERT_WEBP, "false")
        .await
        .unwrap();
    state
}

fn picture(blue: bool) -> Vec<u8> {
    // One RGBA pixel, with distinct red and blue IDAT chunks and their CRCs.
    let mut png = vec![
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54,
    ];
    png.extend_from_slice(if blue {
        &[
            0x78, 0x9c, 0x63, 0x60, 0x60, 0xf8, 0xff, 0x1f, 0x00, 0x03, 0x02, 0x01, 0xff, 0xe6,
            0x77, 0x0b, 0xae,
        ]
    } else {
        &[
            0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89,
            0x99, 0x3d, 0x1d,
        ]
    });
    png.extend_from_slice(&[
        0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ]);
    baitai_media::sanitize_image(&png, "photo.png")
        .unwrap()
        .unwrap()
}

async fn upload_picture(state: &Arc<AppState>, space: &str, picture: &[u8]) -> serde_json::Value {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let boundary = "numbered-upload-boundary";
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"space\"\r\n\r\n{space}\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"photo.png\"\r\n\
         Content-Type: image/png\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(picture);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let request = Request::builder()
        .method("POST")
        .uri("/media")
        .header("cookie", "sakka_session=owned-upload-test-session")
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    serde_json::from_slice(&body).unwrap()
}

#[tokio::test]
async fn uploading_the_same_file_twice_returns_the_first_file() {
    let temporary = tempfile::TempDir::new().unwrap();
    let state = http_fixture(temporary.path()).await;
    let data = picture(false);
    let first = upload_picture(&state, "vault", &data).await;
    let second = upload_picture(&state, "vault", &data).await;
    assert_eq!(first[0]["name"], "vault/photo.png");
    assert_eq!(second, first);
    let row = sakka_db::media::find(&state.pool, "vault/photo.png")
        .await
        .unwrap()
        .unwrap();
    let count: (i64,) =
        sqlx::query_as(sakka_db::sq("SELECT COUNT(*) FROM media WHERE sha256 = $1"))
            .bind(&row.sha256)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(count.0, 1);
    assert_eq!(
        std::fs::read_dir(temporary.path().join("media/vault"))
            .unwrap()
            .count(),
        1
    );
    assert_eq!(state.conversion_semaphore.available_permits(), 1);
}

#[tokio::test]
async fn a_different_file_with_a_taken_name_is_stored_as_name_2() {
    let temporary = tempfile::TempDir::new().unwrap();
    let state = http_fixture(temporary.path()).await;
    let first = picture(false);
    let second = picture(true);
    assert_ne!(first, second);
    upload_picture(&state, "vault", &first).await;
    let uploaded = upload_picture(&state, "vault", &second).await;
    assert_eq!(uploaded[0]["name"], "vault/photo-2.png");
    for (name, bytes) in [("vault/photo.png", first), ("vault/photo-2.png", second)] {
        assert!(
            sakka_db::media::find(&state.pool, name)
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(
            std::fs::read(temporary.path().join("media").join(name)).unwrap(),
            bytes
        );
    }
}

#[tokio::test]
async fn identical_file_in_another_space_is_not_reused() {
    let temporary = tempfile::TempDir::new().unwrap();
    let state = http_fixture(temporary.path()).await;
    let data = picture(false);
    upload_picture(&state, "vault", &data).await;
    let uploaded = upload_picture(&state, "newspace", &data).await;
    assert_eq!(uploaded[0]["name"], "newspace/photo.png");
    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM media")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(count.0, 2);
}

#[tokio::test]
async fn identical_private_file_is_not_reused_for_a_public_upload() {
    let temporary = tempfile::TempDir::new().unwrap();
    let state = http_fixture(temporary.path()).await;
    let data = picture(false);
    upload_picture(&state, "vault", &data).await;
    sqlx::query("UPDATE media SET is_private = TRUE WHERE filename = 'vault/photo.png'")
        .execute(&state.pool)
        .await
        .unwrap();
    let uploaded = upload_picture(&state, "vault", &data).await;
    assert_eq!(uploaded[0]["name"], "vault/photo-2.png");
    let original = sakka_db::media::find(&state.pool, "vault/photo.png")
        .await
        .unwrap()
        .unwrap();
    let new = sakka_db::media::find(&state.pool, "vault/photo-2.png")
        .await
        .unwrap()
        .unwrap();
    assert!(original.is_private);
    assert!(!new.is_private);
}

#[tokio::test]
async fn a_file_with_an_upload_claim_is_not_reused() {
    let temporary = tempfile::TempDir::new().unwrap();
    let state = http_fixture(temporary.path()).await;
    let data = picture(false);
    upload_picture(&state, "vault", &data).await;
    sqlx::query(
        "INSERT INTO media_uploads (filename, token, uploaded_by, pending, retain_authority)
         SELECT filename, 'claimed-upload', uploaded_by, TRUE, FALSE FROM media
         WHERE filename = 'vault/photo.png'",
    )
    .execute(&state.pool)
    .await
    .unwrap();
    let uploaded = upload_picture(&state, "vault", &data).await;
    assert_eq!(uploaded[0]["name"], "vault/photo-2.png");
    for name in ["vault/photo.png", "vault/photo-2.png"] {
        assert!(
            sakka_db::media::find(&state.pool, name)
                .await
                .unwrap()
                .is_some()
        );
    }
}

#[tokio::test]
async fn retrying_an_uncertain_upload_keeps_its_name() {
    use sha2::{Digest, Sha256};

    let temporary = tempfile::TempDir::new().unwrap();
    let state = http_fixture(temporary.path()).await;
    let data = picture(false);
    let (user_id,): (i64,) = sqlx::query_as("SELECT id FROM users WHERE username = 'uploader'")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    let row = MediaRow {
        filename: "vault/photo.png".into(),
        content_type: "image/png".into(),
        size: data.len() as i64,
        sha256: Sha256::digest(&data)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        uploaded_at: sakka_content::dates::now_seconds(),
        uploaded_by: Some(user_id),
        backend: "local".into(),
        is_private: false,
        probe_json: None,
    };
    let (claim, _) = uploads::reserve(&state.pool, &row, Some(user_id), false)
        .await
        .unwrap()
        .unwrap();
    claim.uncertain().await.unwrap();

    let uploaded = upload_picture(&state, "vault", &data).await;
    assert_eq!(uploaded[0]["name"], "vault/photo.png");
    assert!(
        sakka_db::media::find(&state.pool, "vault/photo-2.png")
            .await
            .unwrap()
            .is_none()
    );
}

/// Storage outside the project folder, as S3 is.
struct RemoteStorage(Arc<dyn sakka_media::MediaBackend>);

#[async_trait::async_trait]
impl sakka_media::MediaBackend for RemoteStorage {
    async fn upload(&self, name: &str, data: &[u8], mime: &str) -> anyhow::Result<MediaEntry> {
        self.0.upload(name, data, mime).await
    }
    async fn upload_new(
        &self,
        name: &str,
        data: &[u8],
        mime: &str,
    ) -> Result<MediaEntry, UploadNewError> {
        self.0.upload_new(name, data, mime).await
    }
    async fn get(&self, name: &str) -> anyhow::Result<Vec<u8>> {
        self.0.get(name).await
    }
    async fn delete(&self, name: &str) -> anyhow::Result<()> {
        self.0.delete(name).await
    }
    async fn list(&self) -> anyhow::Result<Vec<MediaEntry>> {
        self.0.list().await
    }
    async fn rename(&self, from: &str, to: &str) -> anyhow::Result<MediaEntry> {
        self.0.rename(from, to).await
    }
}

#[tokio::test]
async fn a_space_turned_private_during_an_upload_keeps_the_file_off_remote_storage() {
    let temporary = tempfile::TempDir::new().unwrap();
    let (mut state, user, mut row, hash) = fixture(temporary.path()).await;
    let shared = Arc::get_mut(&mut state).unwrap();
    let local = shared.backend("local").unwrap().clone();
    shared
        .media_backends
        .insert("local".into(), Arc::new(RemoteStorage(local)));
    row.filename = "vault/late.pdf".into();
    row.is_private = false;
    let admission = admit(&state, &row).await;
    sqlx::query("UPDATE spaces SET visibility = 'private' WHERE slug = 'vault'")
        .execute(&state.pool)
        .await
        .unwrap();
    let result = store_upload(state.clone(), new_file(&row, admission), &user, Some(hash)).await;
    let refused = result.expect_err("the upload must be sent again");
    assert_eq!(refused.status(), axum::http::StatusCode::CONFLICT);
    assert!(!temporary.path().join("media/vault/late.pdf").exists());
    assert!(
        sakka_db::media::find(&state.pool, &row.filename)
            .await
            .unwrap()
            .is_none()
    );
}

/// Storage whose create-only write ends with the space `vault` turning
/// private. Shown as remote storage unless `local`.
struct TurnsVaultPrivate {
    files: Arc<dyn sakka_media::MediaBackend>,
    pool: sakka_db::Pool,
    local: bool,
}

#[async_trait::async_trait]
impl sakka_media::MediaBackend for TurnsVaultPrivate {
    fn local_directory(&self) -> Option<&std::path::Path> {
        self.files.local_directory().filter(|_| self.local)
    }
    async fn upload(&self, name: &str, data: &[u8], mime: &str) -> anyhow::Result<MediaEntry> {
        self.files.upload(name, data, mime).await
    }
    async fn upload_new(
        &self,
        name: &str,
        data: &[u8],
        mime: &str,
    ) -> Result<MediaEntry, UploadNewError> {
        let entry = self.files.upload_new(name, data, mime).await?;
        sqlx::query("UPDATE spaces SET visibility = 'private' WHERE slug = 'vault'")
            .execute(&self.pool)
            .await
            .expect("turn the space private");
        Ok(entry)
    }
    async fn get(&self, name: &str) -> anyhow::Result<Vec<u8>> {
        self.files.get(name).await
    }
    async fn delete(&self, name: &str) -> anyhow::Result<()> {
        self.files.delete(name).await
    }
    async fn list(&self) -> anyhow::Result<Vec<MediaEntry>> {
        self.files.list().await
    }
    async fn rename(&self, from: &str, to: &str) -> anyhow::Result<MediaEntry> {
        self.files.rename(from, to).await
    }
}

/// Upload a public file to `vault`, which turns private while the file is
/// written. Returns the answer, the file's row and whether it is stored.
async fn upload_while_vault_turns_private(
    local: bool,
) -> (Result<MediaEntry, ApiError>, Option<MediaRow>, bool) {
    let temporary = tempfile::TempDir::new().unwrap();
    let (mut state, user, mut row, hash) = fixture(temporary.path()).await;
    let shared = Arc::get_mut(&mut state).unwrap();
    let storage = TurnsVaultPrivate {
        files: shared.backend("local").unwrap().clone(),
        pool: shared.pool.clone(),
        local,
    };
    shared
        .media_backends
        .insert("local".into(), Arc::new(storage));
    row.filename = "vault/late.pdf".into();
    row.is_private = false;
    let admission = admit(&state, &row).await;
    let answer = store_upload(state.clone(), new_file(&row, admission), &user, Some(hash)).await;
    let stored = sakka_db::media::find(&state.pool, &row.filename)
        .await
        .unwrap();
    let file = temporary.path().join("media/vault/late.pdf").exists();
    (answer, stored, file)
}

#[tokio::test]
async fn a_space_turned_private_while_a_file_is_written_removes_it_from_remote_storage() {
    let (answer, row, file) = upload_while_vault_turns_private(false).await;
    let refused = answer.expect_err("the upload must be sent again");
    assert_eq!(refused.status(), axum::http::StatusCode::CONFLICT);
    assert!(row.is_none(), "the refused file is still listed");
    assert!(!file, "the refused file is still stored");
}

#[tokio::test]
async fn a_space_turned_private_while_a_file_is_written_makes_the_local_file_private() {
    let (answer, row, file) = upload_while_vault_turns_private(true).await;
    answer.expect("the upload is stored");
    assert!(file, "the file is not stored");
    assert!(row.expect("the file's row").is_private);
}
