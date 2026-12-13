//! PostgreSQL fixtures, of two kinds. A database fixture is a new database
//! copied with `CREATE DATABASE ... TEMPLATE` from a template database the
//! test process migrated once; a copy takes a fraction of the time running
//! every migration does. A schema fixture is a new schema in the shared test
//! database, migrated on its own, for tests that move rows between fixtures
//! in one transaction.
//!
//! Every connection to a fixture carries the fixture's name as its
//! `application_name`. A new fixture first drops the fixtures finished tests
//! left behind: those no session names that are older than a grace period
//! or carry no creation time. A test that closes every pool on a fixture and
//! opens a new one holds the name across the gap with
//! [`super::hold_fixture`]. A template database is named like a fixture, and
//! a connection named after it stays open until the process ends.
//!
//! A copy holds the values the migrations and the data upgrade wrote when
//! the template was made, so a value stamped with the current time is older
//! in every copy. The stamped values are the publication queue clock and two
//! settings rows' `updated_at`, which behave the same when older; the tests
//! fail if another starts to be stamped.

use sqlx::Connection;
use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgConnection};
use std::str::FromStr;
use tokio::sync::OnceCell;

/// Connections a fixture pool may open, so a test can hold one connection
/// while another waits on it.
pub(super) const FIXTURE_MAX_CONNECTIONS: u32 = 4;

/// Names every PostgreSQL fixture schema and database start with.
const FIXTURE_PREFIX: &str = "owned_test_";

/// How long after its creation an unnamed fixture is kept. It is only a
/// margin: the connection that creates a fixture is named after it, a live
/// pool keeps a named connection, and the tests that close a fixture's pools
/// and reopen it hold its name across the gap. A longer grace keeps finished
/// fixtures longer: at 120 s the copied databases of the PostgreSQL bin
/// tests outgrew a 16 GB data directory.
const ORPHAN_GRACE_SECONDS: i64 = 10;

/// First key of the advisory lock a sweeper takes on an orphan; the second is
/// the hash of the orphan's name. Any fixed value works: product code takes
/// only one-key advisory locks, and those never conflict with two-key ones.
const SWEEP_LOCKS: i32 = 0x5357_4550;

/// This process's templates, by name, or the error their build failed with.
type Template = OnceCell<Result<String, String>>;

static CONTENT_TEMPLATE: Template = OnceCell::const_new();
static FIREWALL_TEMPLATE: Template = OnceCell::const_new();

/// A pool on a new database copied from this process's content template,
/// which ran the content migrations and the startup data upgrade.
pub(super) async fn content_database() -> crate::Pool {
    let template = template(&CONTENT_TEMPLATE, async {
        let (name, pool) = new_template(sqlx::migrate!("./migrations-pg")).await;
        crate::upgrade_data(&pool).await.unwrap();
        pool.close().await;
        name
    })
    .await;
    database_pool(template).await
}

/// A pool on a new database copied from this process's firewall template,
/// which ran the firewall migrations.
pub(super) async fn firewall_database() -> crate::Pool {
    let template = template(&FIREWALL_TEMPLATE, async {
        let (name, pool) = new_template(sqlx::migrate!("./firewall-migrations-pg")).await;
        pool.close().await;
        name
    })
    .await;
    database_pool(template).await
}

/// The name of the template `cell` holds, which `build` makes the first
/// time. A failed build is kept too, so every later test reports it at once
/// instead of building again, which would leave one more half-built template
/// and one more connection holding its name each time.
async fn template(
    cell: &'static Template,
    build: impl Future<Output = String> + Send + 'static,
) -> &'static str {
    let built = cell
        .get_or_init(|| async { tokio::spawn(build).await.map_err(panic_message) })
        .await;
    match built {
        Ok(name) => name,
        Err(message) => panic!("template database build failed: {message}"),
    }
}

/// What a task that ended in a panic panicked with.
fn panic_message(error: tokio::task::JoinError) -> String {
    if !error.is_panic() {
        return error.to_string();
    }
    let panic = error.into_panic();
    panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()))
        .unwrap_or_else(|| "the build panicked".to_owned())
}

