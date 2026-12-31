//! Migrating to a backend that sakka.toml defines but the running server has not loaded answers 409 and moves nothing.

use super::*;

async fn setup() -> (
    tempfile::TempDir,
    sakka_db::Pool,
    Arc<crate::serve::AppState>,
    i64,
) {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"http://localhost\"\n\n[media.backends.local]\ntype = \"local\"\n\n[media.backends.archive]\ntype = \"local\"\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let admin = sakka_db::users::create(
        &pool,
        "restart-migration-admin",
        "*",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);
    assert!(state.backend("archive").is_none());

    let bytes = b"restart canary";
    state
        .backend("local")
        .unwrap()
        .upload("restart-canary.png", bytes, "image/png")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &pool,
        &sakka_db::media::MediaRow {
            filename: "restart-canary.png".into(),
            content_type: "image/png".into(),
            size: bytes.len() as i64,
            sha256: Sha256::digest(bytes)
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

    (tmp, pool, state, admin)
}

#[tokio::test]
async fn a_saved_destination_the_server_has_not_loaded_answers_409() {
    let (_tmp, pool, state, admin) = setup().await;
    let Err(error) = migrate(
        State(state.clone()),
        Extension(AuthUser {
            id: admin,
            username: "restart-migration-admin".into(),
            role: "admin".into(),
        }),
        crate::api::media::test_session_headers(&pool, admin).await,
        Json(MigrateRequest {
            source: "local".into(),
            destination: "archive".into(),
            filenames: vec![],
            delete_source: true,
            dry_run: false,
        }),
    )
    .await
    else {
        panic!("migration to an unloaded saved backend succeeded");
    };

    assert_eq!(error.0, axum::http::StatusCode::CONFLICT);
    assert_eq!(
        error.1,
        "Backend 'archive' is saved but not in use until the server restarts."
    );
    let local = sakka_db::media::list_by_backend(&pool, "local")
        .await
        .unwrap();
    assert_eq!(local.len(), 1);
    assert_eq!(local[0].filename, "restart-canary.png");
    assert!(
        sakka_db::media::list_by_backend(&pool, "archive")
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        state
            .backend("local")
            .unwrap()
            .get("restart-canary.png")
            .await
            .unwrap(),
        b"restart canary"
    );
}

#[tokio::test]
async fn migration_refuses_a_running_client_removed_from_the_saved_config() {
    assert_archive_migration_refused(false).await;
}

#[tokio::test]
async fn migration_recovers_an_uncommitted_archive_addition_before_copying() {
    assert_archive_migration_refused(true).await;
}

async fn assert_archive_migration_refused(pending: bool) {
    let (tmp, pool, state, admin) = setup_loaded_archive().await;
    let path = tmp.path().join("sakka.toml");
    let both = std::fs::read(&path).unwrap();
    std::fs::write(
        &path,
        "title = 'Test'\nbase_url = 'http://localhost'\n[media.backends.local]\ntype = 'local'\n",
    )
    .unwrap();
    let committed = std::fs::read(&path).unwrap();
    if pending {
        crate::mutation_store::test_support::leave_pending_settings(tmp.path(), &both);
        assert_eq!(std::fs::read(&path).unwrap(), both);
    }

    let result = migrate(
        State(state.clone()),
        Extension(AuthUser {
            id: admin,
            username: "restart-migration-admin".into(),
            role: "admin".into(),
        }),
        crate::api::media::test_session_headers(&pool, admin).await,
        Json(MigrateRequest {
            source: "local".into(),
            destination: "archive".into(),
            filenames: vec!["restart-canary.png".into()],
            delete_source: true,
            dry_run: false,
        }),
    )
    .await;
    assert!(matches!(result, Err(error) if error.status() == StatusCode::CONFLICT));
    assert_eq!(std::fs::read(&path).unwrap(), committed);
    assert_eq!(
        state
            .backend("local")
            .unwrap()
            .get("restart-canary.png")
            .await
            .unwrap(),
        b"restart canary"
    );
    assert!(
        state
            .backend("archive")
            .unwrap()
            .get("restart-canary.png")
            .await
            .is_err()
    );
    let row = sakka_db::media::find(&pool, "restart-canary.png")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.backend, "local");
}

