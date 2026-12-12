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
