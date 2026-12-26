//! Isolated, migrated database fixtures for both supported backends.
//! PostgreSQL tests require a disposable database on a server where the test
//! role may create databases. Later fixtures drop the fixtures a panic or a
//! test without teardown left behind.

#![allow(
    clippy::unwrap_used,
    reason = "test fixtures; a failed setup should fail the test"
)]

pub mod baitai_jobs;
#[cfg(test)]
mod captured_tests;
mod credentials;
#[cfg(feature = "postgres")]
mod postgres;
#[cfg(feature = "sqlite")]
mod template;
pub use credentials::{
    api_token_by_hash, create_api_token, create_api_token_with_factor, create_session,
    create_session_with_factor, create_user,
};
#[cfg(feature = "postgres")]
use postgres::{FIXTURE_MAX_CONNECTIONS, connect, schema_pool};

/// Longest wait for a call that a test only expects to finish: a call that
/// never returns fails the test after this long. It does not measure speed,
/// which depends on the machine and its load; a test that checks speed uses
/// its own bound.
pub const HANG_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

pub async fn pool() -> crate::Pool {
    #[cfg(feature = "sqlite")]
    {
        template::content().await
    }
    #[cfg(feature = "postgres")]
    {
        postgres::content_database().await
    }
}

/// A migrated content database that on PostgreSQL is a schema in the shared
/// test database rather than a database of its own, for tests that move rows
/// between fixtures in one transaction. On SQLite it is [`pool`].
pub async fn shared_database_pool() -> crate::Pool {
    #[cfg(feature = "sqlite")]
    {
        pool().await
    }
    #[cfg(feature = "postgres")]
    {
        let pool = postgres_pool(sqlx::migrate!("./migrations-pg")).await;
        crate::upgrade_data(&pool).await.unwrap();
        pool
    }
}

/// A database migrated up to and including `version`, so a test can store
/// rows as they were before a later migration and then run it.
#[cfg(test)]
pub(crate) async fn pool_at_version(version: i64) -> crate::Pool {
    #[cfg(feature = "sqlite")]
    {
        let pool = crate::open_in_memory().await.unwrap();
        sqlx::migrate!("./migrations-sqlite")
            .run_to(version, &pool)
            .await
            .unwrap();
        pool
    }
    #[cfg(feature = "postgres")]
    {
        let mut migrations = sqlx::migrate!("./migrations-pg");
        migrations.migrations = migrations
            .iter()
            .filter(|migration| migration.version <= version)
            .cloned()
            .collect::<Vec<_>>()
            .into();
        postgres_pool(migrations).await
    }
}

/// Run the migrations a [`pool_at_version`] database has not run yet.
#[cfg(test)]
pub(crate) async fn finish_migrations(pool: &crate::Pool) {
    #[cfg(feature = "sqlite")]
    sqlx::migrate!("./migrations-sqlite")
        .run(pool)
        .await
        .unwrap();
    #[cfg(feature = "postgres")]
    sqlx::migrate!("./migrations-pg")
        .set_locking(false)
        .run(pool)
        .await
        .unwrap();
}

pub async fn firewall_pool() -> crate::Pool {
    #[cfg(feature = "sqlite")]
    {
        template::firewall().await
    }
    #[cfg(feature = "postgres")]
    {
        postgres::firewall_database().await
    }
}

/// [`shared_database_pool`] for the firewall database.
pub async fn shared_database_firewall_pool() -> crate::Pool {
    #[cfg(feature = "sqlite")]
    {
        firewall_pool().await
    }
    #[cfg(feature = "postgres")]
    {
        postgres_pool(sqlx::migrate!("./firewall-migrations-pg")).await
    }
}

/// A test database kept as it was when captured, to copy for every test
/// that needs that state. Made with [`capture_database`]; copied with
/// [`copy_captured_database`].
pub struct CapturedDatabase {
    /// The serialized database.
    #[cfg(feature = "sqlite")]
    image: Vec<u8>,
    /// The options the captured database's connection was opened with.
    #[cfg(feature = "sqlite")]
    options: sqlx::sqlite::SqliteConnectOptions,
    /// The fixture database itself, the template of every copy.
    #[cfg(feature = "postgres")]
    database: String,
}