async fn setup_loaded_archive() -> (tempfile::TempDir, sakka_db::Pool, Arc<AppState>, i64) {
    let (tmp, pool, mut state, admin) = setup().await;
    let state_mut = Arc::get_mut(&mut state).unwrap();
    let loaded = crate::site_config::load(tmp.path()).await.unwrap();
    state_mut.startup_media_backends = MediaBackendDefinitions::read(&loaded.media);
    state_mut.media_backends.insert(
        "archive".into(),
        Arc::new(sakka_media::local::LocalBackend::new(
            &tmp.path().join("archive"),
        )),
    );
    sakka_db::settings::set(
        &pool,
        sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES,
        "0",
    )
    .await
    .unwrap();
    (tmp, pool, state, admin)
}

type Migration =
    tokio::task::JoinHandle<Result<super::super::batch::BatchReply<MigrateResponse>, ApiError>>;

/// Start to move the file to the archive. Returns once the file is copied and
/// the move is about to be recorded.
async fn start_migration(
    pool: &sakka_db::Pool,
    state: &Arc<AppState>,
    admin: i64,
) -> (Migration, tokio::sync::oneshot::Sender<()>) {
    let username = "restart-migration-admin";
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("media-migrate-metadata", username);
    let request = tokio::spawn(migrate(
        State(state.clone()),
        Extension(AuthUser {
            id: admin,
            username: username.into(),
            role: "admin".into(),
        }),
        crate::api::media::test_session_headers(pool, admin).await,
        Json(MigrateRequest {
            source: "local".into(),
            destination: "archive".into(),
            filenames: vec!["restart-canary.png".into()],
            delete_source: true,
            dry_run: false,
        }),
    ));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("migration must reach the metadata pause")
        .unwrap();
    (request, resume)
}

#[tokio::test]
async fn a_file_another_server_took_over_stays_in_its_storage() {
    use crate::api::media::tests::taken_over::{assert_taken, take_over};
    let (_tmp, pool, state, admin) = setup_loaded_archive().await;
    let (request, resume) = start_migration(&pool, &state, admin).await;
    take_over(&pool, "restart-canary.png").await;
    resume.send(()).unwrap();
    let reply = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, request)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!((reply.body.migrated, reply.body.failed.len()), (0, 1));
    let row = sakka_db::media::find(&pool, "restart-canary.png")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.backend, "local");
    let source = state.backend("local").unwrap();
    assert_eq!(
        source.get("restart-canary.png").await.unwrap(),
        b"restart canary"
    );
    assert_taken(&pool, "restart-canary.png").await;
}

#[tokio::test]
async fn migration_holds_both_backends_before_metadata_publication() {
    let (tmp, pool, state, admin) = setup_loaded_archive().await;
    let (request, resume) = start_migration(&pool, &state, admin).await;
    let row = sakka_db::media::find(&pool, "restart-canary.png")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.backend, "local");
    assert_eq!(
        state
            .backend("archive")
            .unwrap()
            .get("restart-canary.png")
            .await
            .unwrap(),
        b"restart canary"
    );
    for name in ["archive", "local"] {
        assert!(
            matches!(
                DestinationLease::exclusive(tmp.path(), name).await,
                Err(error) if error.status() == StatusCode::CONFLICT
            ),
            "{name}"
        );
    }
    resume.send(()).unwrap();
    let reply = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, request)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(reply.body.migrated, 1);
    for name in ["archive", "local"] {
        assert!(
            DestinationLease::exclusive(tmp.path(), name).await.is_ok(),
            "{name}"
        );
    }
}

#[tokio::test]
async fn an_unknown_destination_keeps_the_not_found_answer() {
    let (_tmp, pool, state, admin) = setup().await;
    let Err(error) = migrate(
        State(state),
        Extension(AuthUser {
            id: admin,
            username: "restart-migration-admin".into(),
            role: "admin".into(),
        }),
        crate::api::media::test_session_headers(&pool, admin).await,
        Json(MigrateRequest {
            source: "local".into(),
            destination: "nowhere".into(),
            filenames: vec![],
            delete_source: true,
            dry_run: false,
        }),
    )
    .await
    else {
        panic!("migration to an unknown backend succeeded");
    };

    assert_eq!(error.0, axum::http::StatusCode::BAD_REQUEST);
    assert_eq!(error.1, "Destination backend 'nowhere' not found");
}
