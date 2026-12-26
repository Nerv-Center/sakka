use super::*;
use axum::body::Body;
use axum::http::Request;
use tempfile::TempDir;
use tower::ServiceExt; // oneshot

async fn enqueue_bound(
    state: &Arc<AppState>,
    filename: &str,
    space: Option<&str>,
    backend: &str,
    kind: &str,
    quality: i64,
    params: Option<&str>,
) -> anyhow::Result<i64> {
    public_space(state, filename).await;
    let Some(parsed) = JobKind::parse(kind).filter(|_| !is_unsafe_media_filename(filename)) else {
        // A row the worker can reach, so the claim reaches the check under test.
        public_media(state, filename, backend).await;
        return sakka_db::test_support::baitai_jobs::enqueue(
            &state.pool,
            filename,
            space,
            backend,
            kind,
            quality,
            params,
        )
        .await;
    };
    let row = if let Some(row) = sakka_db::media::find(&state.pool, filename).await? {
        row
    } else {
        use sha2::Digest;
        let bytes = state.backend(backend).unwrap().get(filename).await?;
        let row = sakka_db::media::MediaRow {
            filename: filename.into(),
            content_type: "application/octet-stream".into(),
            size: bytes.len() as i64,
            sha256: sha2::Sha256::digest(&bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            uploaded_at: 1,
            uploaded_by: None,
            backend: backend.into(),
            is_private: false,
            probe_json: None,
        };
        sakka_db::media::upsert(&state.pool, &row).await?;
        row
    };
    crate::api::baitai_submit::submit_system(state, &row, parsed, quality, params).await
}

/// A worker reaches a scoped file only through a space that exists: make the
/// file's space, public, unless the test already did.
async fn public_space(state: &AppState, filename: &str) {
    if let Some(space) = sakka_content::media_scope::scoped_prefix(filename) {
        sqlx::query(
            "INSERT INTO spaces (slug, name, visibility) VALUES ($1, $1, 'public')
             ON CONFLICT DO NOTHING",
        )
        .bind(space)
        .execute(&state.pool)
        .await
        .unwrap();
    }
}

/// A public media row for `filename`, whose bytes the test may never upload.
async fn public_media(state: &AppState, filename: &str, backend: &str) {
    let row = sakka_db::media::MediaRow {
        filename: filename.into(),
        content_type: "image/png".into(),
        size: 1,
        sha256: "a".repeat(64),
        uploaded_at: 1,
        uploaded_by: None,
        backend: backend.into(),
        is_private: false,
        probe_json: None,
    };
    sakka_db::media::upsert(&state.pool, &row).await.unwrap();
}

async fn state_with_baitai_token(tmp: &std::path::Path) -> (Arc<AppState>, String) {
    std::fs::write(
        tmp.join("sakka.toml"),
        "title = 'Baitai test'\nbase_url = ''\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await);
    // Owner user + a baitai-scoped token.
    let hash = crate::api::auth_core::hash_password("password12345").unwrap();
    let uid = sakka_db::users::create(&pool, "encoder-owner", &hash, sakka_db::users::Role::Admin)
        .await
        .unwrap();
    let raw = "baitai-secret-token";
    let token_hash = crate::api::auth::sha256_hex(raw);
    sakka_db::api_tokens::create(&pool, uid, "encoder", &token_hash, "baitai", None)
        .await
        .unwrap();
    (state, raw.to_string())
}

async fn claim_token_for(state: &Arc<AppState>, id: i64) -> String {
    sakka_db::baitai_jobs::get(&state.pool, id)
        .await
        .unwrap()
        .unwrap()
        .claim_token
        .unwrap()
}

mod authorization;
mod blender;
mod diagnostics;
mod image;
mod refused_output;
mod video;
