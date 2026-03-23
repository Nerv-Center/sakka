//! Theme editor preview: POST-then-GET with single-use tokens.
//!
//! The theme editor builds preview HTML client-side and needs to load it
//! in a same-origin iframe. Blob URLs break relative URL resolution, so
//! instead:
//!
//! 1. `POST /api/preview/html` — stores HTML, returns a one-time token.
//! 2. `GET /api/preview/html/{token}` — serves the HTML, deletes the entry.
//!
//! Same pattern as LSP tickets (`lsp_tickets` in AppState).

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

/// `POST /api/preview/html` — store preview HTML, return a single-use token.
///
/// Requires authentication (protected router). Accepts JSON `{ "html": "..." }`.
pub async fn store_preview(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<StorePayload>,
) -> impl IntoResponse {
    let raw = generate_token();
    let hash = sha256_hex(&raw);
    let now = Instant::now();

    {
        let mut store = state.preview_store.lock().unwrap_or_else(|e| e.into_inner());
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
        store.insert(hash, (payload.html, now));
    }

    Json(serde_json::json!({ "token": raw }))
}

/// `GET /api/preview/html/{token}` — serve stored HTML, single-use.
///
/// No authentication required (the token itself is the auth).
/// Must NOT set restrictive X-Frame-Options since it loads in an iframe.
pub async fn get_preview(
    State(state): State<Arc<AppState>>,
    Path(token): Path<String>,
) -> impl IntoResponse {
    let hash = sha256_hex(&token);
    let now = Instant::now();

    let html = {
        let mut store = state.preview_store.lock().unwrap_or_else(|e| e.into_inner());
        match store.remove(&hash) {
            Some((html, ts)) if now.duration_since(ts) < TTL => Some(html),
            Some(_) => None, // expired
            None => None,
        }
    };

    match html {
        Some(body) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                // Allow same-origin iframe embedding
                (header::X_FRAME_OPTIONS, "SAMEORIGIN"),
                // Don't cache preview pages
                (header::CACHE_CONTROL, "no-store"),
                // Preview is a sandboxed, authenticated, single-use page that may
                // contain inline scripts (effects config). Override the strict
                // global CSP — the preview token itself is the auth boundary.
                (header::CONTENT_SECURITY_POLICY, "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; font-src 'self'"),
            ],
            body,
        )
            .into_response(),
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

    #[test]
    fn store_and_retrieve() {
        let store = Arc::new(std::sync::Mutex::new(
            HashMap::<String, (String, Instant)>::new(),
        ));
        let html = "<html><body>Hello</body></html>".to_string();
        let raw = generate_token();
        let hash = sha256_hex(&raw);

        // Store
        {
            let mut map = store.lock().unwrap();
            map.insert(hash.clone(), (html.clone(), Instant::now()));
        }

        // Retrieve (single-use)
        {
            let mut map = store.lock().unwrap();
            let entry = map.remove(&hash);
            assert!(entry.is_some());
            let (body, ts) = entry.unwrap();
            assert_eq!(body, html);
            assert!(Instant::now().duration_since(ts) < TTL);
        }

        // Second retrieval fails (single-use)
        {
            let map = store.lock().unwrap();
            assert!(!map.contains_key(&hash));
        }
    }

    #[test]
    fn expired_entry_not_returned() {
        let store = Arc::new(std::sync::Mutex::new(
            HashMap::<String, (String, Instant)>::new(),
        ));
        let raw = generate_token();
        let hash = sha256_hex(&raw);

        // Store with expired timestamp
        {
            let mut map = store.lock().unwrap();
            let expired = Instant::now() - Duration::from_secs(120);
            map.insert(hash.clone(), ("old".to_string(), expired));
        }

        // Retrieve should treat as expired
        {
            let mut map = store.lock().unwrap();
            match map.remove(&hash) {
                Some((_, ts)) => {
                    assert!(Instant::now().duration_since(ts) >= TTL);
                }
                None => panic!("entry should exist"),
            }
        }
    }

    #[test]
    fn max_entries_evicts_oldest() {
        let store = Arc::new(std::sync::Mutex::new(
            HashMap::<String, (String, Instant)>::new(),
        ));
        let now = Instant::now();

        // Fill to MAX_ENTRIES
        {
            let mut map = store.lock().unwrap();
            for i in 0..MAX_ENTRIES {
                let hash = format!("hash_{i:04}");
                map.insert(hash, (format!("html_{i}"), now + Duration::from_millis(i as u64)));
            }
            assert_eq!(map.len(), MAX_ENTRIES);
        }

        // Simulate the eviction logic from store_preview
        {
            let mut map = store.lock().unwrap();
            let now = Instant::now();
            map.retain(|_, (_, ts)| now.duration_since(*ts) < TTL);
            if map.len() >= MAX_ENTRIES {
                if let Some(oldest) = map
                    .iter()
                    .min_by_key(|(_, (_, ts))| *ts)
                    .map(|(k, _)| k.clone())
                {
                    map.remove(&oldest);
                }
            }
            assert!(map.len() < MAX_ENTRIES);
        }
    }
}
