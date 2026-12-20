//! Media migrate shows no private file to an admin without a role in its space.

use super::*;

const SOURCE: &str = "migration-private/canary.png";
const BYTES: &[u8] = b"private migration canary";
const OPEN: &str = "migration-public/open.png";
const OPEN_BYTES: &[u8] = b"public migration file";
const ABSENT: &str = "migration-private/absent.png";

struct Setup {
    _tmp: tempfile::TempDir,
    pool: sakka_db::Pool,
    state: Arc<AppState>,
    owner: AuthUser,
    outsider: AuthUser,
}

async fn setup() -> Setup {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    setup_in(tmp, pool).await
}

async fn setup_in(tmp: tempfile::TempDir, pool: sakka_db::Pool) -> Setup {
    crate::api::rbac_http_test::seed_space(&pool, tmp.path(), "migration-private", "private").await;
    crate::api::rbac_http_test::seed_space(&pool, tmp.path(), "migration-public", "public").await;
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
    crate::api::media::destination::record_test_local_backend(&mut state, "other");
    state.media_backends.insert(
        "other".into(),
        Arc::new(sakka_media::local::LocalBackend::new(
            &tmp.path().join("other"),
        )),
    );
    let state = Arc::new(state);
    let local = state.backend("local").unwrap();
    local.upload(SOURCE, BYTES, "image/png").await.unwrap();
    local.upload(OPEN, OPEN_BYTES, "image/png").await.unwrap();
    upsert_media(&pool, SOURCE, BYTES, owner_id, true).await;
    upsert_media(&pool, OPEN, OPEN_BYTES, owner_id, false).await;

    Setup {
        _tmp: tmp,
        pool,
        state,
        owner: AuthUser {
            id: owner_id,
            username: "migration-owner".into(),
            role: "admin".into(),
        },
        outsider: AuthUser {
            id: outsider_id,
            username: "migration-outsider".into(),
            role: "admin".into(),
        },
    }
}

async fn upsert_media(
    pool: &sakka_db::Pool,
    filename: &str,
    bytes: &[u8],
    owner: i64,
    private: bool,
) {
    sakka_db::media::upsert(
        pool,
        &sakka_db::media::MediaRow {
            filename: filename.into(),
            content_type: "image/png".into(),
            size: bytes.len() as i64,
            sha256: Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            uploaded_at: 1,
            uploaded_by: Some(owner),
            backend: "local".into(),
            is_private: private,
            probe_json: None,
        },
    )
    .await
    .unwrap();
}

async fn run(
    setup: &Setup,
    user: &AuthUser,
    headers: axum::http::HeaderMap,
    filenames: &[&str],
    dry_run: bool,
) -> Result<(axum::http::StatusCode, MigrateResponse), ApiError> {
    migrate(
        State(setup.state.clone()),
        Extension(user.clone()),
        headers,
        Json(MigrateRequest {
            source: "local".into(),
            destination: "other".into(),
            filenames: filenames.iter().map(|name| (*name).into()).collect(),
            delete_source: false,
            dry_run,
        }),
    )
    .await
    .map(|response| (response.status, response.body))
}

fn error_details<T>(result: Result<T, ApiError>) -> (axum::http::StatusCode, String) {
    assert!(
        result.is_err(),
        "migration unexpectedly succeeded: is_err={}",
        result.is_err()
    );
    match result {
        Ok(_) => unreachable!("checked above"),
        Err(error) => (error.0, error.1),
    }
}

fn migrated_rows(rows: &[sakka_db::audit::AuditRow]) -> Vec<String> {
    rows.iter()
        .filter(|row| {
            row.detail
                .as_deref()
                .is_some_and(|detail| detail.starts_with("migrated"))
        })
        .filter_map(|row| row.detail.clone())
        .collect()
}

