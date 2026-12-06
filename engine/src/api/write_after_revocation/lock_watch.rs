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
//!
//! `world_backends` lists the world's backends for the report of a
//! revocation that is still running at its deadline.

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
        let (mut connection, world) = connect(pool, "lock-watch")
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

/// A connection to the world's database outside its pool, named after the
/// world with `suffix` so the world's own queries never count it. Returns
/// the world's name with it.
async fn connect(
    pool: &sakka_db::Pool,
    suffix: &str,
) -> Result<(sqlx::postgres::PgConnection, String), sqlx::Error> {
    let options = pool.connect_options();
    let world = options
        .get_application_name()
        .expect("test pools name their schema")
        .to_owned();
    let own = (*options)
        .clone()
        .application_name(&format!("{world}-{suffix}"));
    let connection = sqlx::postgres::PgConnection::connect_with(&own).await?;
    Ok((connection, world))
}

/// Every backend of the world's pool: process id, state, wait event, the
/// processes blocking it and the start of its statement. `held` is marked.
pub(super) async fn world_backends(pool: &sakka_db::Pool, held: Option<i32>) -> Vec<String> {
    type Row = (
        i32,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        Option<String>,
    );
    let rows: Result<Vec<Row>, sqlx::Error> = async {
        let (mut connection, world) = connect(pool, "backends").await?;
        sqlx::query_as(
            r"SELECT pid, state, wait_event_type, wait_event,
                    pg_blocking_pids(pid)::text,
                    left(regexp_replace(query, '\s+', ' ', 'g'), 80)
             FROM pg_stat_activity WHERE application_name = $1 ORDER BY pid",
        )
        .bind(&world)
        .fetch_all(&mut connection)
        .await
    }
    .await;
    match rows {
        Ok(rows) => rows
            .into_iter()
            .map(|(pid, state, wait_type, wait_event, blocking, query)| {
                let marker = if Some(pid) == held { " (held)" } else { "" };
                format!(
                    "{pid}{marker} {} wait {}/{} blocked by {blocking} query {:?}",
                    state.as_deref().unwrap_or("-"),
                    wait_type.as_deref().unwrap_or("-"),
                    wait_event.as_deref().unwrap_or("-"),
                    query.as_deref().unwrap_or(""),
                )
            })
            .collect(),
        Err(error) => vec![format!("backends not read: {error}")],
    }
}
