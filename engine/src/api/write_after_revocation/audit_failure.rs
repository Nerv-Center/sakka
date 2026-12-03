//! Audit insert failure through the real router and database.
//!
//! For every fixture whose control run adds a row to `audit_log`, the same
//! request runs again in a restored world where every `audit_log` insert
//! fails, and the run is classified:
//!
//! - `ATOMIC`: a non-2xx answer and no change in the snapshot. The audit row
//!   shares the change's transaction, so neither commits.
//! - `LOUD`: a non-2xx answer while the change stands. Only routes whose
//!   change is a file or git write, which no database transaction can undo,
//!   may answer this way; they are listed in [`LOUD_BY_DESIGN`].
//! - `SILENT`: a 2xx answer. The change stands without the row that
//!   describes it.
//!
//! `SILENT` fails the test, and so does a `LOUD` route not in
//! `LOUD_BY_DESIGN` or a listed route that is no longer `LOUD`.

use super::fixtures::{self, Fixture};
use super::harness::{PreparedWorlds, build_request, run_world, send};
use super::revocation::{Preparation, credentials};
use super::snapshot::Snapshot;
use super::world::World;
use std::sync::Arc;
use std::time::Duration;

/// Fixtures classified at the same time.
const CONCURRENT_FIXTURES: usize = 4;

/// Longest wait, after a control response, for an audit row the request
/// writes. A row written after the response still counts.
const AUDIT_ROW_WAIT: Duration = Duration::from_secs(2);
const AUDIT_ROW_POLL: Duration = Duration::from_millis(20);

/// Routes that answer non-2xx with their change in place when the audit
/// insert fails, as `(method, route, why)`. The change is a file or git
/// write the request has finished before it writes the audit row.
const LOUD_BY_DESIGN: &[(&str, &str, &str)] = &[
    (
        "POST",
        "/git/sync",
        "the push has reached the remote before the row is written",
    ),
    (
        "POST",
        "/media",
        "the bytes are stored before the metadata transaction; the claim stays for recovery",
    ),
    (
        "DELETE",
        "/media/{*filename}",
        "the bytes are deleted before the metadata transaction; the claim stays for recovery",
    ),
    (
        "POST",
        "/admin/media/bulk-delete",
        "each file's bytes are deleted before its metadata transaction; the claim stays for recovery",
    ),
    (
        "POST",
        "/admin/media/move",
        "the bytes are renamed before the metadata transaction; the claim stays for recovery",
    ),
    (
        "POST",
        "/admin/media/migrate",
        "files are copied and commit one by one; one row describes the whole batch",
    ),
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Class {
    /// The control run wrote no audit row.
    NoAudit,
    Atomic,
    Loud,
    Silent,
    /// The control run did not answer 2xx.
    Broken(String),
}

impl Class {
    fn name(&self) -> &'static str {
        match self {
            Class::NoAudit => "NO-AUDIT",
            Class::Atomic => "ATOMIC",
            Class::Loud => "LOUD",
            Class::Silent => "SILENT",
            Class::Broken(_) => "BROKEN",
        }
    }
}

struct Row {
    method: String,
    route: &'static str,
    /// Audit actions the control run wrote.
    actions: Vec<String>,
    class: Class,
    /// Status of the run with failing audit inserts.
    status: String,
    /// Snapshot changes of the run with failing audit inserts.
    changes: String,
}

/// Every audit row, as `(id, action)`.
async fn audit_rows(world: &World) -> Vec<(i64, String)> {
    sqlx::query_as::<_, (i64, String)>("SELECT id, action FROM audit_log ORDER BY id")
        .fetch_all(&world.state.pool)
        .await
        .expect("read audit_log")
}

/// The actions of audit rows added after `before`, waiting up to
/// `AUDIT_ROW_WAIT` for the first.
async fn added_actions(world: &World, before: &[(i64, String)]) -> Vec<String> {
    let last = before.last().map_or(0, |(id, _)| *id);
    let deadline = tokio::time::Instant::now() + AUDIT_ROW_WAIT;
    loop {
        let added: Vec<String> = audit_rows(world)
            .await
            .into_iter()
            .filter(|(id, _)| *id > last)
            .map(|(_, action)| action)
            .collect();
        if !added.is_empty() || tokio::time::Instant::now() >= deadline {
            return added;
        }
        tokio::time::sleep(AUDIT_ROW_POLL).await;
    }
}