/// Capture the database `pool` is on, made by [`pool`] or
/// [`firewall_pool`], and close `pool`. On SQLite the database is
/// serialized. On PostgreSQL it stays as it is and is the template of
/// every copy. PostgreSQL copies a database only while no other session is
/// connected to it, so the fixture's name is held for the rest of the test
/// process by a connection to the shared test database, never by one to
/// the fixture, and sweeps leave the fixture alone.
pub async fn capture_database(pool: crate::Pool) -> CapturedDatabase {
    #[cfg(feature = "sqlite")]
    {
        let (image, options) = template::capture(pool).await;
        CapturedDatabase { image, options }
    }
    #[cfg(feature = "postgres")]
    {
        CapturedDatabase {
            database: postgres::capture_database(pool).await,
        }
    }
}

/// A new database equal to `captured` as it was captured, on a pool
/// opened as the captured database's was. Copies share nothing: a write
/// to one is never seen in another.
pub async fn copy_captured_database(captured: &CapturedDatabase) -> crate::Pool {
    #[cfg(feature = "sqlite")]
    {
        template::copy_captured(&captured.image, &captured.options).await
    }
    #[cfg(feature = "postgres")]
    {
        postgres::database_pool(&captured.database).await
    }
}

/// An instance-token settings writer on `content`, for seeding firewall rules
/// the way `POST /admin/firewall/*` writes them. Commit it after the write.
pub async fn rule_writer(content: &crate::Pool) -> crate::settings::admin_write::AdminWrite {
    use crate::settings::admin_write::{BeginAdminWrite, begin};
    match begin(
        content,
        crate::grant_authority::GrantActor::GlobalToken,
        false,
    )
    .await
    .unwrap()
    {
        BeginAdminWrite::Granted(writer) => writer,
        _ => panic!("the instance token holds settings authority"),
    }
}

/// A migrated database that admits concurrent connections, for tests where one
/// connection waits on another. The SQLite fixture is a single in-memory
/// connection, so SQLite opens the project's database file as the server does;
/// a PostgreSQL fixture already pools several connections.
pub async fn concurrent_pool(project_dir: &std::path::Path) -> crate::Pool {
    #[cfg(feature = "sqlite")]
    {
        crate::init(project_dir).await.unwrap()
    }
    #[cfg(feature = "postgres")]
    {
        let _ = project_dir;
        pool().await
    }
}

/// A write transaction holding the publication queue lock, which every
/// post file edit takes first. On SQLite the write transaction alone blocks
/// other writers; on PostgreSQL only the row lock does. Drop it to release.
pub async fn hold_publication_queue(pool: &crate::Pool) -> crate::WriteTransaction {
    let mut tx = crate::begin_write(pool).await.unwrap();
    crate::sidebars::lock_queue(&mut tx).await.unwrap();
    tx
}

