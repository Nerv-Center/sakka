//! Public media, crawler and embedded CMS request handlers.

use crate::serve::*;

/// Wait for a shutdown signal (Ctrl+C or SIGTERM on Unix).
/// Once received, the server finishes in-flight requests until its shutdown
/// deadline and then drops the connections still open.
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
    crate::compiler_process::supervisor::svg_validator().shutdown();
    crate::compiler_process::supervisor::raster_uploads().shutdown();
    crate::compiler_process::supervisor::card_renderer().shutdown();
}

/// Dynamic robots.txt — generated from the `crawler.policy` DB setting.
pub(super) async fn serve_robots_txt(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> impl IntoResponse {
    let flags = resolve_crawler_flags(&state.pool).await;

    let base_url = crate::site_config::load(&state.project_dir)
        .await
        .map(|c| c.base_url)
        .unwrap_or_default();
    let base_url = base_url.trim_end_matches('/');

    let body = crawlers::generate_robots_txt(&flags, base_url, crate::CRAWLER_TRAP_PATH);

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
/// `Vary: Accept` so caches store each variant separately. A `Range` header
/// gets that part of the file, which players ask for to seek in a video.
///
/// A file on a remote storage passes the same checks and is answered with a
/// redirect to that storage: a signed address for a private file or a storage
/// without a public address, the public address for any other.
///
/// Of the files in `.variants` folders only a video's thumbnail and finished
/// encodes have an address here. The video decides who may read them.
///
/// Cache-Control invariant: private files that pass the auth gate receive
/// `Cache-Control: private, no-store` so CDNs and reverse proxies cannot
/// cache the bytes and serve them to subsequent anonymous requesters.
/// Public-file responses carry no Cache-Control header here — the outer
/// middleware applies `public, no-cache` so a later privacy change takes effect.
pub(super) async fn serve_media(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    axum::extract::Path(path): axum::extract::Path<String>,
    req: Request,
) -> impl IntoResponse {
    let media_dir = state.project_dir.join("media");

    let made_from_video = crate::serve::video_files::VideoFile::parse(&path);
    let (path, file_path) = if let Some(file) = &made_from_video {
        let stored = crate::media_read::resolve_variant(media_dir.clone(), file.name.clone()).await;
        (file.original.clone(), stored)
    } else {
        match crate::media_read::resolve_async(media_dir.clone(), path.clone()).await {
            Ok(resolved) => (resolved.name, Some(resolved.path)),
            Err(crate::media_read::ResolveError::InvalidName) => {
                return StatusCode::BAD_REQUEST.into_response();
            }
            // A file on a remote storage has no copy here.
            Err(crate::media_read::ResolveError::NotFound)
                if crate::media_read::validate_name(&path).is_ok() =>
            {
                (path, None)
            }
            Err(_) => return StatusCode::NOT_FOUND.into_response(),
        }
    };

    // Privacy gate: resolve variant paths back to their canonical original,
    // look up the media row, and block unauthorized access to private files.
    // Runs before any file I/O so no content leaks on a gate hit.
    // is_private_response is set when the gate passes for a private file so
    // that the response carries Cache-Control: private, no-store.
    let mut is_private_response = false;
    let mut facts = crate::media_read::NameFacts::new(&state.local_media_backends);
    if let Err(error) = facts.load_space(&state.pool, &path).await {
        tracing::error!(%error, "could not verify media space privacy");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    match crate::media_read::space_requirement(&path, &facts) {
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Some(scope)) => {
            let Some(user) = crate::api::posts::try_extract_auth(
                &state,
                crate::api::request_origin(req.extensions()),
                req.headers(),
            )
            .await
            else {
                return StatusCode::NOT_FOUND.into_response();
            };
            match sakka_db::permissions::has_any_role_in_space(&state.pool, user.id, &scope).await {
                Ok(true) => is_private_response = true,
                Ok(false) => return StatusCode::NOT_FOUND.into_response(),
                Err(error) => {
                    tracing::error!(%error, "could not verify media space membership");
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
            }
        }
        Ok(None) => {}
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
    if let Err(error) = facts.load_rows(&state.pool, &path).await {
        tracing::error!(%error, "could not verify media privacy");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let remote = facts
        .selected_row()
        .filter(|row| !state.local_media_backends.contains(&row.backend));
    let requirement = if remote.is_some() {
        crate::media_read::remote_row_requirement(&path, &facts)
    } else {
        crate::media_read::row_requirement(&path, &facts)
    };
    match requirement {
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Some(candidate)) => {
            let Some(row) = facts.media_row(&candidate) else {
                return StatusCode::NOT_FOUND.into_response();
            };
            if row.is_private {
                let auth_user = crate::api::posts::try_extract_auth(
                    &state,
                    crate::api::request_origin(req.extensions()),
                    req.headers(),
                )
                .await;
                if !crate::api::access::can_view_private_media(
                    &state,
                    auth_user.as_ref(),
                    &candidate,
                    row,
                )
                .await
                {
                    // 404, not 403 — no existence oracle.
                    return StatusCode::NOT_FOUND.into_response();
                }
                is_private_response = true;
            }
        }
        Ok(None) => {}
    }

    if let Some(file) = &made_from_video {
        if facts.media_row(&path).is_none() {
            return StatusCode::NOT_FOUND.into_response();
        }
        // After the versions were read, so a video that changes from here on
        // is refused below.
        match file.is_current(&state.pool).await {
            Ok(true) => {}
            Ok(false) => return StatusCode::NOT_FOUND.into_response(),
            Err(error) => {
                tracing::error!(%error, "could not look up the encodes of a video");
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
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

    if let Some(row) = remote {
        // The row of another file, which `path` may be a variant of, says
        // nothing about an object called `path`.
        if row.filename != path {
            return StatusCode::NOT_FOUND.into_response();
        }
        let name = made_from_video
            .as_ref()
            .map_or(&row.filename, |file| &file.name);
        let redirect = storage_redirect(&state, &row.backend, name, is_private_response).await;
        if !media_read_unchanged(&state.pool, &versions).await {
            return StatusCode::NOT_FOUND.into_response();
        }
        return redirect.unwrap_or_else(|| StatusCode::NOT_FOUND.into_response());
    }
    let Some(file_path) = file_path else {
        return StatusCode::NOT_FOUND.into_response();
    };

    // Parse Accept header for content negotiation
    let accept = req
        .headers()
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    // Content negotiation: serve the best format the browser accepts.
    // Priority: AVIF > WebP > JXL > original (AVIF has best compression
    // with broadest modern browser support; JXL has none).
    let is_convertible = baitai_media::is_image_convertible(&path);
    let mut found = None;
    if is_convertible {
        let variants = media::variants::image_variant_paths(&path);
        for (content_type, variant_path) in [
            ("image/avif", &variants.avif),
            ("image/webp", &variants.webp),
            ("image/jxl", &variants.jxl),
        ] {
            if accept.contains(content_type)
                && let Some(response) =
                    stored_file(&media_dir.join(variant_path), req.method(), req.headers()).await
            {
                found = Some((response, HeaderValue::from_static(content_type)));
                break;
            }
        }
    }
    if found.is_none() {
        let content_type = mime_guess::from_path(&file_path)
            .first_or_octet_stream()
            .to_string();
        let content_type = HeaderValue::from_str(&content_type)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
        found = stored_file(&file_path, req.method(), req.headers())
            .await
            .map(|response| (response, content_type));
    }
    let Some((mut response, content_type)) = found else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // After the file was opened: a stored file is replaced, never written
    // over, so what is sent stays the version that was checked.
    if !media_read_unchanged(&state.pool, &versions).await {
        return StatusCode::NOT_FOUND.into_response();
    }
    let headers = response.headers_mut();
    if can_run_scripts(&content_type) {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(STORED_DOCUMENT_CSP),
        );
    }
    headers.insert(header::CONTENT_TYPE, content_type);
    if is_convertible {
        headers.insert(header::VARY, HeaderValue::from_static("Accept"));
    }
    if is_private_response {
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
    }
    response
}

/// The policy for a stored drawing or document that a reader opens by itself.
/// It keeps its styles and embedded pictures, and runs no script even when the
/// site's own policy allows scripts in pages.
const STORED_DOCUMENT_CSP: &str =
    "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:";

/// Whether a browser runs the scripts in a file of this type: HTML, and XML
/// such as SVG.
fn can_run_scripts(content_type: &HeaderValue) -> bool {
    content_type
        .to_str()
        .is_ok_and(|kind| kind.contains("html") || kind.contains("xml"))
}

/// The file at `path`, or the part of it that a `Range` header asks for.
/// `None` when there is no such file.
///
/// The answer names no time and no tag of the file, and conditions in the
/// request are not looked at. A moved file keeps its time, so a browser could
/// be told that its copy of the file that had this address before is current.
async fn stored_file(
    path: &std::path::Path,
    method: &axum::http::Method,
    headers: &axum::http::HeaderMap,
) -> Option<axum::response::Response> {
    use tower::ServiceExt;
    use tower_http::services::ServeFile;

    if !tokio::fs::metadata(path).await.ok()?.is_file() {
        return None;
    }
    let mut request = Request::new(axum::body::Body::empty());
    *request.method_mut() = method.clone();
    // The whole file answers a request for several parts, and one for a part
    // of a copy with a tag or time that this never gave out.
    if let Some(range) = headers.get(header::RANGE)
        && !headers.contains_key(header::IF_RANGE)
        && range
            .to_str()
            .is_ok_and(|range| range.starts_with("bytes=") && !range.contains(','))
    {
        request.headers_mut().insert(header::RANGE, range.clone());
    }
    let mut response = ServeFile::new(path).oneshot(request).await.ok()?;
    if !matches!(
        response.status(),
        StatusCode::OK | StatusCode::PARTIAL_CONTENT | StatusCode::RANGE_NOT_SATISFIABLE
    ) {
        return None;
    }
    response.headers_mut().remove(header::LAST_MODIFIED);
    response.headers_mut().remove(header::ETAG);
    Some(response.into_response())
}

/// The redirect to the file `name` on the storage `backend`, for a reader who
/// may see it. `None` when the storage has no running client or gives no address.
async fn storage_redirect(
    state: &AppState,
    backend: &str,
    name: &str,
    is_private: bool,
) -> Option<axum::response::Response> {
    let storage = state.backend(backend)?;
    let public = if is_private {
        None
    } else {
        let config = match crate::site_config::load(&state.project_dir).await {
            Ok(config) => config,
            Err(error) => {
                tracing::error!(%error, "could not read the media storage address");
                return None;
            }
        };
        // `/media`, the base of a storage without a public address, is no
        // URL.
        url::Url::parse(&config.media.backend_base_url(backend)).ok()
    };
    let signed = public.is_none();
    let address = match public {
        Some(mut url) => {
            url.path_segments_mut()
                .ok()?
                .pop_if_empty()
                .extend(name.split('/'));
            url.into()
        }
        None => {
            storage
                .presigned_url(name, api::media::PRESIGNED_URL_EXPIRY_SECS)
                .await?
        }
    };
    let mut response = StatusCode::FOUND.into_response();
    response
        .headers_mut()
        .insert(header::LOCATION, HeaderValue::from_str(&address).ok()?);
    if signed {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
    }
    Some(response)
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
    let ip = crate::api::client_ip::resolve(addr.ip(), req.headers(), &state.trusted_proxies)
        .to_string();
    let ua = req
        .headers()
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    tracing::warn!(ip = %ip, ua = %ua, "honeypot trap triggered — IP auto-blocked");

    // Record in DB (persistent across restarts), with its audit row.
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
        .fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(u64::from(b)));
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

pub(super) async fn serve_cms(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    uri: Uri,
) -> impl IntoResponse {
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

    let mut response = match CmsAssets::get(path) {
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
    };
    let storages = if crate::serve::policy::is_html(&response) {
        media_sources::for_pages(&state).await
    } else {
        String::new()
    };
    crate::serve::policy::apply_cms_headers(&mut response, &storages);
    crate::serve::policy::apply_parser_worker_headers(path, &mut response);
    response
}
