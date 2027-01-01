use crate::logs::encode::EncodeCountRow;
use crate::logs::{AT_PER_SECOND, LogFilter, LogOrder, LogPage, LogReader, LogSeverity, RowKey};
use crate::test_support::{logs::encode_job, pool};

const T: i64 = 1_798_300_000;
const FILTER: LogFilter<'static> = LogFilter {
    until_ms: (T + 10) * 1_000,
    audit_max_id: 0,
    since_ms: Some((T + 10 - 86_400) * 1_000),
    severities: &[],
    search: None,
};

fn page(filter: LogFilter<'_>) -> LogPage<'_> {
    LogPage {
        filter,
        after: None,
        order: LogOrder::Desc,
        limit: 50,
    }
}

async fn ids(reader: &mut LogReader, severities: &[LogSeverity], search: Option<&str>) -> Vec<i64> {
    let filter = LogFilter {
        severities,
        search,
        ..FILTER
    };
    reader
        .encode_batch(&page(filter))
        .await
        .unwrap()
        .into_iter()
        .map(|entry| entry.row.id)
        .collect()
}

#[tokio::test]
async fn encode_batches_list_terminal_jobs_at_their_end_time() {
    use LogSeverity::{Error, Info, Notice};

    let pool = pool().await;
    let done = encode_job(&pool, "done.jpg", "avif", "done", T - 10, Some(T - 2), None).await;
    let failed = encode_job(&pool, "failed.jpg", "avif", "failed", T - 9, None, None).await;
    let canceled = encode_job(
        &pool,
        "canceled.jpg",
        "avif",
        "canceled",
        T - 8,
        Some(T - 1),
        None,
    )
    .await;
    encode_job(&pool, "pending.jpg", "avif", "pending", T - 7, None, None).await;
    encode_job(
        &pool,
        "processing.jpg",
        "avif",
        "processing",
        T - 6,
        None,
        None,
    )
    .await;

    let mut reader = LogReader::begin(&pool).await.unwrap();
    let rows = reader.encode_batch(&page(FILTER)).await.unwrap();
    assert_eq!(
        rows.iter()
            .map(|entry| (entry.row.id, entry.severity, entry.key.at))
            .collect::<Vec<_>>(),
        [
            (canceled, Notice, (T - 1) * AT_PER_SECOND),
            (done, Info, (T - 2) * AT_PER_SECOND),
            (failed, Error, (T - 9) * AT_PER_SECOND)
        ]
    );
    reader.finish().await.unwrap();
}

#[tokio::test]
async fn encode_severity_and_search_filter_in_sql() {
    let pool = pool().await;
    let failed = encode_job(
        &pool,
        "bad.jpg",
        "avif",
        "failed",
        T,
        Some(T + 1),
        Some("disk full"),
    )
    .await;
    let done = encode_job(&pool, "clip.mp4", "video", "done", T, Some(T + 2), None).await;

    let mut reader = LogReader::begin(&pool).await.unwrap();
    assert_eq!(
        ids(&mut reader, &[LogSeverity::Error], None).await,
        [failed]
    );
    assert!(
        ids(&mut reader, &[LogSeverity::Warning], None)
            .await
            .is_empty()
    );
    assert_eq!(ids(&mut reader, &[], Some("DISK")).await, [failed]);
    assert_eq!(ids(&mut reader, &[], Some("video")).await, [done]);
    reader.finish().await.unwrap();
}

#[tokio::test]
async fn an_encode_job_that_ends_after_the_list_opened_is_left_out() {
    let pool = pool().await;
    encode_job(&pool, "late.jpg", "avif", "done", T - 5, Some(T + 11), None).await;
    let done_early = encode_job(&pool, "early.jpg", "avif", "done", T - 5, Some(T - 3), None).await;

    let mut reader = LogReader::begin(&pool).await.unwrap();
    assert_eq!(ids(&mut reader, &[], None).await, [done_early]);
    reader.finish().await.unwrap();
}

#[tokio::test]
async fn count_batches_mark_the_jobs_that_pass_the_narrower_filter() {
    let pool = pool().await;
    let job = async |name, status, end, error| {
        encode_job(&pool, name, "avif", status, T - 90_000, Some(end), error).await
    };
    let done = job("done.jpg", "done", T, None).await;
    let failed = job("failed.jpg", "failed", T - 1, Some("disk full")).await;
    let renamed = job("disk.jpg", "failed", T - 2, None).await;
    let old = job("old.jpg", "failed", T - 86_401, Some("disk full")).await;
    let stored = LogFilter {
        since_ms: None,
        ..FILTER
    };
    let errors = LogFilter {
        severities: &[LogSeverity::Error],
        search: Some("DISK"),
        ..FILTER
    };
    let warnings = LogFilter {
        severities: &[LogSeverity::Warning],
        ..FILTER
    };

    let mut reader = LogReader::begin(&pool).await.unwrap();
    for (narrower, expected) in [
        (None, [true; 4]),
        (Some(&errors), [false, true, true, false]),
        (Some(&warnings), [false; 4]),
    ] {
        let mut rows = Vec::new();
        for size in [3, 1, 0] {
            let after = rows.last().map(|row: &EncodeCountRow| row.key.clone());
            let batch = reader
                .encode_count_batch(&stored, narrower, after.as_ref(), 3)
                .await
                .unwrap();
            assert_eq!(batch.len(), size);
            rows.extend(batch);
        }
        let ids = rows.iter().map(|row| row.key.row.clone());
        assert!(ids.eq([done, failed, renamed, old].map(RowKey::Id)));
        assert!(rows.iter().map(|row| row.matches).eq(expected));
    }
    reader.finish().await.unwrap();
}

#[cfg(feature = "sqlite")]
#[tokio::test]
async fn deep_encode_batches_seek_to_the_cursor_in_both_orders() {
    use crate::logs::{LogCategory, LogKey};

    let pool = pool().await;
    // Each group shares an end time, including jobs using the creation time.
    sqlx::query(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<10000)
         INSERT INTO baitai_jobs(id, media_filename, backend, kind, status, created_at, completed_at)
         SELECT i, 'job-' || i, 'local', 'video', 'done', $1 + i/8,
                CASE WHEN i%2 = 0 THEN $1 + i/8 END FROM n",
    )
    .bind(T - 1_250)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("ANALYZE baitai_jobs")
        .execute(&pool)
        .await
        .unwrap();

    let take_steps = super::count_steps(&pool).await;
    let mut reader = LogReader::begin(&pool).await.unwrap();
    for (order, near, far, step) in [
        (LogOrder::Desc, 9_900, 100, -1),
        (LogOrder::Asc, 100, 9_900, 1),
    ] {
        let mut work = Vec::new();
        for id in [near, far] {
            let key = LogKey {
                at: (T - 1_250 + id / 8) * AT_PER_SECOND,
                category: LogCategory::Encode,
                row: RowKey::Id(id),
            };
            let rows = reader
                .encode_batch(&LogPage {
                    after: Some(&key),
                    order,
                    ..page(FILTER)
                })
                .await
                .unwrap();
            work.push(take_steps());
            assert_eq!(rows.len(), 50);
            assert!(
                rows.iter()
                    .map(|r| r.row.id)
                    .eq((1..=50).map(|i| id + step * i))
            );
        }
        eprintln!("{order:?} near and far batch work in hundreds of SQLite VM steps: {work:?}");
        assert!(
            work[0] > 0 && work[1] < work[0] * 3,
            "{order:?} per 100 VM steps, near and far {work:?}"
        );
    }
    reader.finish().await.unwrap();
}
