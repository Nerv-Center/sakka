//! Isolated, migrated database fixtures for both supported backends.
//! PostgreSQL tests require a disposable database; its owner removes any
//! schemas left by a panic or tests that rely on database teardown.

#![allow(
    clippy::unwrap_used,
    reason = "test fixtures; a failed setup should fail the test"
)]

pub mod baitai_jobs;
mod credentials;
pub use credentials::{
    api_token_by_hash, create_api_token, create_api_token_with_factor, create_session,
    create_session_with_factor, create_user,
};

pub async fn pool() -> crate::Pool {
    #[cfg(feature = "sqlite")]
    {
        crate::init_in_memory().await.unwrap()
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
        let options = sqlx::sqlite::SqliteConnectOptions::new().pragma("foreign_keys", "ON");
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap();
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
        crate::firewall::init_in_memory().await.unwrap()
    }
    #[cfg(feature = "postgres")]
    {
        postgres_pool(sqlx::migrate!("./firewall-migrations-pg")).await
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
        let reopened = sqlx::postgres::PgPoolOptions::new()
            .max_connections(4)
            .min_connections(1)
            .connect_with((*pool.connect_options()).clone())
            .await
            .unwrap();
        sqlx::migrate!("./migrations-pg")
            .set_locking(false)
            .run(&reopened)
            .await
            .unwrap();
        crate::upgrade_data(&reopened).await.unwrap();
        reopened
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

/// A new pool on the fixture schema `pool` is on, set up as every fixture
/// pool is. It runs no migrations.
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

/// Connections a fixture pool may open, so a test can hold one connection
/// while another waits on it.
#[cfg(feature = "postgres")]
const FIXTURE_MAX_CONNECTIONS: u32 = 4;

/// A pool on a new fixture schema, named after it.
#[cfg(feature = "postgres")]
async fn schema_pool(max_connections: u32) -> crate::Pool {
    use sqlx::Connection;
    use std::str::FromStr;
    let url = std::env::var("SAKKA_TEST_DATABASE_URL")
        .expect("SAKKA_TEST_DATABASE_URL is required for PostgreSQL tests");
    let schema = format!("{FIXTURE_SCHEMA_PREFIX}{}", uuid::Uuid::new_v4().simple());
    let options = sqlx::postgres::PgConnectOptions::from_str(&url)
        .unwrap()
        .application_name(&schema);
    // Every connection to a fixture schema carries its name, this one from
    // before the schema exists, so no other test process mistakes a fixture
    // still being set up for one left behind.
    let mut admin = sqlx::postgres::PgConnection::connect_with(&options)
        .await
        .unwrap();
    drop_orphaned_schemas(&mut admin).await;
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
        .execute(&mut admin)
        .await
        .unwrap();
    // The database's clock dates the schema, so every test host ages it alike.
    let created: i64 = sqlx::query_scalar("SELECT EXTRACT(EPOCH FROM now())::BIGINT")
        .fetch_one(&mut admin)
        .await
        .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "COMMENT ON SCHEMA {schema} IS '{created}'"
    )))
    .execute(&mut admin)
    .await
    .unwrap();
    let pool = connect(
        options.options([("search_path", schema.as_str())]),
        max_connections,
    )
    .await;
    admin.close().await.unwrap();
    pool
}

/// One connection stays open for the pool's lifetime, so the schema keeps a
/// named session until the fixture is dropped.
#[cfg(feature = "postgres")]
async fn connect(options: sqlx::postgres::PgConnectOptions, max_connections: u32) -> crate::Pool {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(max_connections)
        .min_connections(1)
        .connect_with(options)
        .await
        .unwrap()
}

/// Names every PostgreSQL fixture schema starts with.
#[cfg(feature = "postgres")]
const FIXTURE_SCHEMA_PREFIX: &str = "owned_test_";

/// How long an unnamed fixture schema is kept. A test may close its pool and
/// open another on the same schema, leaving it briefly without a session.
#[cfg(feature = "postgres")]
const ORPHAN_GRACE_SECONDS: i64 = 120;

