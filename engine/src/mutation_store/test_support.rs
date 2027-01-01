//! Test helpers for the mutation store: a child test process that reopens the
//! parent's database, interrupted writes, and real deferred-constraint
//! rejection at commit for filesystem receipt tests.

use std::path::Path;
use std::process::Stdio;

#[cfg(feature = "postgres")]
pub(crate) const CHILD_DATABASE: &str = "SAKKA_TEST_MUTATION_CHILD_DATABASE";
#[cfg(feature = "postgres")]
pub(crate) const CHILD_SCHEMA: &str = "SAKKA_TEST_MUTATION_CHILD_SCHEMA";

pub(crate) async fn child_test_command(
    test: &str,
    _pool: &sakka_db::Pool,
) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", test, "--nocapture"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(feature = "postgres")]
    {
        let (database, schema): (String, String) =
            sqlx::query_as("SELECT current_database(), current_schema()")
                .fetch_one(_pool)
                .await
                .unwrap();
        command
            .env(CHILD_DATABASE, database)
            .env(CHILD_SCHEMA, schema);
    }
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    command
}

pub(crate) async fn child_pool(project: &Path) -> sakka_db::Pool {
    #[cfg(feature = "sqlite")]
    {
        sakka_db::init(project).await.unwrap()
    }
    #[cfg(feature = "postgres")]
    {
        let _ = project;
        let database = std::env::var(CHILD_DATABASE).unwrap();
        let schema = std::env::var(CHILD_SCHEMA).unwrap();
        let identifier = |name: &str| name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        // The parent's fixture is a database of its own or a schema in the
        // shared test database.
        assert!(
            identifier(&database)
                && identifier(&schema)
                && (database.starts_with("owned_test_") || schema.starts_with("owned_test_"))
        );
        let options = std::env::var("SAKKA_TEST_DATABASE_URL")
            .unwrap()
            .parse::<sqlx::postgres::PgConnectOptions>()
            .unwrap()
            .database(&database)
            .options([("search_path", schema.as_str())]);
        sqlx::postgres::PgPoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await
            .unwrap()
    }
}

pub(crate) fn pending_journals(project: &Path) -> usize {
    crate::mutation_store::journal::pending(project)
        .unwrap()
        .len()
}

pub(crate) fn leave_pending_settings(project: &Path, settings: &[u8]) {
    leave_pending_write(project, "sakka.toml", settings);
}

/// Changes the file `name` in `project` as a process does that ends before it commits.
pub(crate) fn leave_pending_write(project: &Path, name: &str, bytes: &[u8]) {
    let id = uuid::Uuid::new_v4().to_string();
    let mut journal = super::journal::Journal::create(project, &id).unwrap();
    journal.write(Path::new(name), bytes).unwrap();
}

pub(crate) async fn fail_file_commits(pool: &sakka_db::Pool) {
    sqlx::query("CREATE TABLE fs_http_parent (id BIGINT PRIMARY KEY)")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("CREATE TABLE fs_http_child (id BIGINT REFERENCES fs_http_parent(id) DEFERRABLE INITIALLY DEFERRED)")
        .execute(pool).await.unwrap();
    #[cfg(feature = "sqlite")]
    sqlx::query(
        "CREATE TRIGGER fs_http_commit_failure AFTER INSERT ON filesystem_mutation_outcomes
        WHEN NEW.outcome = 'committed' BEGIN INSERT INTO fs_http_child VALUES (999); END",
    )
    .execute(pool)
    .await
    .unwrap();
    #[cfg(feature = "postgres")]
    {
        sqlx::query("CREATE FUNCTION fs_http_fail() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN IF NEW.outcome = 'committed' THEN INSERT INTO fs_http_child VALUES (999); END IF; RETURN NEW; END $$")
            .execute(pool).await.unwrap();
        sqlx::query(
            "CREATE TRIGGER fs_http_commit_failure AFTER INSERT ON filesystem_mutation_outcomes
            FOR EACH ROW EXECUTE FUNCTION fs_http_fail()",
        )
        .execute(pool)
        .await
        .unwrap();
    }
}
