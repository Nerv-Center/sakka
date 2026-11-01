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
