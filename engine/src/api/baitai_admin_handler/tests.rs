//! Admin queue, rendering, and retry regression tests.

    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tempfile::TempDir;
    use tower::ServiceExt; // oneshot

    // ── helpers ───────────────────────────────────────────────────────────────

    /// Build an AppState with auth enforcement enabled (NOT dev mode), so the
    /// auth middleware enforces authentication instead of injecting __dev__.
    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        let token_hash =
            crate::api::auth::hash_password("admin-test-global-token").expect("hash");
        Arc::new(AppState {
            api_token_hash: Some(token_hash),
            ..crate::serve::test_app_state(tmp, pool.clone()).await
        })
    }

    #[tokio::test]
    async fn emit_broadcasts_job_state_to_subscribers() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let mut rx = state.baitai_events.subscribe();
        emit(&state, 42, "done", 100);
        let ev = rx.recv().await.expect("subscriber receives the broadcast event");
        assert_eq!(ev.job_id, 42);
        assert_eq!(ev.status, "done");
        assert_eq!(ev.progress, 100);
    }

    /// Create a user + session and return the raw session token.
    async fn create_session(
        pool: &sakka_db::Pool,
        username: &str,
        role: sakka_db::users::Role,
    ) -> String {
        let hash = crate::api::auth::hash_password("test-password-12345").expect("hash");
        let id = sakka_db::users::create(pool, username, &hash, role)
            .await
            .expect("create user");
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(pool, &token, id, 604_800)
            .await
            .expect("create session");
        token
    }

    fn get_req(uri: &str, session: Option<&str>) -> Request<Body> {
        let mut b = Request::builder().method("GET").uri(uri);
        if let Some(tok) = session {
            b = b.header("cookie", format!("sakka_session={tok}"));
        }
        b.body(Body::empty()).unwrap()
    }

    fn post_req(uri: &str, session: Option<&str>) -> Request<Body> {
        let mut b = Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/json");
        if let Some(tok) = session {
            b = b.header("cookie", format!("sakka_session={tok}"));
        }
        b.body(Body::from("{}")).unwrap()
    }

    // ── GET /api/admin/baitai/jobs ─────────────────────────────────────────────

    /// Admin → 200 with a well-formed response body.
    #[tokio::test]
    async fn list_jobs_admin_gets_200() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok = create_session(
            &state.pool,
            "admin-list",
            sakka_db::users::Role::Admin,
        )
        .await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(
            val.get("jobs").and_then(|j| j.as_array()).is_some(),
            "response must contain a 'jobs' array"
        );
        assert!(
            val.get("encoder_online").and_then(|e| e.as_bool()).is_some(),
            "response must contain an 'encoder_online' bool"
        );
    }

    /// Non-admin (user/viewer) → 403.
    #[tokio::test]
    async fn list_jobs_non_admin_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok = create_session(
            &state.pool,
            "user-list",
            sakka_db::users::Role::User,
        )
        .await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    /// Unauthenticated → 401.
    #[tokio::test]
    async fn list_jobs_unauthenticated_gets_401() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    // ── POST /api/admin/baitai/jobs/{id}/retry ─────────────────────────────────

    /// Admin retries a terminal-failed job → 200 `{retried: true}`, row is pending.
    #[tokio::test]
    async fn retry_failed_job_returns_true_and_resets_status() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // Create an owner-user + baitai token (claimed_by FK requirement).
        let hash = crate::api::auth::hash_password("pw").expect("hash");
        let uid = sakka_db::users::create(
            &state.pool,
            "encoder-owner",
            &hash,
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        let tok_hash = crate::api::auth::sha256_hex("baitai-raw-tok");
        let tid = sakka_db::api_tokens::create(
            &state.pool,
            uid,
            "enc",
            &tok_hash,
            "baitai",
            None,
        )
        .await
        .unwrap();

        // Enqueue and drive to terminal-failed (max_attempts=1).
        let jid = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "test/photo.png",
            None,
            "local",
            "avif",
            80,
            None,
        )
        .await
        .unwrap();
        sakka_db::baitai_jobs::claim_next(&state.pool, tid, 600, &[])
            .await
            .unwrap();
        sakka_db::baitai_jobs::mark_failed(&state.pool, jid, "encoder crash", 1)
            .await
            .unwrap();
        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: "test/photo.png".into(),
                content_type: "image/png".into(),
                size: 42,
                sha256: "a".repeat(64),
                uploaded_at: 0,
                uploaded_by: None,
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();
        let pre = sakka_db::baitai_jobs::get(&state.pool, jid)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(pre.status, "failed", "precondition: job must be terminal failed");

        // Admin issues the retry.
        let admin_tok = create_session(
            &state.pool,
            "admin-retry",
            sakka_db::users::Role::Admin,
        )
        .await;
        let app = crate::api::router(state.clone());
        let resp = app
            .oneshot(post_req(
                &format!("/admin/baitai/jobs/{jid}/retry"),
                Some(&admin_tok),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            val.get("retried").and_then(|v| v.as_bool()),
            Some(true),
            "retried must be true"
        );

        // Row should now be pending.
        let post = sakka_db::baitai_jobs::get(&state.pool, jid)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(post.status, "pending", "job must be pending after retry");
    }

    #[tokio::test]
    async fn retry_failed_manual_job_rejects_replaced_source() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let hash = crate::api::auth::hash_password("pw").expect("hash");
        let uid = sakka_db::users::create(
            &state.pool,
            "replacement-owner",
            &hash,
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        let tok_hash = crate::api::auth::sha256_hex("replacement-baitai-token");
        let tid = sakka_db::api_tokens::create(
            &state.pool,
            uid,
            "replacement-encoder",
            &tok_hash,
            "baitai",
            None,
        )
        .await
        .unwrap();

        let original_sha = "a".repeat(64);
        let params = serde_json::json!({
            "_encoding": {
                "version": 1,
                "variant_id": "0123456789abcdef0123456789abcdef",
                "source_sha256": original_sha,
                "preset": null
            }
        })
        .to_string();
        let jid = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "test/replaced.png",
            None,
            "local",
            "avif",
            80,
            Some(&params),
        )
        .await
        .unwrap();
        sakka_db::baitai_jobs::claim_next(&state.pool, tid, 600, &[])
            .await
            .unwrap();
        sakka_db::baitai_jobs::mark_failed(&state.pool, jid, "expired caps", 1)
            .await
            .unwrap();

        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: "test/replaced.png".into(),
                content_type: "image/png".into(),
                size: 42,
                sha256: "b".repeat(64),
                uploaded_at: chrono::Utc::now().timestamp(),
                uploaded_by: None,
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();

        let admin_tok = create_session(
            &state.pool,
            "admin-replacement-retry",
            sakka_db::users::Role::Admin,
        )
        .await;
        let resp = crate::api::router(state.clone())
            .oneshot(post_req(
                &format!("/admin/baitai/jobs/{jid}/retry"),
                Some(&admin_tok),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);

        let job = sakka_db::baitai_jobs::get(&state.pool, jid)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(job.status, "failed", "a rejected retry must remain failed");
    }

    #[tokio::test]
    async fn retry_failed_legacy_job_rejects_newer_source_row() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let hash = crate::api::auth::hash_password("pw").expect("hash");
        let uid = sakka_db::users::create(
            &state.pool,
            "legacy-replacement-owner",
            &hash,
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        let tid = sakka_db::api_tokens::create(
            &state.pool,
            uid,
            "legacy-replacement-encoder",
            &crate::api::auth::sha256_hex("legacy-replacement-token"),
            "baitai",
            None,
        )
        .await
        .unwrap();
        let jid = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "test/legacy-replaced.png",
            None,
            "local",
            "avif",
            80,
            None,
        )
        .await
        .unwrap();
        sakka_db::baitai_jobs::claim_next(&state.pool, tid, 600, &[])
            .await
            .unwrap();
        sakka_db::baitai_jobs::mark_failed(&state.pool, jid, "expired caps", 1)
            .await
            .unwrap();
        let job = sakka_db::baitai_jobs::get(&state.pool, jid)
            .await
            .unwrap()
            .unwrap();
        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: job.media_filename.clone(),
                content_type: "image/png".into(),
                size: 42,
                sha256: "b".repeat(64),
                uploaded_at: job.created_at + 1,
                uploaded_by: None,
                backend: job.backend.clone(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();

        let admin_tok = create_session(
            &state.pool,
            "admin-legacy-replacement",
            sakka_db::users::Role::Admin,
        )
        .await;
        let resp = crate::api::router(state.clone())
            .oneshot(post_req(
                &format!("/admin/baitai/jobs/{jid}/retry"),
                Some(&admin_tok),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
        assert_eq!(
            sakka_db::baitai_jobs::get(&state.pool, jid)
                .await
                .unwrap()
                .unwrap()
                .status,
            "failed"
        );
    }

    /// Admin retries a non-failed (pending/missing) id → 404.
    #[tokio::test]
    async fn retry_non_failed_or_missing_job_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok = create_session(
            &state.pool,
            "admin-retry-404",
            sakka_db::users::Role::Admin,
        )
        .await;
        let app = crate::api::router(state.clone());

        // Missing id.
        let resp = app
            .clone()
            .oneshot(post_req("/admin/baitai/jobs/9999/retry", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "missing id must be 404");

        // Pending job (not failed).
        let pending_id = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "test/other.png",
            None,
            "local",
            "avif",
            80,
            None,
        )
        .await
        .unwrap();
        // Re-create the app with fresh state (router shares pool).
        let app2 = crate::api::router(state.clone());
        let resp = app2
            .oneshot(post_req(
                &format!("/admin/baitai/jobs/{pending_id}/retry"),
                Some(&tok),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "pending job must be 404");
    }

    /// Non-admin → 403 on retry.
    #[tokio::test]
    async fn retry_non_admin_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok = create_session(
            &state.pool,
            "user-retry",
            sakka_db::users::Role::User,
        )
        .await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(post_req("/admin/baitai/jobs/1/retry", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    /// Unauthenticated → 401 on retry.
    #[tokio::test]
    async fn retry_unauthenticated_gets_401() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(post_req("/admin/baitai/jobs/1/retry", None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    // ── POST /api/admin/baitai/jobs/{id}/cancel ────────────────────────────────

    /// Admin cancels a pending job → 200 `{canceled:true}` + row is `canceled`.
    #[tokio::test]
    async fn cancel_pending_job_returns_true_and_canceled_status() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let jid = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "test/clip.mp4",
            None,
            "local",
            "video",
            0,
            None,
        )
        .await
        .unwrap();

        let admin_tok = create_session(
            &state.pool,
            "admin-cancel",
            sakka_db::users::Role::Admin,
        )
        .await;
        let app = crate::api::router(state.clone());
        let resp = app
            .oneshot(post_req(
                &format!("/admin/baitai/jobs/{jid}/cancel"),
                Some(&admin_tok),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            val.get("canceled").and_then(|v| v.as_bool()),
            Some(true),
            "canceled must be true"
        );

        let post = sakka_db::baitai_jobs::get(&state.pool, jid)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(post.status, "canceled", "job must be canceled");
        assert!(post.claimed_by.is_none(), "claimed_by must be cleared");
    }

    /// Cancel a `done` job → 404.
    #[tokio::test]
    async fn cancel_done_job_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // Create an API token owner (claimed_by FK).
        let hash = crate::api::auth::hash_password("pw").expect("hash");
        let uid = sakka_db::users::create(
            &state.pool,
            "enc-cancel-done",
            &hash,
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        let tok_hash = crate::api::auth::sha256_hex("baitai-raw-tok-cancel-done");
        let tid = sakka_db::api_tokens::create(
            &state.pool,
            uid,
            "enc-c",
            &tok_hash,
            "baitai",
            None,
        )
        .await
        .unwrap();

        let jid = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "test/done.png",
            None,
            "local",
            "avif",
            80,
            None,
        )
        .await
        .unwrap();

        // Drive to done.
        sakka_db::baitai_jobs::claim_next(&state.pool, tid, 600, &[])
            .await
            .unwrap();
        sakka_db::baitai_jobs::mark_done(&state.pool, jid).await.unwrap();

        let tok = create_session(
            &state.pool,
            "admin-cancel-done",
            sakka_db::users::Role::Admin,
        )
        .await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(post_req(
                &format!("/admin/baitai/jobs/{jid}/cancel"),
                Some(&tok),
            ))
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::NOT_FOUND,
            "cancel of a done job must be 404"
        );
    }

    /// Non-admin → 403 on cancel.
    #[tokio::test]
    async fn cancel_non_admin_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok = create_session(
            &state.pool,
            "user-cancel",
            sakka_db::users::Role::User,
        )
        .await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(post_req("/admin/baitai/jobs/1/cancel", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    /// Unauthenticated → 401 on cancel.
    #[tokio::test]
    async fn cancel_unauthenticated_gets_401() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(post_req("/admin/baitai/jobs/1/cancel", None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    // ── Regression: baitai admin routes are Admin-classified in the policy table ───────────────

    #[test]
    fn baitai_admin_handler_requires_admin() {
        use crate::api::policy::{AuthLevel, ROUTE_POLICIES};
        let routes: Vec<_> = ROUTE_POLICIES
            .iter()
            .filter(|p| p.path.starts_with("/admin/baitai"))
            .collect();
        assert!(!routes.is_empty(), "no /admin/baitai routes in ROUTE_POLICIES");
        for p in routes {
            assert_eq!(p.auth, AuthLevel::Admin, "{} {} must be Admin", p.method, p.path);
        }
    }

    // ── DTO enrichment: params, output_path, error_log ────────────────────────

    /// A video job with params_json exposes parsed `params` (crf/av1/etc.) and
    /// an `output_path` ending in `.av1.mp4` (when av1=true).
    #[tokio::test]
    async fn list_jobs_exposes_video_params_and_output_path() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let params_json =
            r#"{"normalize":true,"optimize":true,"crf":28,"av1":true,"max_height":720}"#;
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "studio/clip.mkv",
            Some("studio"),
            "local",
            "video",
            0,
            Some(params_json),
        )
        .await
        .unwrap();

        let tok = create_session(&state.pool, "admin-params", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let job = &val["jobs"][0];

        // params must be parsed
        let params = &job["params"];
        assert_eq!(params["crf"], 28, "crf must be 28");
        assert_eq!(params["av1"], true, "av1 must be true");
        assert_eq!(params["normalize"], true);
        assert_eq!(params["optimize"], true);
        assert_eq!(params["max_height"], 720);

        // output_path for av1=true video must end with .av1.mp4
        let output_path = job["output_path"].as_str().expect("output_path must be present");
        assert!(
            output_path.ends_with(".av1.mp4"),
            "av1 video output_path must end with .av1.mp4, got: {output_path}"
        );

        // backend must be surfaced
        assert_eq!(job["backend"], "local");
    }

    /// A failed job with an error_log exposes a structured JSON array where the
    /// last element carries the expected stage, exit_code, summary, and log.
    #[tokio::test]
    async fn list_jobs_exposes_error_log_for_failed_job() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // Create an API token owner (claimed_by FK).
        let hash = crate::api::auth::hash_password("pw").expect("hash");
        let uid = sakka_db::users::create(
            &state.pool,
            "enc-owner-err",
            &hash,
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        let tok_hash = crate::api::auth::sha256_hex("baitai-raw-tok-err");
        let tid = sakka_db::api_tokens::create(
            &state.pool,
            uid,
            "enc-err",
            &tok_hash,
            "baitai",
            None,
        )
        .await
        .unwrap();

        let jid = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "studio/clip.mkv",
            Some("studio"),
            "local",
            "video",
            0,
            None,
        )
        .await
        .unwrap();

        // Claim and drive to terminal-failed with full diagnostics.
        sakka_db::baitai_jobs::claim_next(&state.pool, tid, 600, &[])
            .await
            .unwrap();
        sakka_db::baitai_jobs::mark_failed_detailed(
            &state.pool,
            jid,
            "boom",
            "transcode",
            Some(1),
            "ffmpeg: bad",
            1, // max_attempts=1 → terminal
        )
        .await
        .unwrap();

        let admin_tok =
            create_session(&state.pool, "admin-errlog", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&admin_tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let job = &val["jobs"][0];

        // last_error must be the summary string
        assert_eq!(job["last_error"], "boom");

        // error_log must be a non-empty JSON array
        let log_arr = job["error_log"].as_array().expect("error_log must be a JSON array");
        assert!(!log_arr.is_empty(), "error_log must not be empty");

        // The last entry must carry the expected diagnostics
        let last = log_arr.last().unwrap();
        assert_eq!(last["stage"], "transcode", "stage must be transcode");
        assert_eq!(last["exit_code"], 1, "exit_code must be 1");
        assert_eq!(last["summary"], "boom", "summary must match");
        let log_str = last["log"].as_str().expect("log must be a string");
        assert!(
            log_str.contains("ffmpeg"),
            "log must contain the captured stderr, got: {log_str}"
        );
    }

    /// An avif job exposes `params: null` and an `output_path` ending `.avif`.
    #[tokio::test]
    async fn list_jobs_avif_job_has_null_params_and_avif_output_path() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "blog/photo.png",
            Some("blog"),
            "local",
            "avif",
            80,
            None,
        )
        .await
        .unwrap();

        let tok =
            create_session(&state.pool, "admin-avif", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let job = &val["jobs"][0];

        // params must be null for image jobs
        assert!(
            job["params"].is_null(),
            "avif job params must be null, got: {}",
            job["params"]
        );

        // output_path must end with .avif
        let output_path = job["output_path"].as_str().expect("output_path must be present");
        assert!(
            output_path.ends_with(".avif"),
            "avif output_path must end with .avif, got: {output_path}"
        );
    }

    // ── POST /api/admin/baitai/render ─────────────────────────────────────────

    /// Seed a media DB row for a .blend file so existence-check tests pass.
    async fn seed_blend(pool: &sakka_db::Pool, filename: &str) {
        sakka_db::media::upsert(pool, &sakka_db::media::MediaRow {
            filename:     filename.to_string(),
            content_type: "application/x-blender".into(),
            size:         42,
            sha256:       "cafebabe".into(),
            uploaded_at:  1_000_000,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   false,
            probe_json:   None,
        })
        .await
        .unwrap();
    }

    fn render_req(uri: &str, session: Option<&str>, body: &str) -> Request<Body> {
        let mut b = Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/json");
        if let Some(tok) = session {
            b = b.header("cookie", format!("sakka_session={tok}"));
        }
        b.body(Body::from(body.to_string())).unwrap()
    }

    /// Admin + valid .blend → 200; a `blender` row exists with the right params.
    #[tokio::test]
    async fn render_job_admin_valid_blend_returns_job_id() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_blend(&state.pool, "renders/scene.blend").await;

        let tok = create_session(&state.pool, "admin-render", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state.clone());
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"renders/scene.blend","frame":1,"format":"png"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "admin + valid blend must get 200");

        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let job_id = val["job_id"].as_i64().expect("response must contain job_id");

        // Verify the DB row exists with the expected kind and params.
        let row = sakka_db::baitai_jobs::get(&state.pool, job_id)
            .await
            .unwrap()
            .expect("job row must exist");
        assert_eq!(row.kind, "blender", "job kind must be blender");
        let params: serde_json::Value =
            serde_json::from_str(row.params_json.as_deref().expect("params_json must be set"))
                .expect("params_json must be valid JSON");
        assert_eq!(params["frame"], 1, "frame must be 1");
        assert_eq!(params["format"], "png", "format must be png");
    }

    /// Non-admin → 403.
    #[tokio::test]
    async fn render_job_non_admin_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok = create_session(&state.pool, "user-render", sakka_db::users::Role::User).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"x.blend","frame":0,"format":"png"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    /// Unauthenticated → 401.
    #[tokio::test]
    async fn render_job_unauthenticated_gets_401() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                None,
                r#"{"media_filename":"x.blend","frame":0,"format":"png"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    /// `media_filename` without `.blend` extension → 400.
    #[tokio::test]
    async fn render_job_non_blend_filename_gets_400() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok = create_session(&state.pool, "admin-rnd-ext", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"photo.png","frame":0,"format":"png"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "non-.blend filename must be 400");
    }

    /// `format: "gif"` (not in allow-list) → 400; must never reach params_json.
    #[tokio::test]
    async fn render_job_bad_format_gets_400() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok =
            create_session(&state.pool, "admin-rnd-fmt", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"x.blend","frame":0,"format":"gif"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "format=gif must be rejected");
    }

    /// `frame: -1` → 400.
    #[tokio::test]
    async fn render_job_negative_frame_gets_400() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok =
            create_session(&state.pool, "admin-rnd-frm", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"x.blend","frame":-1,"format":"png"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "frame=-1 must be rejected");
    }

    #[tokio::test]
    async fn render_job_unknown_engine_gets_400() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok =
            create_session(&state.pool, "admin-rnd-eng", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"x.blend","frame":1,"format":"png","engine":"NOT_AN_ENGINE"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "unknown blender engine must be rejected");
    }

    /// `.blend` filename that doesn't exist as a media row → 404.
    #[tokio::test]
    async fn render_job_missing_blend_gets_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok =
            create_session(&state.pool, "admin-rnd-404", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        // No seed_blend call — the file is absent from the DB.
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"absent.blend","frame":0,"format":"png"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "missing blend must be 404");
    }

    /// Bad format must be rejected before any DB write — no job row must exist.
    #[tokio::test]
    async fn render_job_bad_format_never_reaches_db() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_blend(&state.pool, "renders/scene.blend").await;
        let tok =
            create_session(&state.pool, "admin-rnd-gate", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state.clone());
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"renders/scene.blend","frame":0,"format":"gif"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        // No blender jobs must have been created.
        let jobs = sakka_db::baitai_jobs::list_recent(&state.pool, 100)
            .await
            .unwrap();
        assert!(
            jobs.iter().all(|j| j.kind != "blender"),
            "no blender job must exist when format validation fails"
        );
    }

    // -- DTO enrichment: source_specs -----------------------------------------------

    /// A video job whose media row has probe_json exposes source_specs.
    #[tokio::test]
    async fn list_jobs_video_with_probe_exposes_source_specs() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // Insert a media row and then set probe_json (upsert does not write probe_json).
        sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
            filename:     "studio/clip.mkv".to_string(),
            content_type: "video/x-matroska".into(),
            size:         42,
            sha256:       "aabbcc".into(),
            uploaded_at:  1_000_000,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   false,
            probe_json:   None,
        }).await.unwrap();
        sakka_db::media::set_probe_json(
            &state.pool,
            "studio/clip.mkv",
            r#"{"codec":"h264","width":1920,"height":1080,"fps":29.97,"duration_secs":123.0}"#,
        ).await.unwrap();

        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "studio/clip.mkv",
            Some("studio"),
            "local",
            "video",
            0,
            None,
        ).await.unwrap();

        let tok = create_session(&state.pool, "admin-probe", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let job = &val["jobs"][0];

        let specs = &job["source_specs"];
        assert!(!specs.is_null(), "source_specs must be present for a video job with probe_json");
        assert_eq!(specs["codec"], "h264");
        assert_eq!(specs["width"], 1920);
        assert_eq!(specs["height"], 1080);
    }

    /// A video job whose media row has NO probe_json -> source_specs is null.
    #[tokio::test]
    async fn list_jobs_video_without_probe_has_null_source_specs() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // Insert a media row WITHOUT probe_json (the default).
        sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
            filename:     "blog/video.mp4".to_string(),
            content_type: "video/mp4".into(),
            size:         100,
            sha256:       "deadbeef".into(),
            uploaded_at:  1_000_000,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   false,
            probe_json:   None,
        }).await.unwrap();

        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "blog/video.mp4",
            Some("blog"),
            "local",
            "video",
            0,
            None,
        ).await.unwrap();

        let tok = create_session(&state.pool, "admin-probe-null", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let job = &val["jobs"][0];
        assert!(job["source_specs"].is_null(), "source_specs must be null when no probe_json stored");
    }

    /// Non-video (avif) job -> source_specs is always null.
    #[tokio::test]
    async fn list_jobs_non_video_has_null_source_specs() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "blog/photo.png",
            Some("blog"),
            "local",
            "avif",
            80,
            None,
        ).await.unwrap();

        let tok = create_session(&state.pool, "admin-probe-nv", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let job = &val["jobs"][0];
        assert!(job["source_specs"].is_null(), "non-video job must always have null source_specs");
    }
