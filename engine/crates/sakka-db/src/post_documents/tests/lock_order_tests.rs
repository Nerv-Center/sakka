//! PostgreSQL row lock order for managed writes: publication queue, user, space, post.
//! SQLite writes begin immediate and hold no row locks, so these tests need PostgreSQL.
use super::write_paths::*;
use super::*;
use std::time::Duration;

const LOCK_NOT_AVAILABLE: &str = "55P03";

/// A transaction holding the `news` row, which a writer's grant read waits for.
struct SpaceHolder {
    tx: sqlx::Transaction<'static, crate::Db>,
    pid: i32,
}

async fn hold_news(p: &crate::Pool) -> SpaceHolder {
    let mut tx = p.begin().await.unwrap();
    let pid = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    crate::grant_authority::lock_space(&mut tx, "news")
        .await
        .unwrap()
        .unwrap();
    SpaceHolder { tx, pid }
}

/// Wait until a transaction on this test's pool is blocked by `holder`.
async fn wait_until_blocked_by(p: &crate::Pool, holder: i32) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let blocked: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE application_name=current_setting('application_name') AND $1=ANY(pg_blocking_pids(pid)))")
                .bind(holder)
                .fetch_one(p)
                .await
                .unwrap();
            if blocked {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("The writer never waited for the holder's row lock");
}

/// Whether a row exists and another transaction holds it, from a `FOR UPDATE NOWAIT` read.
fn row_was_locked(probe: Result<Option<sqlx::postgres::PgRow>, sqlx::Error>) -> bool {
    match probe {
        Ok(row) => {
            assert!(row.is_some(), "The probed row does not exist");
            false
        }
        Err(error) => {
            assert_eq!(error_code(&error).as_deref(), Some(LOCK_NOT_AVAILABLE));
            true
        }
    }
}

fn error_code(error: &sqlx::Error) -> Option<String> {
    error
        .as_database_error()
        .and_then(|e| e.code())
        .map(|code| code.into_owned())
}

async fn user_is_locked(p: &crate::Pool, user: i64) -> bool {
    let mut tx = p.begin().await.unwrap();
    let probe = sqlx::query("SELECT id FROM users WHERE id=$1 FOR UPDATE NOWAIT")
        .bind(user)
        .fetch_optional(&mut *tx)
        .await;
    tx.rollback().await.unwrap();
    row_was_locked(probe)
}

async fn permission_is_locked(p: &crate::Pool, user: i64) -> bool {
    let mut tx = p.begin().await.unwrap();
    let probe = sqlx::query(
        "SELECT role FROM space_permissions WHERE user_id=$1 AND space_slug='news' FOR UPDATE NOWAIT",
    )
    .bind(user)
    .fetch_optional(&mut *tx)
    .await;
    tx.rollback().await.unwrap();
    row_was_locked(probe)
}

fn spawn_write(
    p: &crate::Pool,
    owner: &crate::test_support::TestWriter,
    write: ManagedWrite,
    target: &Target,
) -> tokio::task::JoinHandle<Result<(), DocumentError>> {
    let (p, owner, target) = (p.clone(), owner.clone(), target.clone());
    tokio::spawn(async move { run(&p, owner.grant(), write, &target).await })
}

/// `permissions::set_authorized` locks the space and then writes the permission row,
/// so the grant read must not hold the permission row while it waits for the space.
#[tokio::test]
async fn space_grant_locks_the_space_before_the_permission() {
    let (p, owner) = fixture().await;
    let holder = hold_news(&p).await;
    let (read_pool, user) = (p.clone(), owner.user_id);
    let running = tokio::spawn(async move {
        let mut tx = read_pool.begin().await.unwrap();
        crate::grant_authority::space_grant(&mut tx, user, "news")
            .await
            .is_ok()
    });
    wait_until_blocked_by(&p, holder.pid).await;
    assert!(user_is_locked(&p, user).await);
    let locked_permission_first = permission_is_locked(&p, user).await;
    holder.tx.rollback().await.unwrap();
    assert!(running.await.unwrap());
    assert!(!locked_permission_first);
    cleanup(p).await;
}

/// The same statements in the same order as `permissions::set_authorized`, paused
/// between them. The save then answers from the grant the role change committed.
#[tokio::test]
async fn role_change_during_a_save_does_not_deadlock_and_the_save_sees_it() {
    let (p, owner) = admin_owner().await;
    let target = prepare(&p, &owner, ManagedWrite::Save, "role-change").await;
    let mut change = hold_news(&p).await;
    let running = spawn_write(&p, &owner, ManagedWrite::Save, &target);
    wait_until_blocked_by(&p, change.pid).await;
    crate::permissions::set_in(&mut change.tx, owner.user_id, "news", "reader")
        .await
        .unwrap();
    change.tx.commit().await.unwrap();
    let result = running.await.unwrap();
    assert!(matches!(result, Err(DocumentError::Denied)), "{result:?}");
    cleanup(p).await;
}

/// Deleting a space writes its permission rows, and a grant read locks the space
/// first, so the delete must too.
#[tokio::test]
async fn deleting_a_space_locks_it_before_its_permissions() {
    let (p, owner) = fixture().await;
    let holder = hold_news(&p).await;
    let delete_pool = p.clone();
    let running = tokio::spawn(async move { crate::spaces::delete(&delete_pool, "news").await });
    wait_until_blocked_by(&p, holder.pid).await;
    let locked_permission_first = permission_is_locked(&p, owner.user_id).await;
    holder.tx.rollback().await.unwrap();
    running.await.unwrap().unwrap();
    assert!(!locked_permission_first);
    cleanup(p).await;
}
