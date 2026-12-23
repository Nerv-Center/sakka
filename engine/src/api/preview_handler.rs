//! Theme editor preview: POST-then-GET with short-lived tokens.
//!
//! The editor loads draft HTML from a same-host URL so relative assets resolve.
//! CSP gives the document an opaque origin; scripts cannot access the editor's
//! document or storage. The transport is:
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

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;

use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::api::auth::{generate_token, sha256_hex};
use crate::serve::{AppState, PreviewPermit};

mod assets;
pub use assets::get_preview_asset;

const MAX_ENTRIES: usize = 50;
const MAX_USER_ENTRIES: usize = 5;
const TTL: Duration = Duration::from_secs(60);

/// A stored preview and its optional restricted section-page script policy.
/// Every preview has an opaque origin, including generic theme previews.
#[derive(Clone)]
pub struct PreviewEntry {
    pub html: String,
    pub created_at: Instant,
    owner_id: Option<i64>,
    script_sources: Option<Vec<String>>,
    assets: Option<assets::ThemeAssets>,
}

/// Trusted theme assets allowed in a section-page preview. Exact filenames
/// keep the default theme's shared `/static` directory from allowing custom.js.
pub(crate) fn section_preview_script_sources(
    base_url: &str,
    theme: &str,
    default_theme: &str,
) -> anyhow::Result<Vec<String>> {
    anyhow::ensure!(
        sakka_content::page_document::valid_identifier(theme),
        "Invalid preview theme"
    );
    let base = url::Url::parse(base_url)?;
    anyhow::ensure!(
        matches!(base.scheme(), "http" | "https")
            && base.host_str().is_some()
            && base.username().is_empty()
            && base.password().is_none()
            && base.query().is_none()
            && base.fragment().is_none(),
        "Invalid preview base URL"
    );
    // CSP source expressions must not contain directive separators or quotes.
    // These configured paths are trusted, but still need valid header syntax.
    anyhow::ensure!(
        !base
            .as_str()
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, ';' | '\'' | '"')),
        "Invalid preview base URL"
    );
    // Match the renderer's literal base URL concatenation, including an
    // existing trailing slash, then serialize each URL as the browser does.
    let base = base_url;
    let theme_path = if theme == default_theme {
        format!("{base}/static")
    } else {
        format!("{base}/static/themes/{theme}")
    };
    let mut sources: Vec<String> = [
        "theme-init.js",
        "theme.js",
        "components.js",
        "reveal.js",
        "sakka-effects.min.js",
        "sakka-cards.min.js",
        "backgrounds.js",
        "decorations.js",
        "highlight-cards.js",
        "bg-config.js",
        "deco-config.js",
    ]
    .into_iter()
    .map(|name| format!("{theme_path}/{name}"))
    .collect();
    // Child themes may reuse the shared native interaction assets rather
    // than provide copies in their own static directory.
    if theme != default_theme {
        for name in ["components.js", "reveal.js"] {
            sources.push(format!("{base}/static/{name}"));
        }
    }
    sources.push(format!("{base}/static/search.js"));
    sources
        .into_iter()
        .map(|source| Ok(url::Url::parse(&source)?.to_string()))
        .collect()
}

/// Store a section-page preview with only intentional inline scripts and the
/// renderer's explicit theme asset sources allowed to execute.
pub(crate) async fn store_section_preview_html(
    state: &Arc<AppState>,
    html: String,
    script_sources: Vec<String>,
    theme: &str,
    user: &AuthUser,
    sources: Arc<crate::mutation_store::ReadGate>,
    permit: Arc<PreviewPermit>,
) -> Result<String, ApiError> {
    store_section_preview_render(
        state,
        move || Ok(html),
        script_sources,
        theme,
        user,
        sources,
        permit,
    )
    .await
}

