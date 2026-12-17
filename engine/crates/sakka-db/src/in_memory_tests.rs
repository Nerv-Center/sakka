//! One-connection in-memory pools keep their database for as long as the
//! pool lives.

use crate::{in_memory_pool_options, open_in_memory};
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

/// A request dropped while the pool hands it the connection, as a route
/// timeout or a client disconnect drops it, leaves the database in place.
#[tokio::test]
async fn an_in_memory_database_survives_a_dropped_acquire() {
    let pool = open_in_memory().await.unwrap();
    sqlx::query("CREATE TABLE kept (id INTEGER)")
        .execute(&pool)
        .await
        .unwrap();
    for _ in 0..100 {
        let mut acquire = pin!(pool.acquire());
        if let Poll::Ready(connection) = acquire
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            drop(connection.unwrap());
        }
        // Lets the pool finish returning or closing the connection.
        tokio::task::yield_now().await;
    }
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM kept")
        .fetch_one(&pool)
        .await
        .expect("the table created before the dropped acquires");
    assert_eq!(rows, 0);
}

/// sqlx closes an idle connection after a timeout and any connection after
/// a lifetime limit; neither may happen to an in-memory database.
#[test]
fn an_in_memory_pool_never_replaces_its_connection() {
    let options = in_memory_pool_options();
    assert_eq!(options.get_max_connections(), 1);
    assert!(!options.get_test_before_acquire());
    assert_eq!(options.get_idle_timeout(), None);
    assert_eq!(options.get_max_lifetime(), None);
}
