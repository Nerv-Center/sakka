use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::http::StatusCode;
use baitai_types::{HubSubmit, JobKind, JobOutput};
use sakka_db::test_support::HANG_LIMIT;
use sakka_db::test_support::logs::{AuditSeed, audit_row, encode_job};
use serde_json::json;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::get;
use crate::api::baitai_admin_handler::hub_proxy_tests::{record_hub_job, spawn_hub};
use crate::api::rbac_http_test::{create_test_user, make_state, seed_space};

#[tokio::test(flavor = "multi_thread")]
async fn hub_mode_lists_the_hubs_newest_terminal_jobs() {
    let (hub_url, hub_pool, submit_key, admin_key) = spawn_hub().await;
    let tmp = TempDir::new().unwrap();
    let mut state = make_state(tmp.path()).await;
    let configured = Arc::get_mut(&mut state).unwrap();
    configured.baitai_hub_url = Some(hub_url.clone());
    configured.baitai_admin_key = Some(admin_key);

    seed_space(&state.pool, tmp.path(), "blog", "public").await;
    let (_, token) =
        create_test_user(&state.pool, "logs-hub-admin", sakka_db::users::Role::Admin).await;
    let now = sakka_content::dates::now_seconds();
    // Hub mode must ignore local jobs and return Sakka's ID for the hub job.
    encode_job(
        &state.pool,
        "blog/local-only-mk-77.png",
        "avif",
        "done",
        now - 20,
        Some(now - 10),
        None,
    )
    .await;
    let worker_id = baitai_hub::db::keys::create(
        &hub_pool,
        &baitai_hub::auth::sha256_hex("worker"),
        "worker",
        "test worker",
    )
    .await
    .unwrap();
    let mut done_record = None;
    for (name, sha_char, terminal) in [("done", "a", true), ("pending", "b", false)] {
        let filename = format!("blog/{name}-mk-77.png");
        let hub_id = crate::api::baitai_client::submit(
            &hub_url,
            &submit_key,
            HubSubmit {
                kind: JobKind::Avif,
                media_filename: filename.clone(),
                space: Some("blog".into()),
                backend: "local".into(),
                quality: 80,
                params: None,
                download_url: format!("https://sakka.example/api/media-cap/{name}-read"),
                outputs: vec![JobOutput {
                    format: "avif".into(),
                    url: format!("https://sakka.example/api/media-cap/{name}-write"),
                }],
            },
        )
        .await
        .unwrap();
        let record = record_hub_job(
            &state.pool,
            &filename,
            &sha_char.repeat(64),
            80,
            None,
            hub_id,
        )
        .await;
        assert_ne!(record, hub_id, "fixture requires distinct queue IDs");
        if terminal {
            baitai_hub::db::jobs::claim_next(&hub_pool, worker_id, 600, &[])
                .await
                .unwrap()
                .expect("submitted hub job is claimable");
            baitai_hub::db::jobs::mark_done(&hub_pool, hub_id)
                .await
                .unwrap();
            done_record = Some(record);
        }
    }

    let record_id = done_record.unwrap();
    let record = || async {
        sakka_db::baitai_jobs::get(&state.pool, record_id)
            .await
            .unwrap()
            .unwrap()
    };
    let before = record().await;
    let app = crate::api::router(state.clone());
    let (status, body) = get(&app, &token, "q=mk-77&category=encode&totals=1").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let entries = body["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "{body}");
    assert_eq!(entries[0]["encode"]["id"], json!(record_id));
    assert_eq!(entries[0]["encode"]["status"], "done");
    assert_eq!(body["total"], json!(1));
    assert_eq!(body["totals"]["encode"], json!(1));
    assert_eq!(body["encode_newest_only"], true);
    let after = record().await;
    assert_eq!(
        after.status, before.status,
        "reading logs changed the queue"
    );
    assert_eq!(after.completed_at, before.completed_at);

    // The queue itself still reconciles its local records with the hub.
    let response = tower::ServiceExt::oneshot(
        app,
        crate::api::rbac_http_test::get_request("/admin/baitai/jobs", Some(&token)),
    )
    .await
    .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(record().await.status, "done");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hub_that_does_not_answer_fails_only_encode() {
    let tmp = TempDir::new().unwrap();
    let mut state = make_state(tmp.path()).await;
    let configured = Arc::get_mut(&mut state).unwrap();
    configured.baitai_hub_url = Some("http://127.0.0.1:9".into());
    configured.baitai_admin_key = Some("admin".into());
    let (_, token) =
        create_test_user(&state.pool, "logs-hub-admin", sakka_db::users::Role::Admin).await;
    audit_row(
        &state.pool,
        AuditSeed {
            action: "user.login.mk-77",
            created_at: sakka_content::dates::now_seconds(),
            ..AuditSeed::default()
        },
    )
    .await;

    let app = crate::api::router(state);
    let (status, body) = get(&app, &token, "q=mk-77&totals=1").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["failed"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(body["failed"][0]["category"], "encode");
    assert_eq!(body["entries"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(body["entries"][0]["category"], "audit");
    assert_eq!(body["total"], json!(1));
    assert!(body["totals"].get("encode").is_none(), "{body}");
}

enum Answer {
    Never,
    Close,
    NoJobs,
}

/// A hub that counts its connections and answers each by its position.
async fn stub_hub(answer: fn(usize) -> Answer) -> (String, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let connections = Arc::new(AtomicUsize::new(0));
    let counter = connections.clone();
    tokio::spawn(async move {
        let mut unanswered = Vec::new();
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            match answer(counter.fetch_add(1, Ordering::SeqCst)) {
                Answer::Never => unanswered.push(stream),
                Answer::Close => drop(stream),
                Answer::NoJobs => {
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        request.push(stream.read_u8().await.unwrap());
                    }
                    let body = r#"{"jobs":[],"encoder_online":false}"#;
                    let head =
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close";
                    let answer = format!("{head}\r\ncontent-length: {}\r\n\r\n{body}", body.len());
                    stream.write_all(answer.as_bytes()).await.unwrap();
                }
            }
        }
    });
    (url, connections)
}

/// Logs with one audit event, on an instance that uses the hub at `url`.
async fn logs_with_hub(url: String) -> (TempDir, axum::Router, String) {
    let tmp = TempDir::new().unwrap();
    let mut state = make_state(tmp.path()).await;
    let configured = Arc::get_mut(&mut state).unwrap();
    configured.baitai_hub_url = Some(url);
    configured.baitai_admin_key = Some("admin".into());
    let (_, token) =
        create_test_user(&state.pool, "logs-hub-admin", sakka_db::users::Role::Admin).await;
    audit_row(
        &state.pool,
        AuditSeed {
            action: "user.login.mk-77",
            created_at: sakka_content::dates::now_seconds(),
            ..AuditSeed::default()
        },
    )
    .await;
    (tmp, crate::api::router(state), token)
}

fn assert_only_encode_failed((status, body): (StatusCode, serde_json::Value)) {
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["failed"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(body["failed"][0]["category"], "encode");
    assert_eq!(body["entries"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(body["entries"][0]["category"], "audit");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_silent_hub_does_not_hold_up_the_other_sources() {
    let (url, _) = stub_hub(|_| Answer::Never).await;
    let (_tmp, app, token) = logs_with_hub(url).await;
    let answer = tokio::time::timeout(Duration::from_secs(5), get(&app, &token, "q=mk-77"))
        .await
        .expect("the Logs answer waited for the silent hub");
    assert_only_encode_failed(answer);
}

#[tokio::test(flavor = "multi_thread")]
async fn simultaneous_requests_share_one_hub_connection() {
    let (url, connections) = stub_hub(|_| Answer::Never).await;
    let (_tmp, app, token) = logs_with_hub(url).await;
    let read = || get(&app, &token, "q=mk-77");
    let answers = tokio::time::timeout(HANG_LIMIT, async {
        tokio::join!(read(), read(), read(), read(), read())
    })
    .await
    .expect("the Logs answers did not arrive");
    for answer in [answers.0, answers.1, answers.2, answers.3, answers.4] {
        assert_only_encode_failed(answer);
    }
    assert_eq!(connections.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_after_a_failed_hub_read_asks_the_hub_again() {
    let (url, connections) = stub_hub(|connection| match connection {
        0 => Answer::Close,
        _ => Answer::NoJobs,
    })
    .await;
    let (_tmp, app, token) = logs_with_hub(url).await;
    assert_only_encode_failed(get(&app, &token, "q=mk-77").await);
    for expected in [2, 3] {
        let (status, body) = get(&app, &token, "q=mk-77").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["failed"], json!([]), "{body}");
        assert_eq!(connections.load(Ordering::SeqCst), expected);
    }
}
