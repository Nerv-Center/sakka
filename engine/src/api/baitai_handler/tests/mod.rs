use super::*;
use axum::body::Body;
use axum::http::Request;
use tempfile::TempDir;
use tower::ServiceExt; // oneshot

async fn state_with_baitai_token(tmp: &std::path::Path) -> (Arc<AppState>, String) {
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await);
    // Owner user + a baitai-scoped token.
    let hash = crate::api::auth_core::hash_password("password12345").unwrap();
    let uid =
        sakka_db::users::create(&pool, "encoder-owner", &hash, sakka_db::users::Role::Admin)
            .await
            .unwrap();
    let raw = "baitai-secret-token";
    let token_hash = crate::api::auth::sha256_hex(raw);
    sakka_db::api_tokens::create(&pool, uid, "encoder", &token_hash, "baitai", None)
        .await
        .unwrap();
    (state, raw.to_string())
}


mod authorization;
mod image;
mod video;
mod diagnostics;
mod blender;