/// A new database migrated with `migrations`, to copy fixtures from, and a
/// pool on it for further setup. PostgreSQL copies only a database no session
/// is connected to, so the caller closes the pool before the first copy.
async fn new_template(migrations: Migrator) -> (String, crate::Pool) {
    let name = fixture_name();
    hold_name(&name).await;
    let mut admin = admin(&name).await;
    create_database(&mut admin, &name, None).await;
    admin.close().await.unwrap();
    let pool = connect(database_options(&name), 1).await;
    migrations.run(&pool).await.unwrap();
    (name, pool)
}

/// Keep a connection named `name` open until the process ends, so sweeps
/// leave the fixture of that name alone. It runs on a thread with a runtime
/// of its own, as the runtime of the test that asks for it ends with the test.
async fn hold_name(name: &str) {
    let options = shared_options().application_name(name);
    let (opened, wait) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let _connection = PgConnection::connect_with(&options).await.unwrap();
            let _ = opened.send(());
            std::future::pending::<()>().await;
        });
    });
    wait.await
        .expect("open a connection named after the template database");
}

/// A connection to the shared test database named after the fixture `pool`
/// is on. While it is open, sweeps leave the fixture alone, also when the
/// test has closed every pool on it.
pub(super) async fn hold_fixture(pool: &crate::Pool) -> PgConnection {
    let name = pool
        .connect_options()
        .get_application_name()
        .expect("a fixture pool carries its fixture's name")
        .to_owned();
    admin(&name).await
}

/// Hold the name of the database fixture `pool` is on for the rest of the
/// process, close `pool`, and return the name. The hold is a connection
/// to the shared test database named after the fixture, never one to
/// the fixture itself, so the fixture can be the template of copies.
pub(super) async fn capture_database(pool: crate::Pool) -> String {
    let name = pool
        .connect_options()
        .get_database()
        .expect("a database fixture pool names its database")
        .to_owned();
    assert!(is_fixture_name(&name), "{name} is not a database fixture");
    hold_name(&name).await;
    pool.close().await;
    name
}

/// A pool on a new database copied from `template`, named after it.
pub(super) async fn database_pool(template: &str) -> crate::Pool {
    let name = fixture_name();
    // Every connection to a fixture carries its name, this one from before
    // the fixture exists, so no other test process mistakes a fixture still
    // being set up for one left behind.
    let mut admin = admin(&name).await;
    drop_orphans(&mut admin).await;
    create_database(&mut admin, &name, Some(template)).await;
    let pool = connect(database_options(&name), FIXTURE_MAX_CONNECTIONS).await;
    admin.close().await.unwrap();
    pool
}

/// Create database `name`, a copy of `template` or else empty, and date it.
async fn create_database(admin: &mut PgConnection, name: &str, template: Option<&str>) {
    let statement = match template {
        Some(template) => format!("CREATE DATABASE {name} TEMPLATE {template}"),
        None => format!("CREATE DATABASE {name}"),
    };
    execute(admin, statement).await;
    let created = now(admin).await;
    execute(admin, format!("COMMENT ON DATABASE {name} IS '{created}'")).await;
}

/// A pool on a new fixture schema in the shared test database, named after it.
pub(super) async fn schema_pool(max_connections: u32) -> crate::Pool {
    let schema = fixture_name();
    // Named before the schema exists, as a database fixture is.
    let mut admin = admin(&schema).await;
    drop_orphans(&mut admin).await;
    execute(&mut admin, format!("CREATE SCHEMA {schema}")).await;
    let created = now(&mut admin).await;
    execute(
        &mut admin,
        format!("COMMENT ON SCHEMA {schema} IS '{created}'"),
    )
    .await;
    let pool = connect(
        shared_options()
            .application_name(&schema)
            .options([("search_path", schema.as_str())]),
        max_connections,
    )
    .await;
    admin.close().await.unwrap();
    pool
}