async fn classify(fixture: Arc<Fixture>) -> Row {
    let mut prepared = PreparedWorlds::new(&fixture);
    let run = prepared.get(Preparation::Seeded).await;
    let credential = credentials(fixture.actor)[0];
    let mut row = Row {
        method: fixture.method.to_string(),
        route: fixture.route,
        actions: Vec::new(),
        class: Class::NoAudit,
        status: "-".into(),
        changes: "-".into(),
    };

    let world = run_world(&fixture, &prepared.worlds, run).await;
    let before = audit_rows(&world).await;
    let request = build_request(&fixture, &world, credential, (fixture.request)(&world));
    let (status, body) = send(&world, request).await;
    if !status.is_success() {
        row.class = Class::Broken(format!("control returned {status}: {body}"));
        prepared.worlds.release().await;
        return row;
    }
    row.actions = added_actions(&world, &before).await;
    if row.actions.is_empty() {
        prepared.worlds.release().await;
        return row;
    }

    let world = run_world(&fixture, &prepared.worlds, run).await;
    sakka_db::test_support::reject_write(&world.state.pool, "audit_log", "INSERT").await;
    let request = build_request(&fixture, &world, credential, (fixture.request)(&world));
    let before = Snapshot::take(&world.state).await;
    let (status, body) = send(&world, request).await;
    let after = Snapshot::take(&world.state).await;
    sakka_db::test_support::allow_write(&world.state.pool, "audit_log", "INSERT").await;
    let changes = before.diff(&after);
    row.status = status.as_u16().to_string();
    row.class = if status.is_success() {
        Class::Silent
    } else if changes.is_empty() {
        Class::Atomic
    } else {
        Class::Loud
    };
    row.changes = if row.class == Class::Atomic {
        changes.to_string()
    } else {
        let mut body = body;
        body.truncate(120);
        format!("{changes}; body: {body}")
    };
    prepared.worlds.release().await;
    row
}

/// Every fixture, classified with `CONCURRENT_FIXTURES` at a time, in
/// fixture order.
async fn classify_all() -> Vec<Row> {
    let fixtures: Vec<Arc<Fixture>> = fixtures::all().into_iter().map(Arc::new).collect();
    let limit = Arc::new(tokio::sync::Semaphore::new(CONCURRENT_FIXTURES));
    let mut tasks = tokio::task::JoinSet::new();
    for (index, fixture) in fixtures.into_iter().enumerate() {
        let limit = limit.clone();
        tasks.spawn(async move {
            let _permit = limit.acquire_owned().await.expect("semaphore");
            (index, classify(fixture).await)
        });
    }
    let mut rows = Vec::new();
    while let Some(done) = tasks.join_next().await {
        rows.push(done.expect("fixture task"));
    }
    rows.sort_by_key(|(index, _)| *index);
    rows.into_iter().map(|(_, row)| row).collect()
}

/// Failures in `rows`: every `SILENT` or broken run, every `LOUD` route not
/// in `loud_by_design`, and every listed route that is not `LOUD`.
fn failures(rows: &[Row], loud_by_design: &[(&str, &str, &str)]) -> Vec<String> {
    let listed = |row: &Row| {
        loud_by_design
            .iter()
            .any(|(method, route, _)| *method == row.method && *route == row.route)
    };
    let mut failed = Vec::new();
    for row in rows {
        match &row.class {
            Class::Silent => failed.push(format!(
                "{} {}: SILENT, answered {} with audit inserts failing",
                row.method, row.route, row.status
            )),
            Class::Broken(reason) => {
                failed.push(format!("{} {}: {reason}", row.method, row.route));
            }
            Class::Loud if !listed(row) => failed.push(format!(
                "{} {}: LOUD on a route not listed as a file or git write",
                row.method, row.route
            )),
            Class::Atomic | Class::NoAudit if listed(row) => failed.push(format!(
                "{} {}: listed as LOUD by design but {}",
                row.method,
                row.route,
                row.class.name()
            )),
            _ => {}
        }
    }
    failed
}

fn render(rows: &[Row]) -> String {
    let mut table = String::new();
    for row in rows {
        table.push_str(&format!(
            "{} {} | {} | {} | {} | {}\n",
            row.method,
            row.route,
            if row.actions.is_empty() {
                "-".to_owned()
            } else {
                row.actions.join(",")
            },
            row.class.name(),
            row.status,
            row.changes
        ));
    }
    table
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_audit_insert_never_answers_success() {
    let rows = classify_all().await;
    let table = render(&rows);
    println!("{table}");
    let failed = failures(&rows, LOUD_BY_DESIGN);
    assert!(
        failed.is_empty(),
        "audit insert failure:\n{}\n\n{table}",
        failed.join("\n")
    );
}
