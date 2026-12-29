//! Cost of a category delete's request and next batch: SQL statements, rows
//! returned and category-folder entries read under the project write gate.

use super::category_delete::{delete, seeded_with};
use super::support::{alone, send};
use crate::api::categories::BatchLimits;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tracing::Event;
use tracing::Subscriber;
use tracing::field::{Field, Visit};
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::prelude::*;

static SQL_STATEMENTS: AtomicU64 = AtomicU64::new(0);
static SQL_ROWS: AtomicU64 = AtomicU64::new(0);

struct CountSql;

struct Rows {
    value: u64,
}

impl Visit for Rows {
    fn record_u64(&mut self, field: &Field, value: u64) {
        if field.name() == "rows_returned" {
            self.value = value;
        }
    }

    fn record_debug(&mut self, _field: &Field, _value: &dyn std::fmt::Debug) {}
}

impl<S: Subscriber> Layer<S> for CountSql {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        if event.metadata().target() != "sqlx::query" {
            return;
        }
        SQL_STATEMENTS.fetch_add(1, Ordering::Relaxed);
        let mut rows = Rows { value: 0 };
        event.record(&mut rows);
        SQL_ROWS.fetch_add(rows.value, Ordering::Relaxed);
    }
}

#[derive(Debug)]
struct Cost {
    statements: u64,
    rows: u64,
    entries: u64,
    took: Duration,
}

fn reset() {
    SQL_STATEMENTS.store(0, Ordering::Relaxed);
    SQL_ROWS.store(0, Ordering::Relaxed);
    crate::api::categories::FOLDER_ENTRIES_READ.store(0, Ordering::Relaxed);
}

fn cost(started: Instant) -> Cost {
    Cost {
        statements: SQL_STATEMENTS.load(Ordering::Relaxed),
        rows: SQL_ROWS.load(Ordering::Relaxed),
        entries: crate::api::categories::FOLDER_ENTRIES_READ.load(Ordering::Relaxed),
        took: started.elapsed(),
    }
}

async fn measure(posts: usize, limits: BatchLimits) -> (Cost, Cost) {
    let instance = seeded_with(posts, 0).await;
    crate::api::categories::set_test_limits(&instance.state.project_dir, limits);

    reset();
    let started = Instant::now();
    let answer = send(&instance.app, delete(&instance)).await;
    let request = cost(started);
    assert_eq!(
        answer.status,
        axum::http::StatusCode::ACCEPTED,
        "{}",
        answer.start
    );

    reset();
    let started = Instant::now();
    assert!(
        crate::api::categories::run_once(&instance.state, sakka_content::dates::now_seconds())
            .await
            .unwrap()
    );
    let batch = cost(started);
    eprintln!(
        "{posts} posts: request {:?}, {} statements, {} rows, {} folder entries; next batch {:?}, {} statements, {} rows, {} folder entries",
        request.took,
        request.statements,
        request.rows,
        request.entries,
        batch.took,
        batch.statements,
        batch.rows,
        batch.entries,
    );
    (request, batch)
}

#[tokio::test]
async fn a_batch_does_the_same_work_at_60_and_240_posts() {
    if !alone(
        module_path!(),
        "a_batch_does_the_same_work_at_60_and_240_posts",
    ) {
        return;
    }
    let _ = tracing::subscriber::set_global_default(tracing_subscriber::registry().with(CountSql));
    let limits = BatchLimits {
        posts: 25,
        journal_bytes: BatchLimits::DEFAULT.journal_bytes,
        records: BatchLimits::DEFAULT.records,
        time: Duration::from_secs(3600),
    };
    let small = measure(60, limits).await;
    let large = measure(240, limits).await;
    assert!(
        large.0.statements <= small.0.statements + 20,
        "request statements grew from {} to {}",
        small.0.statements,
        large.0.statements
    );
    assert!(
        large.0.entries <= small.0.entries + 1,
        "request folder entries grew from {} to {}",
        small.0.entries,
        large.0.entries
    );
    assert!(
        large.1.statements <= small.1.statements + 20,
        "batch statements grew from {} to {}",
        small.1.statements,
        large.1.statements
    );
    assert!(
        large.1.rows <= small.1.rows + 20,
        "batch rows grew from {} to {}",
        small.1.rows,
        large.1.rows
    );
    assert!(
        large.1.entries <= small.1.entries + 1,
        "batch folder entries grew from {} to {}",
        small.1.entries,
        large.1.entries
    );
}

#[tokio::test]
#[ignore = "seeds 12,000 posts; run with --ignored"]
async fn a_delete_of_1_000_and_12_000_posts_reports_its_batch_times() {
    if !alone(
        module_path!(),
        "a_delete_of_1_000_and_12_000_posts_reports_its_batch_times",
    ) {
        return;
    }
    let _ = tracing::subscriber::set_global_default(tracing_subscriber::registry().with(CountSql));
    measure(1_000, BatchLimits::DEFAULT).await;
    measure(12_000, BatchLimits::DEFAULT).await;
}
