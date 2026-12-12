use super::*;
use crate::test_support::{cleanup, postgres_pool};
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

/// A sweep leaves an orphan another sweeper holds the lock on, drops the
/// others, then waits for that lock and drops the held orphan before it
/// returns.
#[tokio::test]
async fn a_sweep_skips_an_orphan_another_sweeper_holds_and_waits_for_it() {
    let name = || format!("{FIXTURE_SCHEMA_PREFIX}{}", uuid::Uuid::new_v4().simple());
    let (free, held) = (name(), name());
    let mut setup = connect("fixture-sweep-test").await;
    let now: i64 = sqlx::query_scalar("SELECT EXTRACT(EPOCH FROM now())::BIGINT")
        .fetch_one(&mut setup)
        .await
        .unwrap();
    // Dated now, so sweeps from fixtures in other tests leave both alone and
    // only the sweep below drops them.
    for schema in [&free, &held] {
        let mut dated = setup.begin().await.unwrap();
        execute(&mut dated, format!("CREATE SCHEMA {schema}")).await;
        execute(&mut dated, format!("COMMENT ON SCHEMA {schema} IS '{now}'")).await;
        dated.commit().await.unwrap();
    }
    let mut other = connect("fixture-sweep-test").await;
    sqlx::query("SELECT pg_advisory_lock($1, hashtext($2))")
        .bind(SWEEP_LOCKS)
        .bind(&held)
        .execute(&mut other)
        .await
        .unwrap();
    let mut sweeper = connect("fixture-sweep-test").await;
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut sweeper)
        .await
        .unwrap();
    let orphans = vec![free.clone(), held.clone()];
    let sweep = tokio::spawn(async move {
        drop_each(&mut sweeper, &orphans).await;
        sweeper
    });

    let waiting = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_locks
                 WHERE locktype = 'advisory' AND pid = $1 AND NOT granted
                   AND classid = $2::oid AND objid = hashtext($3)::oid AND objsubid = 2)",
            )
            .bind(pid)
            .bind(SWEEP_LOCKS)
            .bind(&held)
            .fetch_one(&mut setup)
            .await
            .unwrap();
            if waiting {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(
        waiting.is_ok(),
        "the sweep never waited for the held orphan"
    );
    assert!(
        !exists(&mut setup, &free).await,
        "the free orphan is dropped"
    );
    assert!(exists(&mut setup, &held).await, "the held orphan is left");
    assert!(!sweep.is_finished(), "the sweep waits for the held orphan");

    sqlx::query("SELECT pg_advisory_unlock($1, hashtext($2))")
        .bind(SWEEP_LOCKS)
        .bind(&held)
        .execute(&mut other)
        .await
        .unwrap();
    let sweeper = sweep.await.unwrap();
    assert!(
        !exists(&mut setup, &held).await,
        "the held orphan is dropped once its lock is free"
    );

    sweeper.close().await.unwrap();
    other.close().await.unwrap();
    setup.close().await.unwrap();
}
