//! PostgreSQL only: whether a revocation waits on a lock the held request's
//! write transaction holds.
//!
//! Every connection of a world's pool carries the world's schema name as its
//! `application_name`, so the queries see only that world's backends while
//! other tests use the same database. The watch has its own connection under
//! another name, so it takes no connection from the world's pool and never
//! counts itself.
//!
//! The held request's backend is the one the `write_authority::held` check
//! point recorded. The revocation's backend is a backend of the world whose
//! transaction began after the watch opened and that the held request's
//! backend blocks.

use sqlx::Connection;

pub(super) struct LockWatch {
    connection: sqlx::postgres::PgConnection,
    world: String,
    held: i32,
    since: String,
}

impl LockWatch {
    /// Open the watch while the request is held and before the revocation
    /// is sent. `held` is the backend of the held request's write transaction.
    pub(super) async fn open(pool: &sakka_db::Pool, held: i32) -> Self {
        let options = pool.connect_options();
        let world = options
            .get_application_name()
            .expect("test pools name their schema")
            .to_owned();
        let watch_options = (*options)
            .clone()
            .application_name(&format!("{world}-lock-watch"));
        let mut connection = sqlx::postgres::PgConnection::connect_with(&watch_options)
            .await
            .expect("lock watch connection");
        let since: String = sqlx::query_scalar("SELECT clock_timestamp()::text")
            .fetch_one(&mut connection)
            .await
            .expect("read the lock watch's start time");
        Self {
            connection,
            world,
            held,
            since,
        }
    }

    /// True while a backend of the world whose transaction began after the
    /// watch opened waits on a lock the held request's backend holds.
    pub(super) async fn revocation_waits(&mut self) -> bool {
        sqlx::query_scalar(
            "SELECT EXISTS (\
                 SELECT 1 FROM pg_stat_activity \
                 WHERE application_name = $1 \
                   AND pid <> $2 \
                   AND wait_event_type = 'Lock' \
                   AND xact_start >= $3::timestamptz \
                   AND $2 = ANY (pg_blocking_pids(pid)))",
        )
        .bind(&self.world)
        .bind(self.held)
        .bind(&self.since)
        .fetch_one(&mut self.connection)
        .await
        .expect("read lock waits")
    }
}