/// Wait until a transaction on this test's pool is blocked by `holder`.
#[cfg(all(test, feature = "postgres"))]
pub(crate) async fn wait_until_blocked_by(p: &crate::Pool, holder: i32) {
    tokio::time::timeout(HANG_LIMIT, async {
        loop {
            let blocked: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE application_name=current_setting('application_name') AND $1=ANY(pg_blocking_pids(pid)))")
                .bind(holder)
                .fetch_one(p)
                .await
                .unwrap();
            if blocked {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("The writer never waited for the holder's row lock");
}

/// Open the database behind `pool` again, as a second or restarted server
/// process does: the migrations and startup data upgrades run over the rows
/// already stored.
pub async fn reopen(pool: &crate::Pool, project_dir: &std::path::Path) -> crate::Pool {
    #[cfg(feature = "sqlite")]
    {
        let _ = pool;
        crate::init(project_dir).await.unwrap()
    }
    #[cfg(feature = "postgres")]
    {
        let _ = project_dir;
        let reopened = connect((*pool.connect_options()).clone(), FIXTURE_MAX_CONNECTIONS).await;
        sqlx::migrate!("./migrations-pg")
            .set_locking(false)
            .run(&reopened)
            .await
            .unwrap();
        crate::upgrade_data(&reopened).await.unwrap();
        reopened
    }
}

/// Keeps the fixture a pool is on from being dropped as left behind while
/// the test has no pool open on it. Take it before `pool.close()` and keep
/// it until [`reopen`] has returned. On SQLite there is nothing to keep.
pub struct FixtureHold {
    #[cfg(feature = "postgres")]
    _session: sqlx::postgres::PgConnection,
}

/// A [`FixtureHold`] on the fixture `pool` is on.
pub async fn hold_fixture(pool: &crate::Pool) -> FixtureHold {
    #[cfg(feature = "sqlite")]
    {
        let _ = pool;
        FixtureHold {}
    }
    #[cfg(feature = "postgres")]
    {
        FixtureHold {
            _session: postgres::hold_fixture(pool).await,
        }
    }
}

#[cfg(feature = "postgres")]
pub(crate) async fn postgres_pool(mut migrations: sqlx::migrate::Migrator) -> crate::Pool {
    let pool = schema_pool(FIXTURE_MAX_CONNECTIONS).await;
    // Each schema has its own migration history; SQLx's advisory lock is
    // database-wide and would serialize unrelated fixtures. Production keeps it.
    migrations.set_locking(false).run(&pool).await.unwrap();
    pool
}

/// A pool on a new, empty fixture schema, for a test that keeps its own
/// tables there. The schema is cleaned up like any other fixture schema.
#[cfg(feature = "postgres")]
pub async fn empty_pool() -> crate::Pool {
    schema_pool(FIXTURE_MAX_CONNECTIONS).await
}

/// [`empty_pool`] with one connection, for a caller that runs one statement
/// at a time. sqlx hands a released connection back to its pool from a
/// spawned task, so a pool that may open more connections opens a second
/// one when the next statement starts before that task has run, and keeps
/// it until the pool closes.
#[cfg(feature = "postgres")]
pub async fn empty_pool_with_one_connection() -> crate::Pool {
    schema_pool(1).await
}

/// A new pool on the fixture `pool` is on, set up as every fixture pool is.
/// It runs no migrations.
#[cfg(feature = "postgres")]
pub async fn reconnect(pool: &crate::Pool) -> crate::Pool {
    connect((*pool.connect_options()).clone(), FIXTURE_MAX_CONNECTIONS).await
}

/// [`reconnect`] with one connection, for a caller that runs one statement
/// at a time; see [`empty_pool_with_one_connection`].
#[cfg(feature = "postgres")]
pub async fn reconnect_with_one_connection(pool: &crate::Pool) -> crate::Pool {
    connect((*pool.connect_options()).clone(), 1).await
}

pub async fn seed(pool: &crate::Pool) {
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('game','Game'),('other','Other')")
        .execute(pool)
        .await
        .unwrap();
    crate::content_references::backfill(pool).await.unwrap();
}

/// Move database identity in fixtures that do not exercise filesystem operations.
pub async fn move_record(
    pool: &crate::Pool,
    post: &str,
    to: &crate::post_documents::PostLocation,
) -> anyhow::Result<()> {
    let from: (String, String, String) = sqlx::query_as(crate::sq(
        "SELECT space,category,slug FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(pool)
    .await?;
    assert_eq!(to.space, from.0);
    let mut row: crate::posts::PostRow = sqlx::query_as(crate::sq(
        "SELECT * FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(&from.0)
    .bind(&from.1)
    .bind(&from.2)
    .fetch_one(pool)
    .await?;
    row.category = to.category.clone();
    row.slug = to.slug.clone();
    crate::posts::relocate(pool, &from.0, &from.1, &from.2, &row).await
}

/// Reject a write inside the database so callers must exercise rollback paths.
pub async fn reject_write(pool: &crate::Pool, table: &str, event: &str) {
    create_rejection(pool, table, event, None).await;
}

/// Reject only the rows matching `condition`, a trigger condition over `NEW`
/// or `OLD` that both databases accept, such as `NEW.space = 'occupied'`.
pub async fn reject_write_when(pool: &crate::Pool, table: &str, event: &str, condition: &str) {
    create_rejection(pool, table, event, Some(condition)).await;
}

/// Remove a rejection added by [`reject_write`] or [`reject_write_when`].
pub async fn allow_write(pool: &crate::Pool, table: &str, event: &str) {
    check_rejection_target(table, event);
    #[cfg(feature = "postgres")]
    let statement = format!("DROP TRIGGER reject_{table}_{event} ON {table}");
    #[cfg(feature = "sqlite")]
    let statement = format!("DROP TRIGGER reject_{table}_{event}");
    sqlx::query(sqlx::AssertSqlSafe(statement))
        .execute(pool)
        .await
        .unwrap();
}

/// Let a transaction that inserts into `table` run and fail when it commits.
pub async fn reject_commit(pool: &crate::Pool, table: &str) {
    check_rejection_target(table, "INSERT");
    let mut statements = vec![
        "CREATE TABLE rejected_commit_parent (id BIGINT PRIMARY KEY)".to_owned(),
        "CREATE TABLE rejected_commit (id BIGINT REFERENCES rejected_commit_parent(id)
         DEFERRABLE INITIALLY DEFERRED)"
            .to_owned(),
    ];
    #[cfg(feature = "postgres")]
    statements.extend([
        "CREATE FUNCTION reject_test_commit() RETURNS trigger AS $$
         BEGIN INSERT INTO rejected_commit VALUES (1); RETURN NEW; END;
         $$ LANGUAGE plpgsql"
            .to_owned(),
        format!(
            "CREATE TRIGGER reject_{table}_commit AFTER INSERT ON {table}
             FOR EACH ROW EXECUTE FUNCTION reject_test_commit()"
        ),
    ]);
    #[cfg(feature = "sqlite")]
    statements.push(format!(
        "CREATE TRIGGER reject_{table}_commit AFTER INSERT ON {table}
         BEGIN INSERT INTO rejected_commit VALUES (1); END"
    ));
    for statement in statements {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(pool)
            .await
            .unwrap();
    }
}

fn check_rejection_target(table: &str, event: &str) {
    assert!(!table.is_empty() && table.bytes().all(|c| c.is_ascii_lowercase() || c == b'_'));
    assert!(matches!(event, "INSERT" | "UPDATE" | "DELETE"));
}

async fn create_rejection(pool: &crate::Pool, table: &str, event: &str, condition: Option<&str>) {
    check_rejection_target(table, event);
    let when = condition
        .map(|condition| format!("WHEN ({condition})"))
        .unwrap_or_default();
    #[cfg(feature = "postgres")]
    sqlx::query(
        "CREATE OR REPLACE FUNCTION reject_test_write() RETURNS trigger AS $$
         BEGIN RAISE EXCEPTION 'injected write failure'; END;
         $$ LANGUAGE plpgsql",
    )
    .execute(pool)
    .await
    .unwrap();
    #[cfg(feature = "postgres")]
    let statement = format!(
        "CREATE TRIGGER reject_{table}_{event} BEFORE {event} ON {table}
         FOR EACH ROW {when} EXECUTE FUNCTION reject_test_write()"
    );
    #[cfg(feature = "sqlite")]
    let statement = format!(
        "CREATE TRIGGER reject_{table}_{event} BEFORE {event} ON {table}
         {when} BEGIN SELECT RAISE(ABORT, 'injected write failure'); END"
    );
    sqlx::query(sqlx::AssertSqlSafe(statement))
        .execute(pool)
        .await
        .unwrap();
}

/// A user with a live session. `grant` presents it to a write, so a test's writes
/// pass the same credential check as a request's.
#[derive(Clone)]
pub struct TestWriter {
    pub user_id: i64,
    presenting_hash: String,
}

impl TestWriter {
    pub fn grant(&self) -> crate::grant_authority::GrantActor<'_> {
        crate::grant_authority::GrantActor::Personal {
            user_id: self.user_id,
            presenting_hash: &self.presenting_hash,
        }
    }

    pub fn reader(&self) -> crate::post_documents::DocumentReader {
        crate::post_documents::DocumentReader::new(self.user_id)
    }
}

/// Give `user_id` a live session and return a writer presenting it.
pub async fn writer(pool: &crate::Pool, user_id: i64) -> TestWriter {
    let token = uuid::Uuid::new_v4().to_string();
    crate::sessions::create(pool, &token, user_id, 3600)
        .await
        .unwrap();
    TestWriter {
        user_id,
        presenting_hash: sakka_auth::sha256_hex(&token),
    }
}

/// [`writer`] for a pool held at a schema version before migration 0124,
/// whose sessions table has no second factor column.
pub async fn writer_before_second_factors(pool: &crate::Pool, user_id: i64) -> TestWriter {
    let token = uuid::Uuid::new_v4().to_string();
    credentials::create_session_before_second_factors(pool, &token, user_id, 3600)
        .await
        .unwrap();
    TestWriter {
        user_id,
        presenting_hash: sakka_auth::sha256_hex(&token),
    }
}

/// Record an indexed file without changing its text before a fixture edits it.
pub async fn post_from_file(
    pool: &crate::Pool,
    actor: crate::grant_authority::GrantActor<'_>,
    location: &crate::post_documents::PostLocation,
    raw: &str,
) -> Result<crate::post_documents::PostDocumentState, crate::post_documents::DocumentError> {
    use crate::post_documents::{CreateFromFileRequest, SaveMode, create_from_file, source_hash};
    let document =
        sakka_content::content::source_envelope::SourceEnvelope::parse(raw.into())?.draft();
    create_from_file(
        pool,
        actor,
        CreateFromFileRequest {
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            location: location.clone(),
            file_raw: raw.into(),
            expected_source_hash: source_hash(raw),
            request_id: uuid::Uuid::new_v4().to_string(),
            mode: SaveMode::default(),
            document,
        },
    )
    .await
}

/// Run `loss`, which takes an author's access, as if every publication time were
/// still ahead, and then let the times pass: the loss lies before all of them.
/// Panics if no post records it.
pub async fn lose_access_before_due(pool: &crate::Pool, loss: impl Future<Output = ()>) {
    let times: Vec<(String, String, String, String)> =
        sqlx::query_as("SELECT space,category,slug,publish_at FROM posts WHERE publish_at<>''")
            .fetch_all(pool)
            .await
            .unwrap();
    sqlx::query("UPDATE posts SET publish_at='2999-01-01T00:00:00Z' WHERE publish_at<>''")
        .execute(pool)
        .await
        .unwrap();
    loss.await;
    for (space, category, slug, publish_at) in times {
        sqlx::query(crate::sq(
            "UPDATE posts SET publish_at=$1 WHERE space=$2 AND category=$3 AND slug=$4",
        ))
        .bind(publish_at)
        .bind(space)
        .bind(category)
        .bind(slug)
        .execute(pool)
        .await
        .unwrap();
    }
    let moved = sqlx::query("UPDATE posts SET access_lost_at=0 WHERE access_lost_at IS NOT NULL")
        .execute(pool)
        .await
        .unwrap();
    assert_ne!(moved.rows_affected(), 0, "no post records a loss of access");
}

/// Seed pre-existing baseline storage, keeping ownership separate from attribution.
pub async fn insert_baseline_head(
    pool: &crate::Pool,
    location: &crate::post_documents::PostLocation,
    raw: &str,
    owner: Option<i64>,
    created_by: i64,
) -> String {
    crate::post_documents::insert_baseline_fixture(pool, location, raw, owner, created_by).await
}

/// Open the authority transaction a request holds for a space write, presenting
/// the global API token. Panics if the space is missing or hidden from that token.
pub async fn space_write(
    pool: &crate::Pool,
    space: &str,
) -> crate::spaces::authorized_write::SpaceWrite {
    use crate::spaces::authorized_write::{BeginSpaceWrite, begin_authorized_write};
    let actor = crate::grant_authority::GrantActor::GlobalToken;
    let BeginSpaceWrite::Granted(write) = begin_authorized_write(pool, actor, space).await.unwrap()
    else {
        panic!("the global token cannot write to space {space}");
    };
    write
}

/// An admin with a live session and the operator assignment that Page and sidebar
/// writes require. The global API token cannot make those writes.
pub async fn operator(pool: &crate::Pool) -> TestWriter {
    let name = format!("operator-{}", uuid::Uuid::new_v4());
    let user_id = crate::users::create(pool, &name, "unused-test-hash", crate::users::Role::Admin)
        .await
        .unwrap();
    crate::operators::grant(pool, user_id).await.unwrap();
    writer(pool, user_id).await
}

/// Capture a Page publication as the publish request does: an operator's write
/// that commits only when an operation comes back.
pub async fn enqueue_page(
    pool: &crate::Pool,
    slug: &str,
    expected: i64,
    request_id: &str,
) -> anyhow::Result<Option<crate::publications::Operation>> {
    use crate::pages::{BeginOperatorWrite, begin_operator_write};
    let operator = operator(pool).await;
    let BeginOperatorWrite::Granted(mut write) =
        begin_operator_write(pool, operator.grant()).await?
    else {
        panic!("the test operator cannot write pages");
    };
    let operation = write
        .enqueue_publication(slug, expected, request_id)
        .await?;
    if operation.is_some() {
        write.commit().await?;
    }
    Ok(operation)
}

/// Capture a sidebar publication as the publish request does: an operator's write
/// that commits only when an operation comes back.
pub async fn enqueue_sidebar(
    pool: &crate::Pool,
    slug: &str,
    expected: i64,
    request_id: &str,
) -> anyhow::Result<Option<crate::publications::Operation>> {
    use crate::sidebars::{BeginOperatorWrite, begin_operator_write};
    let operator = operator(pool).await;
    let BeginOperatorWrite::Granted(mut write) =
        begin_operator_write(pool, operator.grant()).await?
    else {
        panic!("the test operator cannot write sidebars");
    };
    let operation = write
        .enqueue_publication(slug, expected, request_id)
        .await?;
    if operation.is_some() {
        write.commit().await?;
    }
    Ok(operation)
}

/// Complete an automatic video, then prune its job behind 1,000 newer jobs.
/// The encoded source remains live; only its diagnostic history disappears.
pub async fn completed_video_after_history_prune(pool: &crate::Pool, filename: &str) -> i64 {
    crate::media::upsert(
        pool,
        &crate::media::MediaRow {
            filename: filename.into(),
            content_type: "video/quicktime".into(),
            size: 1,
            sha256: "a".repeat(64),
            uploaded_at: 1,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    crate::media::versions::ensure(pool, filename)
        .await
        .unwrap();
    let video = crate::baitai_jobs::enqueue(
        pool,
        filename,
        None,
        "local",
        "video",
        80,
        Some(r#"{"av1":true}"#),
    )
    .await
    .unwrap();
    sqlx::query(crate::sq(
        "UPDATE baitai_jobs SET status='processing' WHERE id=$1",
    ))
    .bind(video)
    .execute(pool)
    .await
    .unwrap();
    crate::baitai_jobs::mark_done(pool, video).await.unwrap();
    assert_eq!(
        crate::baitai_jobs::video_variant_manifest(pool)
            .await
            .unwrap()
            .get(filename),
        Some(&true),
        "the video is selected before history pruning"
    );
    let mut tx = crate::begin_write(pool).await.unwrap();
    let mut newest = 0;
    for index in 0..1000 {
        newest = crate::baitai_jobs::enqueue_with_refs_in(
            &mut tx,
            "newer.png",
            None,
            "local",
            "avif",
            80,
            None,
            None,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        sqlx::query(crate::sq("UPDATE baitai_jobs SET status=$1 WHERE id=$2"))
            .bind(if index == 999 { "processing" } else { "done" })
            .bind(newest)
            .execute(&mut **tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    crate::baitai_jobs::mark_done(pool, newest).await.unwrap();
    assert!(
        crate::baitai_jobs::get(pool, video)
            .await
            .unwrap()
            .is_none()
    );
    let terminal: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM baitai_jobs WHERE status IN ('done','failed','canceled')",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(terminal, 1000);
    video
}

/// Close `pool`; on PostgreSQL, drop the fixture it is on first.
pub async fn cleanup(pool: crate::Pool) {
    #[cfg(feature = "sqlite")]
    pool.close().await;
    #[cfg(feature = "postgres")]
    postgres::drop_fixture(pool).await;
}
