use super::*;

#[tokio::test]
async fn unbound_legacy_job_requires_resubmission() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;
    public_media(&state, "photo.png", "local").await;
    let id = sakka_db::test_support::baitai_jobs::enqueue(
        &state.pool,
        "photo.png",
        None,
        "local",
        "avif",
        80,
        None,
    )
    .await
    .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .uri("/v1/baitai/jobs/next")
                .header("authorization", format!("Bearer {raw}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let job: NextJobResponse = serde_json::from_slice(&body).unwrap();
    assert!(job.job.is_none());
    assert_eq!(
        sakka_db::baitai_jobs::get(&state.pool, id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "failed"
    );
}

#[tokio::test]
async fn next_job_requires_a_baitai_token() {
    let tmp = TempDir::new().unwrap();
    let (state, _raw) = state_with_baitai_token(tmp.path()).await;
    let app = crate::api::router(state);

    // No Authorization header → 401.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/baitai/jobs/next")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_user_scoped_token_is_rejected_on_baitai_routes() {
    let tmp = TempDir::new().unwrap();
    let (state, _raw) = state_with_baitai_token(tmp.path()).await;
    // Mint a user-scoped token too.
    let pool = state.pool.clone();
    let uhash = crate::api::auth::sha256_hex("user-token");
    let uid = sakka_db::users::find_by_id(&pool, 1)
        .await
        .unwrap()
        .unwrap()
        .id;
    sakka_db::api_tokens::create(&pool, uid, "u", &uhash, "user", None)
        .await
        .unwrap();

    let app = crate::api::router(state);
    let res = app
        .oneshot(
            Request::builder()
                .uri("/v1/baitai/jobs/next")
                .header("authorization", "Bearer user-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        StatusCode::UNAUTHORIZED,
        "user token must not reach baitai routes"
    );
}

#[tokio::test]
async fn demoted_worker_key_owner_cannot_read_a_claimed_private_source() {
    use sha2::Digest;

    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;
    let owner =
        sakka_db::test_support::api_token_by_hash(&state.pool, &crate::api::auth::sha256_hex(&raw))
            .await
            .unwrap()
            .unwrap()
            .user_id;
    // Keep another administrator so the role change is a permitted demotion.
    sakka_db::users::create(
        &state.pool,
        "spare-admin",
        "synthetic-hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let filename = "private-proof/flag.png";
    // The worker's owner reaches the private file through a write role.
    public_space(&state, filename).await;
    sakka_db::permissions::set(&state.pool, owner, "private-proof", "author")
        .await
        .unwrap();
    let bytes = b"synthetic private source";
    state
        .backend("local")
        .unwrap()
        .upload(filename, bytes, "image/png")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: filename.into(),
            content_type: "image/png".into(),
            size: bytes.len() as i64,
            sha256: sha2::Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            uploaded_at: 1,
            uploaded_by: Some(owner),
            backend: "local".into(),
            is_private: true,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let job_id = enqueue_bound(
        &state,
        filename,
        Some("private-proof"),
        "local",
        "avif",
        80,
        None,
    )
    .await
    .unwrap();
    let app = crate::api::router(state.clone());
    let authorization = format!("Bearer {raw}");
    let claim = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/baitai/jobs/next")
                .header("authorization", authorization.clone())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(claim.status(), StatusCode::OK);
    let claim_body = axum::body::to_bytes(claim.into_body(), 4096).await.unwrap();
    let claimed: NextJobResponse = serde_json::from_slice(&claim_body).unwrap();
    assert_eq!(claimed.job.unwrap().id, job_id);

    sakka_db::users::update_role(&state.pool, owner, sakka_db::users::Role::User)
        .await
        .unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/v1/baitai/jobs/{job_id}/source"))
                .header("authorization", authorization)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::UNAUTHORIZED,
        "demoting the key owner must revoke private source access"
    );
}

#[tokio::test]
async fn worker_plane_is_rate_limited_per_api_key() {
    // Baitai limits by API key (the token id), like an AI API. Prove: a key's
    // worker-plane calls pass up to the burst, then 429 with a Retry-After
    // header, and a DIFFERENT key has its own independent budget.
    let tmp = TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut st = crate::serve::test_app_state(tmp.path(), pool.clone()).await;
    // Deterministic bucket: burst 3, NO refill, so the 4th call on a key is
    // always throttled regardless of wall-clock timing during the test.
    st.baitai_api_limiter = mamori::rate_limit::TokenBucket::new(3, 0.0);
    let state = Arc::new(st);

    // Two baitai-scoped tokens = two API keys (same owner is irrelevant —
    // baitai is blind to the holder; the key is the unit).
    let h = crate::api::auth_core::hash_password("password12345").unwrap();
    let uid = sakka_db::users::create(&pool, "enc", &h, sakka_db::users::Role::Admin)
        .await
        .unwrap();
    sakka_db::api_tokens::create(
        &pool,
        uid,
        "k1",
        &crate::api::auth::sha256_hex("key-one"),
        "baitai",
        None,
    )
    .await
    .unwrap();
    sakka_db::api_tokens::create(
        &pool,
        uid,
        "k2",
        &crate::api::auth::sha256_hex("key-two"),
        "baitai",
        None,
    )
    .await
    .unwrap();

    let app = crate::api::router(state);
    let poll = |bearer: &str| {
        let app = app.clone();
        let auth = format!("Bearer {bearer}");
        async move {
            app.oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
        }
    };

    // key-one: 3 polls within the burst succeed (empty queue → 200, job:null).
    for i in 0..3 {
        let res = poll("key-one").await;
        assert_eq!(
            res.status(),
            StatusCode::OK,
            "poll {i} within burst should pass"
        );
    }
    // 4th poll on the same key is throttled, with a Retry-After header.
    let res = poll("key-one").await;
    assert_eq!(
        res.status(),
        StatusCode::TOO_MANY_REQUESTS,
        "over-budget key is throttled"
    );
    assert!(
        res.headers().get(axum::http::header::RETRY_AFTER).is_some(),
        "429 must advertise Retry-After so the worker backs off"
    );

    // key-two has its own bucket — unaffected by key-one exhausting its budget.
    let res = poll("key-two").await;
    assert_eq!(
        res.status(),
        StatusCode::OK,
        "a different API key has an independent budget"
    );
}