/// Drop fixture schemas that no live session names and that are older than
/// the grace period, or carry no creation time at all. A dropped pool closes
/// its connections but cannot drop its schema, so each new fixture removes
/// those left by finished tests and earlier test processes.
#[cfg(feature = "postgres")]
async fn drop_orphaned_schemas(connection: &mut sqlx::postgres::PgConnection) {
    let orphans: Vec<String> = sqlx::query_scalar(
        "SELECT nspname FROM pg_namespace n
         WHERE starts_with(nspname, $1)
           AND nspname NOT IN (
               SELECT application_name FROM pg_stat_activity
               WHERE application_name IS NOT NULL)
           AND NOT COALESCE(
               obj_description(n.oid, 'pg_namespace') ~ '^[0-9]{1,18}$'
               AND obj_description(n.oid, 'pg_namespace')::BIGINT
                   > EXTRACT(EPOCH FROM now())::BIGINT - $2,
               false)",
    )
    .bind(FIXTURE_SCHEMA_PREFIX)
    .bind(ORPHAN_GRACE_SECONDS)
    .fetch_all(&mut *connection)
    .await
    .unwrap();
    for orphan in orphans {
        let valid = orphan
            .strip_prefix(FIXTURE_SCHEMA_PREFIX)
            .is_some_and(|suffix| {
                suffix
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            });
        if !valid {
            continue;
        }
        // Another test process may drop the same orphan first.
        let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP SCHEMA IF EXISTS {orphan} CASCADE"
        )))
        .execute(&mut *connection)
        .await;
    }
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

pub async fn cleanup(pool: crate::Pool) {
    #[cfg(feature = "postgres")]
    {
        let schema: String = sqlx::query_scalar("SELECT current_schema()")
            .fetch_one(&pool)
            .await
            .unwrap();
        let suffix = schema
            .strip_prefix("owned_test_")
            .expect("isolated test schema");
        assert!(suffix.len() == 32 && suffix.chars().all(|c| c.is_ascii_hexdigit()));
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
            .execute(&pool)
            .await
            .unwrap();
    }
    pool.close().await;
}

#[cfg(all(test, feature = "postgres"))]
mod fixture_schema_tests {
    use super::*;
    use sqlx::{Connection, postgres::PgConnection};
    use std::str::FromStr;

    async fn connect(application: &str) -> PgConnection {
        let url = std::env::var("SAKKA_TEST_DATABASE_URL").unwrap();
        let options = sqlx::postgres::PgConnectOptions::from_str(&url)
            .unwrap()
            .application_name(application);
        PgConnection::connect_with(&options).await.unwrap()
    }

    async fn execute(connection: &mut PgConnection, statement: String) {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(&mut *connection)
            .await
            .unwrap();
    }

    async fn exists(connection: &mut PgConnection, schema: &str) -> bool {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = $1)")
            .bind(schema)
            .fetch_one(&mut *connection)
            .await
            .unwrap()
    }

    /// A new fixture drops schemas finished tests left behind: an old one no
    /// session names, and one with no creation time. A recent unnamed schema,
    /// which a test reopening its pool may own, and an old schema a live
    /// session names stay.
    #[tokio::test]
    async fn fixtures_drop_schemas_left_behind_and_keep_live_or_recent_ones() {
        let name = || format!("{FIXTURE_SCHEMA_PREFIX}{}", uuid::Uuid::new_v4().simple());
        let (stale, undated, recent, held) = (name(), name(), name(), name());
        let mut setup = connect("fixture-schema-test").await;
        let now: i64 = sqlx::query_scalar("SELECT EXTRACT(EPOCH FROM now())::BIGINT")
            .fetch_one(&mut setup)
            .await
            .unwrap();
        // Fixtures in other tests sweep schemas at any moment. Each schema
        // appears already dated, and `held` already has its session, so any
        // sweep finds each one as this test describes it.
        let holder = connect(&held).await;
        let old = now - 2 * ORPHAN_GRACE_SECONDS;
        execute(&mut setup, format!("CREATE SCHEMA {undated}")).await;
        for (schema, created) in [(&stale, old), (&recent, now), (&held, old)] {
            let mut dated = setup.begin().await.unwrap();
            execute(&mut dated, format!("CREATE SCHEMA {schema}")).await;
            execute(
                &mut dated,
                format!("COMMENT ON SCHEMA {schema} IS '{created}'"),
            )
            .await;
            dated.commit().await.unwrap();
        }

        let pool = postgres_pool(sqlx::migrate!("./firewall-migrations-pg")).await;

        assert!(
            !exists(&mut setup, &stale).await,
            "an old unnamed schema is dropped"
        );
        assert!(
            !exists(&mut setup, &undated).await,
            "an undated schema is dropped"
        );
        assert!(exists(&mut setup, &recent).await, "a recent schema is kept");
        assert!(
            exists(&mut setup, &held).await,
            "a schema with a live session is kept"
        );

        for schema in [&recent, &held] {
            execute(&mut setup, format!("DROP SCHEMA {schema} CASCADE")).await;
        }
        holder.close().await.unwrap();
        setup.close().await.unwrap();
        cleanup(pool).await;
    }
}
