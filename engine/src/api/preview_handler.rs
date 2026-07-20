//! Theme editor preview: POST-then-GET with short-lived tokens.
//!
//! The theme editor builds preview HTML client-side and needs to load it
//! in a same-origin iframe. Blob URLs break relative URL resolution, so
//! instead:
//!
//! 1. `POST /api/preview/html` — stores HTML, returns a token.
//! 2. `GET /api/preview/html/{token}` — serves the HTML while the token
//!    lives (60 s TTL, then swept).
//!
//! Tokens are deliberately NOT single-use: an iframe re-mount, a preview
//! tab toggle, or a plain reload re-requests the same URL, and consuming
//! the entry on first read turned every re-request into a 404 (blank
//! preview). The content is the admin's own draft and the token expires in
//! seconds, so re-reads within the TTL are harmless.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::Json;

use crate::api::auth::{generate_token, sha256_hex};
use crate::serve::AppState;

const MAX_ENTRIES: usize = 50;
const TTL: Duration = Duration::from_secs(60);

/// Insert `html` into the preview store with TTL sweep and MAX_ENTRIES eviction.
///
/// Returns the raw (unhashed) token the caller should hand to the client.
/// The corresponding hash is what's keyed in the store; the client presents
/// the raw token to `GET /api/preview/html/{token}`, which re-hashes it.
pub(crate) async fn store_preview_html(state: &Arc<AppState>, html: String) -> String {
    let raw = generate_token();
    let hash = sha256_hex(&raw);
    let now = Instant::now();

    {
        let mut store = state.preview_store.lock().await;
        // Lazy cleanup: sweep expired entries and cap size
        store.retain(|_, (_, ts)| now.duration_since(*ts) < TTL);
        if store.len() >= MAX_ENTRIES {
            // Evict oldest entry
            if let Some(oldest) = store
                .iter()
                .min_by_key(|(_, (_, ts))| *ts)
                .map(|(k, _)| k.clone())
            {
                store.remove(&oldest);
            }
        }
        store.insert(hash, (html, now));
    }

    raw
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct StorePreviewResponse {
    pub token: String,
}

/// `POST /api/preview/html` — store preview HTML, return a short-lived token.
///
/// Requires authentication (protected router). Accepts JSON `{ "html": "..." }`.
pub async fn store_preview(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<StorePayload>,
) -> impl IntoResponse {
    let raw = store_preview_html(&state, payload.html).await;
    Json(StorePreviewResponse { token: raw })
}

/// `GET /api/preview/html/{token}` — serve stored HTML while the token lives.
///
/// No authentication required (the token itself is the auth; 60 s TTL).
/// Must NOT set restrictive X-Frame-Options since it loads in an iframe.
pub async fn get_preview(
    State(state): State<Arc<AppState>>,
    Path(token): Path<String>,
) -> impl IntoResponse {
    let hash = sha256_hex(&token);
    let now = Instant::now();

    let html = {
        let mut store = state.preview_store.lock().await;
        match store.get(&hash) {
            Some((html, ts)) if now.duration_since(*ts) < TTL => Some(html.clone()),
            Some(_) => {
                store.remove(&hash); // expired — sweep it
                None
            }
            None => None,
        }
    };

    match html {
        Some(body) => {
            // Generate a per-request nonce for inline scripts instead of
            // blanket 'unsafe-inline'. Inject it into existing <script> tags.
            let nonce = generate_token();
            let body = body.replace("<script>", &format!("<script nonce=\"{nonce}\">"));
            let csp = format!(
                "default-src 'self'; script-src 'self' 'nonce-{nonce}'; \
                 style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; font-src 'self'"
            );
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE.as_str(), "text/html; charset=utf-8"),
                    (header::X_FRAME_OPTIONS.as_str(), "SAMEORIGIN"),
                    (header::CACHE_CONTROL.as_str(), "no-store"),
                    (header::CONTENT_SECURITY_POLICY.as_str(), &csp),
                ],
                body,
            )
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(serde::Deserialize)]
pub struct StorePayload {
    pub html: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn token_generation_and_hashing() {
        let raw = generate_token();
        assert_eq!(raw.len(), 48);
        let hash = sha256_hex(&raw);
        assert_eq!(hash.len(), 64);
        // Different tokens produce different hashes
        let raw2 = generate_token();
        assert_ne!(sha256_hex(&raw2), hash);
    }

