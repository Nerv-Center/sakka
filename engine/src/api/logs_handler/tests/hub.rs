use std::sync::Arc;

use axum::http::StatusCode;
use baitai_types::{HubSubmit, JobKind, JobOutput};
use sakka_db::test_support::logs::{AuditSeed, audit_row, encode_job};
use serde_json::json;
use tempfile::TempDir;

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