/// One connection stays open for the pool's lifetime, so the fixture keeps a
/// named session until the pool is dropped. sqlx by default closes a
/// connection after 10 minutes idle or 30 minutes open and only then opens
/// its replacement, which would leave the fixture with no session for a
/// moment; fixture pools turn both off.
pub(super) async fn connect(options: PgConnectOptions, max_connections: u32) -> crate::Pool {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(max_connections)
        .min_connections(1)
        .idle_timeout(None)
        .max_lifetime(None)
        .connect_with(options)
        .await
        .unwrap()
}

/// Drop the fixture `pool` is on and close the pool: the schema it searches
/// when that is a fixture schema, else its database.
pub(super) async fn drop_fixture(pool: crate::Pool) {
    let (schema, database): (String, String) =
        sqlx::query_as("SELECT current_schema(), current_database()")
            .fetch_one(&pool)
            .await
            .unwrap();
    if is_fixture_name(&schema) {
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
        return;
    }
    assert!(
        is_fixture_name(&database),
        "{database} is not a fixture database and {schema} is not a fixture schema"
    );
    // Named after the database before the pool closes, so no sweep takes the
    // database for one left behind and drops it first.
    let mut admin = admin(&database).await;
    pool.close().await;
    // Other pools the test opened on the database may still be connected; a
    // fixture schema is dropped while they are, too.
    execute(&mut admin, format!("DROP DATABASE {database} WITH (FORCE)")).await;
    admin.close().await.unwrap();
}

/// Whether `name` has the form this module gives fixtures: the prefix and a
/// UUID's 32 hex digits.
fn is_fixture_name(name: &str) -> bool {
    name.strip_prefix(FIXTURE_PREFIX)
        .is_some_and(|suffix| suffix.len() == 32 && suffix.chars().all(|c| c.is_ascii_hexdigit()))
}

fn fixture_name() -> String {
    format!("{FIXTURE_PREFIX}{}", uuid::Uuid::new_v4().simple())
}

/// The shared test database the environment names.
fn shared_options() -> PgConnectOptions {
    let url = std::env::var("SAKKA_TEST_DATABASE_URL")
        .expect("SAKKA_TEST_DATABASE_URL is required for PostgreSQL tests");
    PgConnectOptions::from_str(&url).unwrap()
}

/// Fixture database `name`, with connections named after it.
fn database_options(name: &str) -> PgConnectOptions {
    shared_options().database(name).application_name(name)
}

/// A connection to the shared test database, named `name`.
async fn admin(name: &str) -> PgConnection {
    PgConnection::connect_with(&shared_options().application_name(name))
        .await
        .unwrap()
}

async fn execute(connection: &mut PgConnection, statement: String) {
    sqlx::query(sqlx::AssertSqlSafe(statement))
        .execute(&mut *connection)
        .await
        .unwrap();
}

/// The database clock in whole seconds. It dates fixtures, so every test
/// host ages them alike.
async fn now(connection: &mut PgConnection) -> i64 {
    sqlx::query_scalar("SELECT EXTRACT(EPOCH FROM now())::BIGINT")
        .fetch_one(&mut *connection)
        .await
        .unwrap()
}

/// A fixture finished tests left behind.
enum Orphan {
    Schema(String),
    Database(String),
}

impl Orphan {
    fn name(&self) -> &str {
        match self {
            Self::Schema(name) | Self::Database(name) => name,
        }
    }

    fn drop_statement(&self) -> String {
        match self {
            Self::Schema(name) => format!("DROP SCHEMA IF EXISTS {name} CASCADE"),
            Self::Database(name) => format!("DROP DATABASE IF EXISTS {name}"),
        }
    }
}

/// Drop the fixtures finished tests left behind, as [`orphans`] finds them
/// on the database clock. A dropped pool closes its connections but cannot
/// drop its fixture, so each new fixture removes those left by finished
/// tests and earlier test processes.
async fn drop_orphans(connection: &mut PgConnection) {
    let clock = now(connection).await;
    let orphans = orphans(connection, clock).await;
    drop_each(connection, &orphans).await;
}

