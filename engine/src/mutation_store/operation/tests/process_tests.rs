//! Exit without Rust destructors across commit boundaries, then recover from
//! another process/connection. Only these test-owned children are terminated.

use super::*;
use crate::mutation_store::recovery;
use std::io::Write;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader};

const DIRECTORY: &str = "SAKKA_TEST_MUTATION_CHILD_DIR";
const PHASE: &str = "SAKKA_TEST_MUTATION_CHILD_PHASE";
#[cfg(feature = "postgres")]
const DATABASE: &str = "SAKKA_TEST_MUTATION_CHILD_DATABASE";
#[cfg(feature = "postgres")]
const SCHEMA: &str = "SAKKA_TEST_MUTATION_CHILD_SCHEMA";

async fn child_command(project: &Path, _pool: &Pool, phase: &str) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "mutation_store::operation::tests::process_tests::process_child",
            "--nocapture",
        ])
        .env(DIRECTORY, project)
        .env(PHASE, phase)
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
        command.env(DATABASE, database).env(SCHEMA, schema);
    }
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    command
}

async fn existing_pool(project: &Path) -> Pool {
    #[cfg(feature = "sqlite")]
    {
        sakka_db::init(project).await.unwrap()
    }
    #[cfg(feature = "postgres")]
    {
        let _ = project;
        let database = std::env::var(DATABASE).unwrap();
        let schema = std::env::var(SCHEMA).unwrap();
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

#[tokio::test]
async fn process_exit_before_and_after_commit_recovers_from_sql_receipts() {
    for phase in ["enlisted", "applied", "committed"] {
        let (tmp, pool) = fixture().await;
        let mut child = child_command(tmp.path(), &pool, phase)
            .await
            .spawn()
            .unwrap();
        let status = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, child.wait())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(status.code(), Some(91), "child did not reach {phase}");
        let source = tmp.path().join("source.typ");
        assert_eq!(
            std::fs::read(&source).unwrap(),
            if phase == "enlisted" {
                b"before".as_slice()
            } else {
                b"after".as_slice()
            }
        );
        let expected = if phase == "committed" {
            "after"
        } else {
            "before"
        };
        assert_eq!(value(&pool).await, expected);
        assert_eq!(journal::pending(tmp.path()).unwrap().len(), 1);
        recovery::recover(tmp.path(), &pool).await.unwrap();
        assert_eq!(std::fs::read(&source).unwrap(), expected.as_bytes());
        assert_eq!(value(&pool).await, expected);
        assert!(journal::pending(tmp.path()).unwrap().is_empty());
    }
}

#[tokio::test]
async fn unavailable_database_retains_ownership_until_process_restart() {
    let (tmp, pool) = fixture().await;
    let mut child = child_command(tmp.path(), &pool, "pool-closed")
        .await
        .spawn()
        .unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while let Some(line) = output.next_line().await.unwrap() {
            if line == "pool-closed" {
                return;
            }
        }
        panic!("child stopped before its database became unavailable");
    })
    .await
    .unwrap();
    let mut owner = Box::pin(gate::exclusive(tmp.path()));
    let early = tokio::time::timeout(Duration::from_millis(200), &mut owner).await;
    // This is the exact child just spawned by this fixture, never a service or
    // another test's producer. Process death releases its OS lease, not its log.
    child.kill().await.unwrap();
    child.wait().await.unwrap();
    assert!(
        early.is_err(),
        "unknown SQL outcome released independent ownership"
    );
    drop(
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, owner)
            .await
            .unwrap()
            .unwrap(),
    );
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"after"
    );
    assert_eq!(value(&pool).await, "before");
    recovery::recover(tmp.path(), &pool).await.unwrap();
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"before"
    );
    assert_eq!(value(&pool).await, "before");
    assert!(journal::pending(tmp.path()).unwrap().is_empty());
}

#[tokio::test]
async fn process_child() {
    let Some(project) = std::env::var_os(DIRECTORY).map(PathBuf::from) else {
        return;
    };
    let phase = std::env::var(PHASE).unwrap();
    let pool = existing_pool(&project).await;
    let db = pool.clone();
    run(project, pool, move |operation| async move {
        let mut tx = begin(&db, &operation).await;
        if phase == "enlisted" {
            std::process::exit(91);
        }
        operation.write(Path::new("source.typ"), b"after").await?;
        sqlx::query("UPDATE fs_mutation_proof SET value='after' WHERE id=1")
            .execute(&mut *tx)
            .await?;
        match phase.as_str() {
            "applied" => std::process::exit(91),
            "committed" => {
                tx.commit().await?;
                std::process::exit(91);
            }
            "pool-closed" => {
                tx.rollback().await?;
                db.close().await;
                println!("pool-closed");
                std::io::stdout().flush().unwrap();
                operation
                    .finish(Err::<(), _>(std::io::Error::new(
                        std::io::ErrorKind::ConnectionReset,
                        "synthetic unavailable commit acknowledgment",
                    )))
                    .await
            }
            _ => panic!("unexpected test child phase"),
        }
    })
    .await
    .unwrap();
}
