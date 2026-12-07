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
//! point recorded. The revocation's backend is a backend of the world that
//! the held request's backend blocks, in a transaction that was not open
//! when the watch opened.
//!
//! The watch records the world's open transactions when it opens, each as
//! its backend's process id and its start time, and later compares a
//! waiting transaction with them for equality only. It never orders start
//! times: the server's clock can be set back between two readings (a virtual
//! machine's time sync does), and a transaction that began after the watch
//! opened would then carry an earlier start time than the watch's own.
//!
//! `world_backends` lists the world's backends for the report of a
//! revocation that is still running at its deadline.

use sqlx::Connection;

pub(super) struct LockWatch {
    connection: sqlx::postgres::PgConnection,
    world: String,
    held: i32,
    /// The world's transactions that were open when the watch opened.
    open_before: Vec<Transaction>,
}

/// An open transaction of one of the world's backends: the backend's process
/// id and the transaction's start time as the watch's connection prints it.
/// A later transaction on the same backend has another start time. Only one
/// that a clock set back makes start at the very same microsecond would be
/// taken for the earlier one, and that run reports OTHER, not BLOCKED.
#[derive(Debug, PartialEq, Eq, sqlx::FromRow)]
struct Transaction {
    pid: i32,
    began: String,
}

impl LockWatch {
    /// Open the watch while the request is held and before the revocation
    /// is sent. `held` is the backend of the held request's write transaction.
    pub(super) async fn open(pool: &sakka_db::Pool, held: i32) -> Self {
        let (mut connection, world) = connect(pool, "lock-watch")
            .await
            .expect("lock watch connection");
        let open_before = sqlx::query_as(
            "SELECT pid, xact_start::text AS began FROM pg_stat_activity \
             WHERE application_name = $1 AND xact_start IS NOT NULL",
        )
        .bind(&world)
        .fetch_all(&mut connection)
        .await
        .expect("read the world's open transactions");
        Self {
            connection,
            world,
            held,
            open_before,
        }
    }

    /// True while a backend of the world waits on a lock the held request's
    /// backend holds, in a transaction that was not open when the watch
    /// opened.
    pub(super) async fn revocation_waits(&mut self) -> bool {
        let waiting: Vec<Transaction> = sqlx::query_as(
            "SELECT pid, xact_start::text AS began FROM pg_stat_activity \
             WHERE application_name = $1 \
               AND pid <> $2 \
               AND wait_event_type = 'Lock' \
               AND xact_start IS NOT NULL \
               AND $2 = ANY (pg_blocking_pids(pid))",
        )
        .bind(&self.world)
        .bind(self.held)
        .fetch_all(&mut self.connection)
        .await
        .expect("read lock waits");
        any_opened_since(&self.open_before, &waiting)
    }
}

/// Whether one of `waiting` is not among the transactions `open_before`.
fn any_opened_since(open_before: &[Transaction], waiting: &[Transaction]) -> bool {
    waiting
        .iter()
        .any(|transaction| !open_before.contains(transaction))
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

fn transaction(pid: i32, began: &str) -> Transaction {
    Transaction {
        pid,
        began: began.to_owned(),
    }
}

/// The clock was set back after the watch opened: the revocation's
/// transaction began later than the held one but carries an earlier start
/// time. It was not open when the watch opened, so it counts.
#[test]
fn a_transaction_with_an_earlier_start_time_counts_when_it_opened_later() {
    let held = transaction(19347, "2026-12-06 19:27:20.950000+01");
    let revocation = transaction(19334, "2026-12-06 19:27:20.900000+01");
    assert!(any_opened_since(&[held], &[revocation]));
}

#[test]
fn a_transaction_open_when_the_watch_opened_does_not_count() {
    let earlier = || transaction(19359, "2026-12-06 19:27:20.100000+01");
    assert!(!any_opened_since(&[earlier()], &[earlier()]));
}

/// The backend ended the transaction it had open when the watch opened and
/// began another.
#[test]
fn a_later_transaction_on_a_backend_that_had_one_open_counts() {
    let earlier = transaction(19359, "2026-12-06 19:27:20.100000+01");
    let later = transaction(19359, "2026-12-06 19:27:21.400000+01");
    assert!(any_opened_since(&[earlier], &[later]));
}

#[test]
fn no_waiting_transaction_does_not_count() {
    let earlier = transaction(19359, "2026-12-06 19:27:20.100000+01");
    assert!(!any_opened_since(&[earlier], &[]));
}
