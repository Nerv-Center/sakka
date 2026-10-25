//! Public media, crawler and embedded CMS request handlers.

use crate::serve::*;

/// Wait for a shutdown signal (Ctrl+C or SIGTERM on Unix).
/// Once received, axum drains in-flight requests before stopping.
pub(super) async fn shutdown_signal() {
    use tokio::signal;

    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }

    tracing::info!("Shutdown signal received, draining in-flight requests...");
    crate::compiler_process::supervisor::shared().shutdown();
}

/// Dynamic robots.txt — generated from the `crawler.policy` DB setting.
pub(super) async fn serve_robots_txt(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> impl IntoResponse {
    let flags = resolve_crawler_flags(&state.pool).await;

    let base_url = SiteConfig::load(&state.project_dir)
        .map(|c| c.base_url)
        .unwrap_or_default();
    let base_url = base_url.trim_end_matches('/');

    let body = crawlers::generate_robots_txt(&flags, base_url);

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        body,
    )
}

/// Resolve crawler flags from DB, handling preset vs custom policies.
pub(super) async fn resolve_crawler_flags(pool: &db::Pool) -> CrawlerFlags {
    let policy_str = db::settings::crawler_policy(pool).await;
    let policy = CrawlerPolicy::from_str_lossy(&policy_str);
    if policy == CrawlerPolicy::Custom {
        let settings = db::settings::crawler_custom_flags(pool).await;
        CrawlerFlags::from_db_settings(&settings)
    } else {
        CrawlerFlags::from_policy(policy)
    }
}