/// Capture assets before running a renderer that uses only frozen inputs.
pub(crate) async fn store_section_preview_render(
    state: &Arc<AppState>,
    render: impl FnOnce() -> anyhow::Result<String> + Send + 'static,
    script_sources: Vec<String>,
    theme: &str,
    user: &AuthUser,
    sources: Arc<crate::mutation_store::ReadGate>,
    permit: Arc<PreviewPermit>,
) -> Result<String, ApiError> {
    // Asset preparation spans several blocking file jobs. On disconnect let
    // it finish with its directory and slot, without starting another render.
    let assets = {
        let state = Arc::clone(state);
        let theme = theme.to_owned();
        let capture = Arc::clone(&permit);
        tokio::spawn(async move {
            let _permit = capture;
            assets::build_theme_assets(&state, &theme, sources).await
        })
        .await
        .map_err(|_| ApiError::internal("Preview task failed"))??
    };
    let capture = Arc::clone(&permit);
    let html = tokio::task::spawn_blocking(move || {
        let _permit = capture;
        render()
    })
    .await
    .map_err(|_| ApiError::internal("Preview task failed"))?
    .map_err(
        |error| match error.downcast::<crate::compiler_process::CompileError>() {
            Ok(error) => crate::api::build_handler::compiler_error(error),
            Err(error) => ApiError::from(error),
        },
    )?;
    let owner_id = (user.role != "admin").then_some(user.id);
    let (scripts, assets) = (Some(script_sources), Some(assets));
    store_preview_entry(state, html, scripts, assets, owner_id, Some(permit)).await
}