#[tokio::test]
async fn a_named_file_the_admin_cannot_read_answers_like_a_missing_one() {
    let setup = setup().await;
    for (name, dry_run) in [
        (SOURCE, true),
        (SOURCE, false),
        (ABSENT, true),
        (ABSENT, false),
    ] {
        let headers = crate::api::media::test_session_headers(&setup.pool, setup.outsider.id).await;
        let (status, message) =
            error_details(run(&setup, &setup.outsider, headers, &[name], dry_run).await);
        assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
        assert_eq!(
            message,
            format!("media file '{name}' not found on backend 'local'")
        );
    }
    assert_eq!(
        setup
            .state
            .backend("local")
            .unwrap()
            .get(SOURCE)
            .await
            .unwrap(),
        BYTES
    );
    assert!(
        setup
            .state
            .backend("other")
            .unwrap()
            .get(SOURCE)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn one_unreadable_named_file_moves_none_of_the_others() {
    let setup = setup().await;
    let headers = crate::api::media::test_session_headers(&setup.pool, setup.outsider.id).await;
    let (status, message) =
        error_details(run(&setup, &setup.outsider, headers, &[OPEN, SOURCE], false).await);
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
    assert_eq!(
        message,
        format!("media file '{SOURCE}' not found on backend 'local'")
    );
    assert!(
        setup
            .state
            .backend("other")
            .unwrap()
            .get(OPEN)
            .await
            .is_err()
    );

    let headers = crate::api::media::test_session_headers(&setup.pool, setup.outsider.id).await;
    let (status, result) = run(&setup, &setup.outsider, headers, &[OPEN], false)
        .await
        .unwrap();
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(result.migrated, 1);
    assert_eq!(
        setup
            .state
            .backend("other")
            .unwrap()
            .get(OPEN)
            .await
            .unwrap(),
        OPEN_BYTES
    );
}

#[tokio::test]
async fn a_named_dry_run_answers_like_the_real_run() {
    let setup = setup().await;
    let reader_id = sakka_db::users::create(
        &setup.pool,
        "migration-reader",
        "*",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&setup.pool, reader_id, "migration-private", "reader")
        .await
        .unwrap();
    let reader = AuthUser {
        id: reader_id,
        username: "migration-reader".into(),
        role: "admin".into(),
    };

    let dry_headers = crate::api::media::test_session_headers(&setup.pool, reader.id).await;
    let dry = error_details(run(&setup, &reader, dry_headers, &[SOURCE], true).await);
    let real_headers = crate::api::media::test_session_headers(&setup.pool, reader.id).await;
    let real = error_details(run(&setup, &reader, real_headers, &[SOURCE], false).await);
    assert_eq!(dry, real);
    assert!(
        setup
            .state
            .backend("other")
            .unwrap()
            .get(SOURCE)
            .await
            .is_err(),
        "the refused source must not be copied"
    );
}

#[tokio::test]
async fn an_all_files_migration_skips_files_the_admin_cannot_read() {
    let setup = setup().await;
    let headers = crate::api::media::test_session_headers(&setup.pool, setup.outsider.id).await;
    let (status, result) = run(&setup, &setup.outsider, headers, &[], true)
        .await
        .unwrap();
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(result.migrated, 1);
    assert_eq!(result.total_bytes, Some(OPEN_BYTES.len() as i64));
    assert!(
        setup
            .state
            .backend("other")
            .unwrap()
            .get(SOURCE)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_deleted_account_cannot_migrate() {
    let setup = setup().await;
    let headers = crate::api::media::test_session_headers(&setup.pool, setup.owner.id).await;
    sakka_db::users::delete(&setup.pool, setup.owner.id)
        .await
        .unwrap();
    let result = migrate(
        State(setup.state.clone()),
        Extension(setup.owner.clone()),
        headers,
        Json(MigrateRequest {
            source: "other".into(),
            destination: "local".into(),
            filenames: vec![],
            delete_source: false,
            dry_run: false,
        }),
    )
    .await;
    assert!(
        result.is_err(),
        "migration unexpectedly succeeded: is_err={}",
        result.is_err()
    );
    let Err(error) = result else {
        unreachable!("checked above")
    };
    assert_eq!(error.0, axum::http::StatusCode::UNAUTHORIZED);
    let rows = sakka_db::audit::list(&setup.pool, 100, 0).await.unwrap();
    assert!(migrated_rows(&rows).is_empty());
}

#[tokio::test]
async fn a_migration_queues_a_build() {
    let setup = setup().await;
    let before = setup.state.build_queue.requested();
    let headers = crate::api::media::test_session_headers(&setup.pool, setup.owner.id).await;
    let (status, preview) = run(&setup, &setup.owner, headers, &[OPEN], true)
        .await
        .unwrap();
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(preview.migrated, 1);
    assert_eq!(setup.state.build_queue.requested(), before);

    let headers = crate::api::media::test_session_headers(&setup.pool, setup.owner.id).await;
    let (status, result) = run(&setup, &setup.owner, headers, &[OPEN], false)
        .await
        .unwrap();
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(result.migrated, 1);
    assert_eq!(setup.state.build_queue.requested(), before + 1);
}

#[tokio::test]
async fn each_migrated_file_has_its_own_audit_row() {
    let setup = setup().await;
    let headers = crate::api::media::test_session_headers(&setup.pool, setup.owner.id).await;
    let (status, result) = run(&setup, &setup.owner, headers, &[SOURCE, OPEN], false)
        .await
        .unwrap();
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(result.migrated, 2);

    let rows = sakka_db::audit::list(&setup.pool, 100, 0).await.unwrap();
    let mut ids: Vec<_> = rows
        .iter()
        .filter(|row| {
            row.detail
                .as_deref()
                .is_some_and(|d| d.starts_with("migrated"))
        })
        .map(|row| (row.resource_id.as_deref(), row.user_id))
        .collect();
    ids.sort_unstable();
    let actor = Some(setup.owner.id);
    assert_eq!(ids, [(Some(SOURCE), actor), (Some(OPEN), actor)]);
}

#[tokio::test]
async fn a_migration_does_not_commit_metadata_without_its_audit_row() {
    let setup = setup().await;
    let before = setup.state.build_queue.requested();
    let headers = crate::api::media::test_session_headers(&setup.pool, setup.owner.id).await;
    sakka_db::test_support::reject_write(&setup.pool, "audit_log", "INSERT").await;
    let result = run(&setup, &setup.owner, headers, &[OPEN], false).await;
    sakka_db::test_support::allow_write(&setup.pool, "audit_log", "INSERT").await;

    let (status, _) = error_details(result);
    assert_eq!(status, axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    let row = sakka_db::media::find(&setup.pool, OPEN)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.backend, "local");
    let rows = sakka_db::audit::list(&setup.pool, 100, 0).await.unwrap();
    assert!(migrated_rows(&rows).is_empty());
    assert_eq!(setup.state.build_queue.requested(), before);
}

/// Run a real migration with no files to move: the `other` backend is empty.
async fn run_empty(
    setup: &Setup,
    user: &AuthUser,
    headers: axum::http::HeaderMap,
) -> Result<(axum::http::StatusCode, MigrateResponse), ApiError> {
    migrate(
        State(setup.state.clone()),
        Extension(user.clone()),
        headers,
        Json(MigrateRequest {
            source: "other".into(),
            destination: "local".into(),
            filenames: vec![],
            delete_source: false,
            dry_run: false,
        }),
    )
    .await
    .map(|response| (response.status, response.body))
}

#[tokio::test]
async fn an_empty_migration_rechecks_authority_without_taking_the_write_lock() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::concurrent_pool(tmp.path()).await;
    let setup = setup_in(tmp, pool).await;
    let headers = crate::api::media::test_session_headers(&setup.pool, setup.owner.id).await;
    // Another writer holds the write lock and the admin's account row.
    let mut held = sakka_db::begin_write(&setup.pool).await.unwrap();
    sqlx::query(sakka_db::sq("UPDATE users SET id=id WHERE id=$1"))
        .bind(setup.owner.id)
        .execute(&mut **held)
        .await
        .unwrap();

    let result = tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        run_empty(&setup, &setup.owner, headers),
    )
    .await;
    drop(held);

    let (status, response) = result
        .expect("an empty migration waited for the write lock")
        .unwrap();
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(response.migrated, 0);
}

#[tokio::test]
async fn an_empty_migration_by_a_former_admin_is_refused() {
    let setup = setup().await;
    sqlx::query(sakka_db::sq("UPDATE users SET role='user' WHERE id=$1"))
        .bind(setup.owner.id)
        .execute(&setup.pool)
        .await
        .unwrap();
    let headers = crate::api::media::test_session_headers(&setup.pool, setup.owner.id).await;

    let (status, _) = error_details(run_empty(&setup, &setup.owner, headers).await);
    assert_eq!(status, axum::http::StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_empty_migration_with_a_revoked_session_is_refused() {
    let setup = setup().await;
    let headers = crate::api::media::test_session_headers(&setup.pool, setup.owner.id).await;
    sakka_db::sessions::delete_for_user(&setup.pool, setup.owner.id)
        .await
        .unwrap();

    let (status, _) = error_details(run_empty(&setup, &setup.owner, headers).await);
    assert_eq!(status, axum::http::StatusCode::UNAUTHORIZED);
}
