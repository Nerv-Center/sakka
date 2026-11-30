//! PostgreSQL only: whether a revocation waits on a lock the held request's
//! write transaction holds.
//!
//! Every connection of a world's pool carries the world's schema name as its
//! `application_name`, so the queries see only that world's backends while
//! other tests use the same database. The watch has its own connection under
//! another name, so it takes no connection from the world's pool and never
//! counts itself.
//!
//! The held request's backend is the world's only backend idle inside a
//! transaction when the watch opens, before the revocation is sent. The
//! revocation's backend is a backend of the world whose transaction began
//! after that moment and that the held request's backend blocks.

use sqlx::Connection;

pub(super) struct LockWatch {
    connection: sqlx::postgres::PgConnection,
    world: String,
    held: i32,
    since: String,
}

impl LockWatch {
    /// Open the watch while the request is held and before the revocation
    /// is sent. `None` when the world does not have exactly one backend idle
    /// inside a transaction, so the held request's backend is unknown.
    pub(super) async fn open(pool: &sakka_db::Pool) -> Option<Self> {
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
        let held: Vec<(i32, String)> = sqlx::query_as(
            "SELECT pid, clock_timestamp()::text FROM pg_stat_activity \
             WHERE application_name = $1 AND state = 'idle in transaction'",
        )
        .bind(&world)
        .fetch_all(&mut connection)
        .await
        .expect("find the held request's backend");
        let [(held, since)] = <[(i32, String); 1]>::try_from(held).ok()?;
        Some(Self {
            connection,
            world,
            held,
            since,
        })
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
