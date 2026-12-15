//! The full fetch service uses injected wire bytes and a real scoped candidate store.
#![allow(
    clippy::unwrap_in_result,
    reason = "a broken fixture should panic, not return an error the code under test handles"
)]
use super::super::fetch::{Clock, Dns, Http, Response};
use super::*;
use std::{
    io::Cursor,
    net::{IpAddr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
struct PublicDns;
impl Dns for PublicDns {
    fn resolve(&self, _: &str) -> Result<Vec<IpAddr>, FetchError> {
        Ok(vec!["93.184.216.34".parse().unwrap()])
    }
}
struct Time;
impl Clock for Time {
    fn now(&self) -> Instant {
        Instant::now()
    }
}
struct Wire(AtomicUsize);
impl Http for Wire {
    fn get(&self, _: &url::Url, _: SocketAddr, _: Duration) -> Result<Response, FetchError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(Response {
            status: 200,
            headers: vec![("content-type".into(), "text/csv".into())],
            body: Box::new(Cursor::new(b"Name,Value\n0012,=SUM(A1)\n".to_vec())),
        })
    }
}
#[tokio::test]
async fn snapshot_service_normalizes_scoped_candidate_and_denies_before_network() {
    let pool = sakka_db::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&pool)
        .await
        .unwrap();
    let actor = sakka_db::test_support::writer(
        &pool,
        sakka_db::users::create(&pool, "fetch-owner", "fake", sakka_db::users::Role::User)
            .await
            .unwrap(),
    )
    .await;
    sakka_db::permissions::set(&pool, actor.user_id, "news", "space-admin")
        .await
        .unwrap();
    let connection = sakka_db::table_sources::create(
        &pool,
        sakka_db::test_support::writer(&pool, actor.user_id)
            .await
            .grant(),
        "news",
        &uuid::Uuid::new_v4().to_string(),
        "Sample",
        "https://example.com/table.csv",
        &TableMappingV1::Csv {
            delimiter: CsvDelimiter::Comma,
            header: true,
        },
    )
    .await
    .unwrap();
    let wire = Arc::new(Wire(AtomicUsize::new(0)));
    let context = SourceFetchContext {
        transport: FetchContext::with_dependencies(
            Arc::new(PublicDns),
            wire.clone(),
            Arc::new(Time),
        ),
        now: || 1_793_000_000,
    };
    let request = SnapshotRequest {
        target: candidates::SourceTarget::Draft {
            draft_session_id: uuid::Uuid::new_v4().to_string(),
        },
        binding_id: uuid::Uuid::new_v4().to_string(),
        expected_connection_revision: "1".into(),
        starting_snapshot: None,
    };
    let candidate = fetch_snapshot(
        &context,
        &pool,
        actor.grant(),
        "news",
        &connection.connection.id,
        request.clone(),
    )
    .await
    .unwrap();
    assert_eq!(candidate.snapshot.csv_utf8, "Name,Value\n0012,=SUM(A1)\n");
    assert_eq!(candidate.binding_id, request.binding_id);
    assert_eq!(candidate.target, request.target);
    assert_eq!(wire.0.load(Ordering::SeqCst), 1);
    sakka_db::permissions::set(&pool, actor.user_id, "news", "reader")
        .await
        .unwrap();
    assert!(matches!(
        fetch_snapshot(
            &context,
            &pool,
            actor.grant(),
            "news",
            &connection.connection.id,
            request
        )
        .await,
        Err(SourceFetchError::Candidate(CandidateError::Denied))
    ));
    assert_eq!(wire.0.load(Ordering::SeqCst), 1);
    sakka_db::test_support::cleanup(pool).await;
}

struct PausedWire {
    started: tokio::sync::Notify,
    open: (std::sync::Mutex<bool>, std::sync::Condvar),
}
impl PausedWire {
    fn release(&self) {
        *self.open.0.lock().unwrap() = true;
        self.open.1.notify_all();
    }
}
impl Http for PausedWire {
    fn get(&self, _: &url::Url, _: SocketAddr, _: Duration) -> Result<Response, FetchError> {
        self.started.notify_one();
        let mut open = self.open.0.lock().unwrap();
        while !*open {
            open = self.open.1.wait(open).unwrap();
        }
        Ok(Response {
            status: 200,
            headers: vec![("content-type".into(), "text/csv".into())],
            body: Box::new(Cursor::new(b"Name,Value\n0012,=SUM(A1)\n")),
        })
    }
}
struct ReleaseWire(Arc<PausedWire>);
impl Drop for ReleaseWire {
    fn drop(&mut self) {
        self.0.release();
    }
}
#[tokio::test]
async fn revoked_access_while_http_waits_never_issues_a_candidate() {
    let pool = sakka_db::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&pool)
        .await
        .unwrap();
    let user_id = sakka_db::users::create(
        &pool,
        "revoked-fetch-owner",
        "fake",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&pool, user_id, "news", "space-admin")
        .await
        .unwrap();
    let connection = sakka_db::table_sources::create(
        &pool,
        sakka_db::test_support::writer(&pool, user_id).await.grant(),
        "news",
        &uuid::Uuid::new_v4().to_string(),
        "Sample",
        "https://example.com/table.csv",
        &TableMappingV1::Csv {
            delimiter: CsvDelimiter::Comma,
            header: true,
        },
    )
    .await
    .unwrap();
    let wire = Arc::new(PausedWire {
        started: tokio::sync::Notify::new(),
        open: (std::sync::Mutex::new(false), std::sync::Condvar::new()),
    });
    let release = ReleaseWire(wire.clone());
    let context = SourceFetchContext {
        transport: FetchContext::with_dependencies(
            Arc::new(PublicDns),
            wire.clone(),
            Arc::new(Time),
        ),
        now: || 1_793_000_000,
    };
    let worker_pool = pool.clone();
    let worker = tokio::spawn(async move {
        fetch_snapshot(
            &context,
            &worker_pool,
            sakka_db::test_support::writer(&worker_pool, user_id)
                .await
                .grant(),
            "news",
            &connection.connection.id,
            SnapshotRequest {
                target: candidates::SourceTarget::Draft {
                    draft_session_id: uuid::Uuid::new_v4().to_string(),
                },
                binding_id: uuid::Uuid::new_v4().to_string(),
                expected_connection_revision: "1".into(),
                starting_snapshot: None,
            },
        )
        .await
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, wire.started.notified())
        .await
        .unwrap();
    sakka_db::permissions::set(&pool, user_id, "news", "reader")
        .await
        .unwrap();
    drop(release);
    assert!(matches!(
        worker.await.unwrap(),
        Err(SourceFetchError::Candidate(CandidateError::Denied))
    ));
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM table_source_candidates")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    sakka_db::test_support::cleanup(pool).await;
}
