//! PostgreSQL only: what `wait_for_revocation` reports for a revocation that
//! waits on a row lock, with the transactions opened directly instead of
//! through a held HTTP request.

use super::{RevocationWait, revocation_deadline, wait_for_revocation};
use sakka_db::users::Role;
use std::time::Duration;

/// How long every pool connection stays taken in the pool test. The
/// revocation reaches the row lock only after waiting this long.
const POOL_HELD: Duration = Duration::from_secs(12);
/// The limit for a wait that is expected to stay unexplained.
const UNEXPLAINED_LIMIT: Duration = Duration::from_secs(2);

/// A fixture schema with one user. Returns the pool and the user's id.
async fn pool_with_user(username: &str) -> (sakka_db::Pool, i64) {
    let pool = sakka_db::test_support::pool().await;
    let user = sakka_db::users::create(&pool, username, "unused-hash", Role::Admin)
        .await
        .unwrap();
    (pool, user)
}

/// Lock the user's row the way `lock_user` does.
async fn lock_user_row(connection: &mut sqlx::PgConnection, user: i64) {
    sqlx::query("UPDATE users SET id = id WHERE id = $1")
        .bind(user)
        .execute(connection)
        .await
        .unwrap();
}

async fn backend_pid(connection: &mut sqlx::PgConnection) -> i32 {
    sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(connection)
        .await
        .unwrap()
}

/// Change the user's role in a transaction of its own, as a role change does.
async fn change_role(pool: &sakka_db::Pool, user: i64) -> Result<String, String> {
    let mut tx = pool.begin().await.map_err(|error| error.to_string())?;
    sqlx::query("UPDATE users SET role = 'user' WHERE id = $1")
        .bind(user)
        .execute(&mut *tx)
        .await
        .map_err(|error| error.to_string())?;
    tx.commit().await.map_err(|error| error.to_string())?;
    Ok("role changed".to_owned())
}

#[tokio::test]
async fn a_lock_wait_is_seen_while_another_transaction_is_idle() {
    let (pool, user) = pool_with_user("lock-wait-idle").await;
    let project = tempfile::tempdir().unwrap();
    let mut held = pool.begin().await.unwrap();
    lock_user_row(&mut held, user).await;
    let held_backend = backend_pid(&mut held).await;
    let mut idle = pool.begin().await.unwrap();
    sqlx::query("SELECT 1").execute(&mut *idle).await.unwrap();

    let revocation = change_role(&pool, user);
    tokio::pin!(revocation);
    let wait = wait_for_revocation(
        project.path(),
        &pool,
        revocation.as_mut(),
        Some(held_backend),
        revocation_deadline(tokio::time::Instant::now()),
    )
    .await;
    assert!(matches!(wait, RevocationWait::TransactionLock), "{wait:?}");

    idle.rollback().await.unwrap();
    held.rollback().await.unwrap();
    assert_eq!(revocation.await, Ok("role changed".to_owned()));
}

#[tokio::test]
async fn a_lock_wait_is_seen_after_the_revocation_waits_for_a_pool_connection() {
    let (pool, user) = pool_with_user("lock-wait-pool").await;
    let project = tempfile::tempdir().unwrap();
    let mut held = pool.begin().await.unwrap();
    lock_user_row(&mut held, user).await;
    let held_backend = backend_pid(&mut held).await;
    let max = pool.options().get_max_connections();
    let mut busy = Vec::new();
    for _ in 1..max {
        busy.push(pool.acquire().await.unwrap());
    }
    assert_eq!(pool.size(), max);
    assert_eq!(pool.num_idle(), 0);
    tokio::spawn(async move {
        tokio::time::sleep(POOL_HELD).await;
        drop(busy);
    });

    let revocation = change_role(&pool, user);
    tokio::pin!(revocation);
    let wait = wait_for_revocation(
        project.path(),
        &pool,
        revocation.as_mut(),
        Some(held_backend),
        revocation_deadline(tokio::time::Instant::now()),
    )
    .await;
    assert!(matches!(wait, RevocationWait::TransactionLock), "{wait:?}");

    held.rollback().await.unwrap();
    assert_eq!(revocation.await, Ok("role changed".to_owned()));
}

#[tokio::test]
async fn a_lock_another_backend_holds_stays_unexplained() {
    let (pool, user) = pool_with_user("lock-wait-other").await;
    let project = tempfile::tempdir().unwrap();
    let mut held = pool.begin().await.unwrap();
    let held_backend = backend_pid(&mut held).await;
    let mut other = pool.begin().await.unwrap();
    lock_user_row(&mut other, user).await;

    let revocation = change_role(&pool, user);
    tokio::pin!(revocation);
    let wait = wait_for_revocation(
        project.path(),
        &pool,
        revocation.as_mut(),
        Some(held_backend),
        tokio::time::Instant::now() + UNEXPLAINED_LIMIT,
    )
    .await;
    assert!(matches!(wait, RevocationWait::Stuck(_)), "{wait:?}");

    other.rollback().await.unwrap();
    held.rollback().await.unwrap();
    assert_eq!(revocation.await, Ok("role changed".to_owned()));
}

/// A transaction that was already open when the watch opened and only later
/// waits on the held request's lock, such as one a background task opened,
/// is not the revocation's.
#[tokio::test]
async fn a_lock_wait_in_a_transaction_open_before_the_watch_stays_unexplained() {
    let (pool, user) = pool_with_user("lock-wait-earlier").await;
    let project = tempfile::tempdir().unwrap();
    let mut held = pool.begin().await.unwrap();
    lock_user_row(&mut held, user).await;
    let held_backend = backend_pid(&mut held).await;
    let mut earlier = pool.begin().await.unwrap();
    sqlx::query("SELECT 1")
        .execute(&mut *earlier)
        .await
        .unwrap();

    let revocation = async move {
        lock_user_row(&mut earlier, user).await;
        earlier
            .rollback()
            .await
            .map_err(|error| error.to_string())?;
        Ok("row locked".to_owned())
    };
    tokio::pin!(revocation);
    let wait = wait_for_revocation(
        project.path(),
        &pool,
        revocation.as_mut(),
        Some(held_backend),
        tokio::time::Instant::now() + UNEXPLAINED_LIMIT,
    )
    .await;
    assert!(matches!(wait, RevocationWait::Stuck(_)), "{wait:?}");

    held.rollback().await.unwrap();
    assert_eq!(revocation.await, Ok("row locked".to_owned()));
}
