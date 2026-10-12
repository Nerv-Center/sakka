//! Regression checks for dependency contracts exercised by the engine.
//! These cover listener thread bounds and pool wakeups, not cryptographic correctness.

#[cfg(all(feature = "serve", feature = "sqlite"))]
use std::future::{Future, poll_fn};
#[cfg(all(feature = "serve", feature = "sqlite"))]
use std::pin::Pin;
#[cfg(all(feature = "serve", feature = "sqlite"))]
use std::task::Poll;
#[cfg(all(feature = "serve", feature = "sqlite"))]
use std::time::Duration;

use event_listener::__private::StackSlot;
#[cfg(all(feature = "serve", feature = "sqlite"))]
use sqlx::sqlite::SqlitePoolOptions;

static_assertions::assert_not_impl_any!(StackSlot<'static, std::rc::Rc<()>>: Send, Sync);
static_assertions::assert_impl_all!(StackSlot<'static, ()>: Send, Sync);

#[cfg(all(feature = "serve", feature = "sqlite"))]
async fn assert_first_poll_pending<F: Future>(mut future: Pin<&mut F>) {
    poll_fn(|cx| {
        assert!(future.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
}

#[cfg(all(feature = "serve", feature = "sqlite"))]
#[tokio::test]
async fn cancelled_and_expired_pool_waiters_preserve_transaction_and_close_wakeup() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_millis(100))
        .test_before_acquire(false)
        .connect("sqlite::memory:")
        .await
        .expect("create single-connection pool");

    let mut transaction = pool.begin().await.expect("begin transaction");
    sqlx::query("CREATE TABLE dependency_regression (value INTEGER NOT NULL)")
        .execute(&mut *transaction)
        .await
        .expect("create table in transaction");
    sqlx::query("INSERT INTO dependency_regression (value) VALUES (7)")
        .execute(&mut *transaction)
        .await
        .expect("write within transaction");

    let mut cancelled = Box::pin(pool.acquire());
    assert_first_poll_pending(cancelled.as_mut()).await;
    drop(cancelled);

    let expired = pool
        .acquire()
        .await
        .expect_err("held connection must time out");
    assert!(matches!(expired, sqlx::Error::PoolTimedOut));

    let mut next_waiter = Box::pin(pool.acquire());
    assert_first_poll_pending(next_waiter.as_mut()).await;
    transaction.commit().await.expect("commit held transaction");

    let mut connection = tokio::time::timeout(Duration::from_secs(2), next_waiter)
        .await
        .expect("next waiter did not wake")
        .expect("next waiter could not acquire the connection");
    let (value,): (i64,) = sqlx::query_as("SELECT value FROM dependency_regression")
        .fetch_one(&mut *connection)
        .await
        .expect("read committed row");
    assert_eq!(value, 7);

    let mut blocked = Box::pin(pool.acquire());
    assert_first_poll_pending(blocked.as_mut()).await;
    let close = pool.close();
    assert!(pool.is_closed());
    let closed = tokio::time::timeout(Duration::from_secs(2), blocked)
        .await
        .expect("blocked waiter did not wake on pool close")
        .expect_err("closed pool must reject a blocked waiter");
    assert!(matches!(closed, sqlx::Error::PoolClosed));
    drop(connection);
    tokio::time::timeout(Duration::from_secs(2), close)
        .await
        .expect("pool close did not finish");
}