/// The fixture schemas in the shared test database and the fixture
/// databases that no live session names and that, at `now` in whole seconds,
/// are older than the grace period or carry no creation time at all. A
/// fixture is what [`is_fixture_name`] accepts; the queries only narrow the
/// catalogue to names with the prefix.
async fn orphans(connection: &mut PgConnection, now: i64) -> Vec<Orphan> {
    let schemas: Vec<String> = sqlx::query_scalar(
        "SELECT nspname FROM pg_namespace n
         WHERE starts_with(nspname, $1)
           AND nspname NOT IN (
               SELECT application_name FROM pg_stat_activity
               WHERE application_name IS NOT NULL)
           AND NOT COALESCE(
               obj_description(n.oid, 'pg_namespace') ~ '^[0-9]{1,18}$'
               AND obj_description(n.oid, 'pg_namespace')::BIGINT > $2 - $3,
               false)",
    )
    .bind(FIXTURE_PREFIX)
    .bind(now)
    .bind(ORPHAN_GRACE_SECONDS)
    .fetch_all(&mut *connection)
    .await
    .unwrap();
    let databases: Vec<String> = sqlx::query_scalar(
        "SELECT datname FROM pg_database d
         WHERE starts_with(datname, $1)
           AND datname NOT IN (
               SELECT application_name FROM pg_stat_activity
               WHERE application_name IS NOT NULL)
           AND NOT COALESCE(
               shobj_description(d.oid, 'pg_database') ~ '^[0-9]{1,18}$'
               AND shobj_description(d.oid, 'pg_database')::BIGINT > $2 - $3,
               false)",
    )
    .bind(FIXTURE_PREFIX)
    .bind(now)
    .bind(ORPHAN_GRACE_SECONDS)
    .fetch_all(&mut *connection)
    .await
    .unwrap();
    schemas
        .into_iter()
        .map(Orphan::Schema)
        .chain(databases.into_iter().map(Orphan::Database))
        .filter(|orphan| is_fixture_name(orphan.name()))
        .collect()
}

/// Drop each of `orphans`. Fixtures created at the same time find the same
/// orphans; each orphan is dropped by the sweeper that takes its lock first.
/// The others go on to the next orphan, and once their own drops are done
/// wait for each lock they skipped and find that orphan gone. So a sweep
/// returns only after every orphan it found was dropped or failed to drop,
/// and concurrent sweepers split the drops instead of each waiting through
/// all of them.
async fn drop_each(connection: &mut PgConnection, orphans: &[Orphan]) {
    let mut skipped = Vec::new();
    for orphan in orphans {
        let taken: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1, hashtext($2))")
            .bind(SWEEP_LOCKS)
            .bind(orphan.name())
            .fetch_one(&mut *connection)
            .await
            .unwrap();
        if taken {
            drop_and_unlock(connection, orphan).await;
        } else {
            skipped.push(orphan);
        }
    }
    for orphan in skipped {
        sqlx::query("SELECT pg_advisory_lock($1, hashtext($2))")
            .bind(SWEEP_LOCKS)
            .bind(orphan.name())
            .execute(&mut *connection)
            .await
            .unwrap();
        drop_and_unlock(connection, orphan).await;
    }
}

/// Drop `orphan`, which this connection holds the sweep lock on, and release
/// the lock.
async fn drop_and_unlock(connection: &mut PgConnection, orphan: &Orphan) {
    // A sweeper that took the lock earlier may have dropped it already.
    let _ = sqlx::query(sqlx::AssertSqlSafe(orphan.drop_statement()))
        .execute(&mut *connection)
        .await;
    sqlx::query("SELECT pg_advisory_unlock($1, hashtext($2))")
        .bind(SWEEP_LOCKS)
        .bind(orphan.name())
        .execute(&mut *connection)
        .await
        .unwrap();
}

#[cfg(test)]
mod tests;