async fn store_preview_entry(
    state: &Arc<AppState>,
    html: String,
    script_sources: Option<Vec<String>>,
    assets: Option<assets::ThemeAssets>,
    owner_id: Option<i64>,
    permit: Option<Arc<PreviewPermit>>,
) -> Result<String, ApiError> {
    let addresses = crate::media_read::media_addresses(&state.project_dir).await?;
    let html =
        crate::media_read::finish_rendered_html(&state.pool, addresses, html, permit.clone())
            .await?;
    let raw = generate_token();
    let hash = sha256_hex(&raw);
    let expiry_hash = hash.clone();
    let now = Instant::now();

    {
        let mut store = state.preview_store.lock().await;
        // Lazy cleanup: sweep expired entries and cap size
        store.retain(|_, entry| now.duration_since(entry.created_at) < TTL);
        if let Some(owner_id) = owner_id {
            let owned = store
                .values()
                .filter(|entry| entry.owner_id == Some(owner_id))
                .count();
            if owned >= MAX_USER_ENTRIES {
                // A writer may refresh their own previews, never another user's.
                if let Some(oldest) = store
                    .iter()
                    .filter(|(_, entry)| entry.owner_id == Some(owner_id))
                    .min_by_key(|(_, entry)| entry.created_at)
                    .map(|(key, _)| key.clone())
                {
                    store.remove(&oldest);
                }
            } else if store.len() >= MAX_ENTRIES {
                return Err(ApiError::too_many_requests());
            }
        } else if store.len() >= MAX_ENTRIES {
            // Trusted server/admin previews retain the existing global cap.
            if let Some(oldest) = store
                .iter()
                .min_by_key(|(_, entry)| entry.created_at)
                .map(|(k, _)| k.clone())
            {
                store.remove(&oldest);
            }
        }
        store.insert(
            hash,
            PreviewEntry {
                html,
                created_at: now,
                owner_id,
                script_sources,
                assets,
            },
        );
    }

    // The store's lazy sweep alone can retain copied theme files indefinitely
    // on an idle server. Expire this entry even if no later request arrives.
    let preview_store = Arc::downgrade(&state.preview_store);
    tokio::spawn(async move {
        tokio::time::sleep(TTL).await;
        if let Some(store) = preview_store.upgrade() {
            store.lock().await.remove(&expiry_hash);
        }
    });

    Ok(raw)
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct StorePreviewResponse {
    pub token: String,
}

/// `POST /api/preview/html` — store preview HTML, return a short-lived token.
///
/// Requires a space write grant (protected router). Accepts JSON `{ "html": "..." }`.
pub async fn store_preview(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: axum::http::HeaderMap,
    Json(payload): Json<StorePayload>,
) -> Result<Json<StorePreviewResponse>, ApiError> {
    let (user, sources) = crate::api::mutation::read_for_request(&state, user, &headers).await?;
    // This allocates slots in the shared preview store. Accounts without an
    // editorial grant must not displace active editor previews.
    crate::api::require_any_space_writer(&state.pool, &user).await?;
    let assets = if let Some(theme) = payload.theme.as_deref() {
        assets::prepare_theme_assets(&state, &user, theme, sources).await?
    } else {
        None
    };
    let owner_id = (user.role != "admin").then_some(user.id);
    let raw = store_preview_entry(&state, payload.html, None, assets, owner_id, None).await?;
    Ok(Json(StorePreviewResponse { token: raw }))
}

/// `GET /api/preview/html/{token}` — serve stored HTML while the token lives.
///
/// No authentication required (the token itself is the auth; 60 s TTL).
/// Must NOT set restrictive X-Frame-Options since it loads in an iframe.
pub async fn get_preview(
    State(state): State<Arc<AppState>>,
    Path(token): Path<String>,
) -> impl IntoResponse {
    match lookup_preview(&state, &token).await {
        Some(entry) => {
            // Generate a per-request nonce for inline scripts instead of
            // blanket 'unsafe-inline'. Inject it into existing <script> tags.
            let nonce = generate_token();
            let storages = crate::serve::media_sources::for_pages(&state).await;
            let (body, csp) = render_preview_response(entry, &nonce, &token, &storages);
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE.as_str(), "text/html; charset=utf-8"),
                    (header::X_FRAME_OPTIONS.as_str(), "SAMEORIGIN"),
                    (header::CACHE_CONTROL.as_str(), "no-store"),
                    ("referrer-policy", "no-referrer"),
                    (header::CONTENT_SECURITY_POLICY.as_str(), &csp),
                ],
                body,
            )
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn lookup_preview(state: &AppState, token: &str) -> Option<PreviewEntry> {
    if token.len() > 128 {
        return None;
    }
    let hash = sha256_hex(token);
    let now = Instant::now();
    let mut store = state.preview_store.lock().await;
    match store.get(&hash) {
        Some(entry) if now.duration_since(entry.created_at) < TTL => Some(entry.clone()),
        Some(_) => {
            store.remove(&hash);
            None
        }
        None => None,
    }
}

/// The preview document and its content security policy. `storages` holds the
/// media sources from [`crate::serve::media_sources::for_pages`].
fn render_preview_response(
    entry: PreviewEntry,
    nonce: &str,
    token: &str,
    storages: &str,
) -> (String, String) {
    let theme_assets = entry.assets.clone();
    let (mut body, sources) = match entry.script_sources {
        Some(sources) => (
            entry
                .html
                .replace(
                    "<script data-sakka-preview-script>",
                    &format!("<script nonce=\"{nonce}\">"),
                )
                .replace(
                    "<script data-sakka-preview-script ",
                    &format!("<script nonce=\"{nonce}\" "),
                ),
            sources
                .into_iter()
                .map(|source| match &theme_assets {
                    Some(assets) => assets::rewrite_theme_url_value(&source, assets, token),
                    None => source,
                })
                .collect::<Vec<_>>()
                .join(" "),
        ),
        None => (
            entry
                .html
                .replace("<script>", &format!("<script nonce=\"{nonce}\">")),
            "'self'".into(),
        ),
    };
    if let Some(assets) = &theme_assets {
        body = assets::rewrite_theme_urls(&body, assets, token);
    }
    // Only successful preview responses can acknowledge this navigation. A
    // failed/expired token also fires iframe load, but has no readiness script.
    // The channel identifies a navigation, never a session or permission.
    let ready = format!(
        r#"<script nonce="{nonce}">(()=>{{
const channel=new URLSearchParams(location.hash.slice(1)).get('sakka-preview-channel');
if(!channel||!/^[0-9a-f]{{8}}-[0-9a-f]{{4}}-4[0-9a-f]{{3}}-[89ab][0-9a-f]{{3}}-[0-9a-f]{{12}}$/i.test(channel))return;
const ready=()=>parent.postMessage({{type:'sakka:preview-ready',channel}},'*');
if(document.readyState==='complete')ready();else window.addEventListener('load',ready,{{once:true}});
}})()</script>"#
    );
    let end = body.rfind("</body>").unwrap_or(body.len());
    body.insert_str(end, &ready);
    let csp = format!(
        "default-src 'self'; script-src {sources} 'nonce-{nonce}'; \
         frame-src 'self' https://www.youtube-nocookie.com; \
         style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; font-src 'self'"
    );
    let csp = if storages.is_empty() {
        csp
    } else {
        format!("{csp}; media-src 'self'{storages}")
    };
    // Origin isolation for EVERY preview, generic included. A nonce authorizes
    // script execution but does not isolate origin: without sandbox, a stored
    // preview script runs same-origin with the visitor's authority.
    let csp = format!("{csp}; sandbox allow-scripts; object-src 'none'; base-uri 'none'");
    (body, csp)
}

#[derive(serde::Deserialize)]
pub struct StorePayload {
    pub html: String,
    #[serde(default)]
    pub theme: Option<String>,
}

#[cfg(test)]
mod tests;
