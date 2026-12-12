//! PostgreSQL fixture schemas. Each fixture is a new schema in the shared
//! test database, and every connection to it carries the schema's name as
//! its `application_name`. A new fixture first drops the schemas finished
//! tests left behind: those no session names that are older than a grace
//! period or carry no creation time.

/// Connections a fixture pool may open, so a test can hold one connection
/// while another waits on it.
pub(super) const FIXTURE_MAX_CONNECTIONS: u32 = 4;

/// A pool on a new fixture schema, named after it.
pub(super) async fn schema_pool(max_connections: u32) -> crate::Pool {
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
    drop_orphans(&mut admin).await;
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
pub(super) async fn connect(
    options: sqlx::postgres::PgConnectOptions,
    max_connections: u32,
) -> crate::Pool {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(max_connections)
        .min_connections(1)
        .connect_with(options)
        .await
        .unwrap()
}

/// Names every PostgreSQL fixture schema starts with.
const FIXTURE_SCHEMA_PREFIX: &str = "owned_test_";

/// How long an unnamed fixture schema is kept. A test may close its pool and
/// open another on the same schema, leaving it briefly without a session.
const ORPHAN_GRACE_SECONDS: i64 = 120;

/// First key of the advisory lock a sweeper takes on an orphan; the second is
/// the hash of the orphan's name. Any fixed value works: product code takes
/// only one-key advisory locks, and those never conflict with two-key ones.
const SWEEP_LOCKS: i32 = 0x5357_4550;

/// Drop fixture schemas that no live session names and that are older than
/// the grace period, or carry no creation time at all. A dropped pool closes
/// its connections but cannot drop its schema, so each new fixture removes
/// those left by finished tests and earlier test processes.
async fn drop_orphans(connection: &mut sqlx::postgres::PgConnection) {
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
    let valid: Vec<String> = orphans
        .into_iter()
        .filter(|orphan| {
            orphan
                .strip_prefix(FIXTURE_SCHEMA_PREFIX)
                .is_some_and(|suffix| {
                    suffix
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                })
        })
        .collect();
    drop_each(connection, &valid).await;
}

/// Drop each of `orphans`. Fixtures created at the same time find the same
/// orphans; each orphan is dropped by the sweeper that takes its lock first.
/// The others go on to the next orphan, and once their own drops are done
/// wait for each lock they skipped and find that orphan gone. So a sweep
/// returns only after every orphan it found was dropped or failed to drop,
/// and concurrent sweepers split the drops instead of each waiting through
/// all of them.
async fn drop_each(connection: &mut sqlx::postgres::PgConnection, orphans: &[String]) {
    let mut skipped = Vec::new();
    for orphan in orphans {
        let taken: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1, hashtext($2))")
            .bind(SWEEP_LOCKS)
            .bind(orphan)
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
            .bind(orphan)
            .execute(&mut *connection)
            .await
            .unwrap();
        drop_and_unlock(connection, orphan).await;
    }
}

/// Drop `orphan`, which this connection holds the sweep lock on, and release
/// the lock.
async fn drop_and_unlock(connection: &mut sqlx::postgres::PgConnection, orphan: &str) {
    // A sweeper that took the lock earlier may have dropped it already.
    let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP SCHEMA IF EXISTS {orphan} CASCADE"
    )))
    .execute(&mut *connection)
    .await;
    sqlx::query("SELECT pg_advisory_unlock($1, hashtext($2))")
        .bind(SWEEP_LOCKS)
        .bind(orphan)
        .execute(&mut *connection)
        .await
        .unwrap();
}

#[cfg(test)]
mod tests;