/// Serve media files with content negotiation for optimized image variants.
///
/// When the browser sends `Accept: image/jxl`, serve the JPEG XL variant if
/// it exists.  Fall back to WebP if `Accept: image/webp`, then to the original.
/// Non-image files are served directly.  All image responses include
/// `Vary: Accept` so caches store each variant separately.
///
/// Cache-Control invariant: private files that pass the auth gate receive
/// `Cache-Control: private, no-store` so CDNs and reverse proxies cannot
/// cache the bytes and serve them to subsequent anonymous requesters.
/// Public-file responses carry no Cache-Control header here — the outer
/// middleware applies its `public, max-age=31536000, immutable` default.
pub(super) async fn serve_media(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    axum::extract::Path(path): axum::extract::Path<String>,
    req: Request,
) -> impl IntoResponse {
    use tokio::fs;

    let media_dir = state.project_dir.join("media");

    // URL paths use forward slashes only, on every host. Windows separators,
    // drive prefixes and filesystem aliases must not create different database
    // keys for the same bytes.
    if path.contains('\\')
        || path.contains(':')
        || path.contains('\0')
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return StatusCode::BAD_REQUEST.into_response();
    }

    // Direct access to the variants subdirectory is never needed by clients —
    // content negotiation serves variants via the canonical path. Blocking
    // direct .variants/ access closes a gate bypass: variant files have no
    // media row, so without this check the privacy gate would fall through.
    if path.split('/').any(|component| component == ".variants") {
        return StatusCode::NOT_FOUND.into_response();
    }

    let (Ok(file_path), Ok(canonical_media)) = tokio::join!(
        fs::canonicalize(media_dir.join(&path)),
        fs::canonicalize(&media_dir),
    ) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(relative) = file_path.strip_prefix(&canonical_media) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(relative) = relative.to_str() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // Canonical disk spelling also resolves Windows case and short-name
    // aliases before the case-sensitive ownership lookup.
    let path = relative.replace('\\', "/");
    if path
        .split('/')
        .any(|part| part.eq_ignore_ascii_case(".variants"))
    {
        return StatusCode::NOT_FOUND.into_response();
    }

    // Privacy gate: resolve variant paths back to their canonical original,
    // look up the media row, and block unauthorized access to private files.
    // Runs before any file I/O so no content leaks on a gate hit.
    // is_private_response is set when the gate passes for a private file so
    // that the response carries Cache-Control: private, no-store.
    let mut is_private_response = false;
    if let Some(scope) = media::scoped_prefix(&path) {
        let space = match sakka_db::spaces::get(&state.pool, scope).await {
            Ok(Some(space)) => space,
            Ok(None) => return StatusCode::NOT_FOUND.into_response(),
            Err(error) => {
                tracing::error!(%error, "could not verify media space privacy");
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
        };
        if !space.visibility.is_readable_without_role() {
            let Some(user) = crate::api::posts::try_extract_auth(&state, req.headers()).await
            else {
                return StatusCode::NOT_FOUND.into_response();
            };
            match sakka_db::permissions::has_any_role_in_space(&state.pool, user.id, scope).await {
                Ok(true) => is_private_response = true,
                Ok(false) => return StatusCode::NOT_FOUND.into_response(),
                Err(error) => {
                    tracing::error!(%error, "could not verify media space membership");
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
            }
        }
    }
    let candidates = media::canonical_filename_for_variant(&path);
    let mut version_names = candidates.clone();
    if !version_names.contains(&path) {
        version_names.push(path.clone());
    }
    let mut versions = Vec::new();
    for candidate in &version_names {
        match sakka_db::media::versions::get(&state.pool, candidate).await {
            Ok(version) => versions.push((candidate.clone(), version)),
            Err(error) => {
                tracing::error!(%error, "could not verify media version");
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
        }
    }
    for candidate in &candidates {
        match sakka_db::media::uploads::read_blocked(&state.pool, candidate).await {
            Ok(false) => {}
            Ok(true) => return StatusCode::NOT_FOUND.into_response(),
            Err(error) => {
                tracing::error!(%error, "could not verify media operation authority");
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
        }
        let row = match sakka_db::media::find(&state.pool, candidate).await {
            Ok(row) => row,
            Err(error) => {
                tracing::error!(%error, "could not verify media privacy");
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
        };
        if let Some(row) = row {
            // Only this backend's actual storage root can authorize local
            // bytes. A retained replica must not inherit another copy's
            // current visibility after migration or filename reuse.
            if state
                .backend(&row.backend)
                .and_then(|backend| backend.local_directory())
                != Some(media_dir.as_path())
            {
                return StatusCode::NOT_FOUND.into_response();
            }
            if row.is_private {
                let auth_user = crate::api::posts::try_extract_auth(&state, req.headers()).await;
                if !can_view_private_media(&state, auth_user.as_ref(), candidate, &row).await {
                    // 404, not 403 — no existence oracle.
                    return StatusCode::NOT_FOUND.into_response();
                }
                is_private_response = true;
            }
            break; // found the canonical row; gate passed
        }
    }

    // Deterministic request-local boundary for mutation/read regression tests.
    #[cfg(test)]
    if let Some((reached, release)) = req
        .extensions()
        .get::<(Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>)>()
    {
        reached.notify_one();
        release.notified().await;
    }

    // Parse Accept header for content negotiation
    let accept = req
        .headers()
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    // Content negotiation: serve the best format the browser accepts.
    // Priority: AVIF > WebP > JXL > original (AVIF has best compression
    // with broadest modern browser support; JXL has none).
    if media::convert::is_image_convertible(&path) {
        let variants = media::convert::image_variant_paths(&path);

        let candidates: &[(&str, &str, &str)] = &[
            ("image/avif", &variants.avif, "image/avif"),
            ("image/webp", &variants.webp, "image/webp"),
            ("image/jxl", &variants.jxl, "image/jxl"),
        ];

        for (accept_mime, variant_path, content_type) in candidates {
            if accept.contains(accept_mime) {
                let full_path = media_dir.join(variant_path);
                if let Ok(data) = fs::read(&full_path).await {
                    if !media_read_unchanged(&state.pool, &versions).await {
                        return StatusCode::NOT_FOUND.into_response();
                    }
                    let mut res = data.into_response();
                    res.headers_mut()
                        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
                    res.headers_mut()
                        .insert(header::VARY, HeaderValue::from_static("Accept"));
                    if is_private_response {
                        res.headers_mut().insert(
                            header::CACHE_CONTROL,
                            HeaderValue::from_static("private, no-store"),
                        );
                    }
                    return res;
                }
            }
        }
    }

    // Serve original file
    match fs::read(&file_path).await {
        Ok(data) => {
            if !media_read_unchanged(&state.pool, &versions).await {
                return StatusCode::NOT_FOUND.into_response();
            }
            let content_type = mime_guess::from_path(&file_path)
                .first_or_octet_stream()
                .to_string();
            let ct = HeaderValue::from_str(&content_type)
                .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
            let mut res = (StatusCode::OK, data).into_response();
            res.headers_mut().insert(header::CONTENT_TYPE, ct);
            if media::convert::is_image_convertible(&path) {
                res.headers_mut()
                    .insert(header::VARY, HeaderValue::from_static("Accept"));
            }
            if is_private_response {
                res.headers_mut().insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("private, no-store"),
                );
            }
            res
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn media_read_unchanged(
    pool: &sakka_db::Pool,
    versions: &[(String, Option<String>)],
) -> bool {
    for (filename, expected) in versions {
        match sakka_db::media::versions::get(pool, filename).await {
            Ok(current) if &current == expected => {}
            Ok(_) => return false,
            Err(error) => {
                tracing::error!(%error, "could not recheck media version");
                return false;
            }
        }
    }
    true
}

/// Check whether `auth_user` can fetch a private media file.
///
/// Decision table:
/// - File scoped to a private space → reader/author/editor/space-admin suffices.
/// - File scoped to a public space (manually marked private) → author/editor/space-admin only.
/// - Unscoped file → uploader only.
pub(crate) async fn can_view_private_media(
    state: &AppState,
    auth_user: Option<&crate::api::auth::AuthUser>,
    filename: &str,
    row: &sakka_db::media::MediaRow,
) -> bool {
    let Some(space_slug) = media::scoped_prefix(filename) else {
        // Unscoped: only the original uploader may fetch.
        return matches!(
            (auth_user, row.uploaded_by),
            (Some(u), Some(uid)) if u.id == uid,
        );
    };
    let space = match sakka_db::spaces::get(&state.pool, space_slug)
        .await
        .ok()
        .flatten()
    {
        Some(s) => s,
        None => return false,
    };
    let Some(u) = auth_user else {
        return false;
    };

    if !space.visibility.is_readable_without_role() {
        sakka_db::permissions::has_any_role_in_space(&state.pool, u.id, space_slug)
            .await
            .unwrap_or(false)
    } else {
        sakka_db::permissions::has_write_role_in_space(&state.pool, u.id, space_slug)
            .await
            .unwrap_or(false)
    }
}

/// Dedicated hidden-link trap. Traversal is an automation signal, not proof
/// of malicious intent. No standard protocol endpoint is used as a trap.
/// Only records + blocks when honeypot is active.
/// Inactive policies do not record visits.
pub(super) async fn honeypot_trap(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    axum::extract::ConnectInfo(addr): axum::extract::ConnectInfo<std::net::SocketAddr>,
    req: Request,
) -> impl IntoResponse {
    let flags = state.crawler_cache.read().await.flags;

    if !crawlers::honeypot_active(&flags) {
        // Innocuous response — don't reveal this is a trap
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            r#"{"user_agent":["prefetch"]}"#.to_string(),
        )
            .into_response();
    }

    // Record the resolved client IP (XFF-aware), not the proxy peer, so the
    // auto-block later matches the real client in the honeypot check.
    let ip = crate::api::client_ip::resolve(addr.ip(), req.headers()).to_string();
    let ua = req
        .headers()
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    tracing::warn!(ip = %ip, ua = %ua, "honeypot trap triggered — IP auto-blocked");

    // Record in DB (persistent across restarts)
    if let Err(error) = db::honeypot::record_hit(&state.pool, &ip, &ua).await {
        tracing::error!(%error, "could not persist honeypot hit");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    state
        .crawler_cache
        .write()
        .await
        .honeypot_ips
        .insert(ip.clone());

    // Audit log
    let detail = format!("honeypot: ip={ip} ua={ua}");
    let _ = db::audit::log(
        &state.pool,
        None,
        "crawler.honeypot_hit",
        None,
        None,
        Some(&detail),
        None,
    )
    .await;

    StatusCode::FORBIDDEN.into_response()
}

/// Tarpit: delay then serve garbage HTML with links to more fake pages.
/// Ties up the bot's connection for several seconds, then feeds it an
/// infinite-maze page full of nonsense text and links to more nonsense.
pub(super) async fn tarpit_response(path: &str) -> axum::response::Response {
    // Hold the connection open for 5–15 seconds (varies by path to
    // prevent bots from learning a fixed timeout pattern)
    let seed: u64 = path
        .bytes()
        .fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64));
    let delay_secs = 5 + (seed % 11); // 5–15 seconds
    tokio::time::sleep(Duration::from_secs(delay_secs)).await;

    let html = crawlers::tarpit_chunk(path);

    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response()
}

pub(super) async fn serve_cms(uri: Uri) -> impl IntoResponse {
    let raw = uri
        .path()
        .strip_prefix("/_kanri")
        .or_else(|| uri.path().strip_prefix("/invite"))
        .unwrap_or(uri.path());
    let path = raw.trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };

    // Hashed assets (assets/*) can be cached forever; index.html must not be cached
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };

    match CmsAssets::get(path) {
        Some(content) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, mime.as_ref()),
                    (header::CACHE_CONTROL, cache),
                ],
                content.data,
            )
                .into_response()
        }
        None => {
            // SPA fallback: serve index.html for client-side routing
            match CmsAssets::get("index.html") {
                Some(content) => (
                    StatusCode::OK,
                    [
                        (header::CONTENT_TYPE, "text/html"),
                        (header::CACHE_CONTROL, "no-cache"),
                    ],
                    content.data,
                )
                    .into_response(),
                None => StatusCode::NOT_FOUND.into_response(),
            }
        }
    }
}
