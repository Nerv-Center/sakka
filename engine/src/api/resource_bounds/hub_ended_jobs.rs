//! Ended encode jobs are kept per creator up to
//! `MAX_TERMINAL_JOBS_PER_CREATOR`. A job sent to a remote hub ends on
//! another path than a local one: through it a submit key must not keep more.

use super::support::{Instance, send};
use axum::body::Body;
use axum::http::Request;
use sakka_db::baitai_jobs::MAX_TERMINAL_JOBS_PER_CREATOR;

const MEDIA: &str = "rb-hub-source.png";
/// Submits sent once the key already holds the most ended jobs kept.
const SUBMITS: i64 = 8;
const RAW_KEY: &str = "rb-submit-key";

/// The error a job gets when the hub does not accept it, `baitai_submit::submit`.
const HUB_REFUSED: &str = "the hub did not accept the job";
/// A hub address nothing listens on, so every dispatch fails.
const CLOSED_HUB: &str = "http://127.0.0.1:9";

async fn ended_jobs(pool: &sakka_db::Pool, key: i64) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM baitai_jobs \
         WHERE created_by_key = $1 AND status IN ('done', 'failed', 'canceled')",
    )
    .bind(key)
    .fetch_one(pool)
    .await
    .expect("count ended jobs")
}

#[tokio::test]
async fn jobs_the_hub_refused_are_kept_no_longer_than_local_ones() {
    let instance = Instance::build_with(|state| {
        state.baitai_hub_url = Some(CLOSED_HUB.into());
        state.baitai_submit_key = Some("rb-hub-key".into());
    })
    .await;
    let pool = &instance.state.pool;
    let key = sakka_db::baitai_api_keys::create_submit(
        pool,
        &crate::api::auth::sha256_hex(RAW_KEY),
        "sakka",
        sakka_db::baitai_api_keys::SubmitScope {
            owner_user_id: instance.author_id,
            spaces: &[],
            space_scope: sakka_db::baitai_api_keys::SpaceScope::Listed,
            instance_media: true,
        },
    )
    .await
    .expect("submit key");
    instance
        .seed_media(MEDIA, b"not decoded", "image/png")
        .await;
    for _ in 0..MAX_TERMINAL_JOBS_PER_CREATOR {
        sakka_db::test_support::baitai_jobs::enqueue_for_key(pool, MEDIA, key)
            .await
            .expect("seed job");
    }
    sqlx::query(
        "UPDATE baitai_jobs SET status = 'failed', completed_at = 1 WHERE created_by_key = $1",
    )
    .bind(key)
    .execute(pool)
    .await
    .expect("end seeded jobs");

    for _ in 0..SUBMITS {
        let answer = send(
            &instance.app,
            Request::builder()
                .method("POST")
                .uri("/v1/baitai/submit")
                .header("authorization", format!("Bearer {RAW_KEY}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "kind": "avif", "media_filename": MEDIA,
                        "space": null, "backend": null, "params": null,
                    })
                    .to_string(),
                ))
                .expect("submit request"),
        )
        .await;
        assert!(
            answer.status.is_server_error(),
            "a closed hub refuses the job: {answer:?}"
        );
    }
    let refused: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM baitai_jobs \
         WHERE created_by_key = $1 AND status = 'failed' AND last_error = $2",
    )
    .bind(key)
    .bind(HUB_REFUSED)
    .fetch_one(pool)
    .await
    .expect("count refused jobs");
    assert_eq!(
        refused, SUBMITS,
        "each submit was admitted, then refused by the hub"
    );
    let kept = ended_jobs(pool, key).await;
    assert!(
        kept <= MAX_TERMINAL_JOBS_PER_CREATOR,
        "{kept} ended jobs kept for one submit key, ceiling {MAX_TERMINAL_JOBS_PER_CREATOR}"
    );
}