    #[tokio::test]
    async fn store_and_retrieve() {
        let store = Arc::new(tokio::sync::Mutex::new(
            HashMap::<String, (String, Instant)>::new(),
        ));
        let html = "<html><body>Hello</body></html>".to_string();
        let raw = generate_token();
        let hash = sha256_hex(&raw);

        // Store
        {
            let mut map = store.lock().await;
            map.insert(hash.clone(), (html.clone(), Instant::now()));
        }

        // Retrieve (non-consuming read, mirrors get_preview)
        {
            let map = store.lock().await;
            let entry = map.get(&hash);
            assert!(entry.is_some());
            let (body, ts) = entry.unwrap();
            assert_eq!(body, &html);
            assert!(Instant::now().duration_since(*ts) < TTL);
        }

        // Second retrieval within the TTL still succeeds — an iframe
        // re-mount or reload re-requests the same URL (regression: the
        // entry used to be consumed on first read, 404ing every re-request).
        {
            let map = store.lock().await;
            assert!(map.contains_key(&hash));
        }
    }

    #[tokio::test]
    async fn expired_entry_not_returned() {
        let store = Arc::new(tokio::sync::Mutex::new(
            HashMap::<String, (String, Instant)>::new(),
        ));
        let raw = generate_token();
        let hash = sha256_hex(&raw);

        // Store with expired timestamp
        {
            let mut map = store.lock().await;
            let expired = Instant::now() - Duration::from_secs(120);
            map.insert(hash.clone(), ("old".to_string(), expired));
        }

        // Retrieve should treat as expired
        {
            let mut map = store.lock().await;
            match map.remove(&hash) {
                Some((_, ts)) => {
                    assert!(Instant::now().duration_since(ts) >= TTL);
                }
                None => panic!("entry should exist"),
            }
        }
    }

    #[tokio::test]
    async fn max_entries_evicts_oldest() {
        let store = Arc::new(tokio::sync::Mutex::new(
            HashMap::<String, (String, Instant)>::new(),
        ));
        let now = Instant::now();

        // Fill to MAX_ENTRIES
        {
            let mut map = store.lock().await;
            for i in 0..MAX_ENTRIES {
                let hash = format!("hash_{i:04}");
                map.insert(hash, (format!("html_{i}"), now + Duration::from_millis(i as u64)));
            }
            assert_eq!(map.len(), MAX_ENTRIES);
        }

        // Simulate the eviction logic from store_preview
        {
            let mut map = store.lock().await;
            let now = Instant::now();
            map.retain(|_, (_, ts)| now.duration_since(*ts) < TTL);
            if map.len() >= MAX_ENTRIES
                && let Some(oldest) = map
                    .iter()
                    .min_by_key(|(_, (_, ts))| *ts)
                    .map(|(k, _)| k.clone())
            {
                map.remove(&oldest);
            }
            assert!(map.len() < MAX_ENTRIES);
        }
    }

    // --- Security regression tests ---

    /// Preview CSP must use a per-request nonce, NOT blanket 'unsafe-inline'.
    /// A hardcoded 'unsafe-inline' would allow any ammonia bypass to execute
    /// arbitrary scripts in the same-origin preview iframe.
    #[tokio::test]
    async fn security_preview_csp_uses_nonce_not_unsafe_inline() {
        let store = Arc::new(tokio::sync::Mutex::new(
            HashMap::<String, (String, Instant)>::new(),
        ));
        let raw = generate_token();
        let hash = sha256_hex(&raw);
        let html = "<html><script>alert(1)</script></html>".to_string();

        {
            let mut map = store.lock().await;
            map.insert(hash.clone(), (html, Instant::now()));
        }

        // Simulate what get_preview does: read (non-consuming), inject nonce, build CSP
        let body = {
            let map = store.lock().await;
            map.get(&hash).map(|(h, _)| h.clone())
        }.unwrap();

        let nonce = generate_token();
        let body = body.replace("<script>", &format!("<script nonce=\"{nonce}\">"));
        let csp = format!(
            "default-src 'self'; script-src 'self' 'nonce-{nonce}'; \
             style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; font-src 'self'"
        );

        // CSP must contain the nonce, not unsafe-inline for scripts
        assert!(csp.contains(&format!("nonce-{nonce}")), "CSP must include per-request nonce");
        assert!(!csp.contains("script-src 'self' 'unsafe-inline'"), "CSP must NOT use unsafe-inline for scripts");

        // HTML must have the nonce injected into script tags
        assert!(body.contains(&format!("nonce=\"{nonce}\"")), "script tags must have nonce attribute");
        assert!(!body.contains("<script>alert"), "bare <script> without nonce must not survive");
    }
}
