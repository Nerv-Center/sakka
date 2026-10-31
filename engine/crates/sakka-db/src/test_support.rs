//! Isolated, migrated database fixtures for both supported backends.
//! PostgreSQL tests require a disposable database; its owner removes any
//! schemas left by a panic or tests that rely on database teardown.
pub async fn pool() -> crate::Pool {
    #[cfg(feature = "sqlite")]
    {
        crate::init_in_memory().await.unwrap()
    }
    #[cfg(feature = "postgres")]
    {
        let pool = postgres_pool(sqlx::migrate!("./migrations-pg")).await;
        crate::content_references::backfill(&pool).await.unwrap();
        crate::posts::backfill_date_order(&pool).await.unwrap();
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

#[cfg(feature = "postgres")]
pub(crate) async fn postgres_pool(mut migrations: sqlx::migrate::Migrator) -> crate::Pool {
    use std::str::FromStr;
    let url = std::env::var("SAKKA_TEST_DATABASE_URL")
        .expect("SAKKA_TEST_DATABASE_URL is required for PostgreSQL tests");
    let admin = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .unwrap();
    let schema = format!("owned_test_{}", uuid::Uuid::new_v4().simple());
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    let options = sqlx::postgres::PgConnectOptions::from_str(&url)
        .unwrap()
        .application_name(&schema)
        .options([("search_path", schema)]);
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await
        .unwrap();
    // Each schema has its own migration history; SQLx's advisory lock is
    // database-wide and would serialize unrelated fixtures. Production keeps it.
    migrations.set_locking(false).run(&pool).await.unwrap();
    pool
}

pub async fn seed(pool: &crate::Pool) {
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('game','Game'),('other','Other')")
        .execute(pool)
        .await
        .unwrap();
    crate::content_references::backfill(pool).await.unwrap();
}

/// Reject a write inside the database so callers must exercise rollback paths.
pub async fn reject_write(pool: &crate::Pool, table: &str, event: &str) {
    assert!(!table.is_empty() && table.bytes().all(|c| c.is_ascii_lowercase() || c == b'_'));
    assert!(matches!(event, "INSERT" | "UPDATE" | "DELETE"));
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
         FOR EACH ROW EXECUTE FUNCTION reject_test_write()"
    );
    #[cfg(feature = "sqlite")]
    let statement = format!(
        "CREATE TRIGGER reject_{table}_{event} BEFORE {event} ON {table}
         BEGIN SELECT RAISE(ABORT, 'injected write failure'); END"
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
