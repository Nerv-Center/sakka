//! Crawler policy for reader pages and anonymous public content APIs.
use std::sync::Arc;

use axum::{
    extract::{ConnectInfo, Request, State},
    http::{HeaderName, HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use mamori::crawlers::{self, CrawlerFlags};

use super::AppState;

/// Policy of the JavaScript challenge page, which sets the clearance cookie
/// with one inline script. The site policy allows same-origin scripts only, so
/// under it a browser would stay on the page. Nothing from the request is
/// written into the page, and this policy lets it load nothing else.
const CHALLENGE_CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn client_ip(state: &AppState, req: &Request) -> String {
    let peer = req
        .extensions()
        .get::<ConnectInfo<std::net::SocketAddr>>()
        .map(|info| info.0.ip())
        .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    crate::api::client_ip::resolve(peer, req.headers(), &state.trusted_proxies).to_string()
}

fn user_agent(req: &Request) -> &str {
    req.headers()
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
}

async fn decision(state: &AppState, ip: &str, ua: &str) -> (CrawlerFlags, bool) {
    let cache = state.crawler_cache.read().await;
    let blocked = (crawlers::honeypot_active(&cache.flags) && cache.honeypot_ips.contains(ip))
        || crawlers::should_block(&cache.flags, ua);
    (cache.flags, blocked)
}

fn add_robots_header(response: &mut Response, flags: &CrawlerFlags) {
    if let Some(tag) = crawlers::x_robots_tag(flags) {
        response.headers_mut().insert(
            HeaderName::from_static("x-robots-tag"),
            HeaderValue::from_str(tag).expect("static robots directives"),
        );
    }
}

fn private_response(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

/// Applied at route registration to content APIs, not to auth/admin/control APIs.
/// JSON clients get a cheap 403, never a JavaScript page or tarpit HTML.
pub(crate) async fn api_middleware(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let ip = client_ip(&state, &req);
    let ua = user_agent(&req).to_owned();
    let (flags, blocked) = decision(&state, &ip, &ua).await;
    if blocked
        && crate::api::posts::try_extract_auth(
            &state,
            crate::api::request_origin(req.extensions()),
            req.headers(),
        )
        .await
        .is_none()
    {
        return private_response(
            (
                StatusCode::FORBIDDEN,
                axum::Json(serde_json::json!({ "error": "blocked by crawler policy" })),
            )
                .into_response(),
        );
    }
    let observation = super::crawler_observer::prepare(
        &state,
        req.headers().clone(),
        crate::api::request_origin(req.extensions()),
        req.uri().path().to_owned(),
        req.method().clone(),
        ip,
        super::crawler_observer::Surface::Api,
    )
    .await;
    let mut response = next.run(req).await;
    add_robots_header(&mut response, &flags);
    // These routes vary by session/share token as well as crawler IP/UA.
    // A shared cache must never replay editor content or bypass the guard.
    super::crawler_observer::wrap(&state, observation, private_response(response))
}

/// Reader middleware remains outside the static server so media and feeds also
/// receive UA/IP enforcement. The CMS and APIs apply their own route policies.
pub(crate) async fn reader_middleware(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path();
    if path.starts_with("/api/") || path == "/api" || path.starts_with("/_kanri")
        || path.starts_with("/invite/")
        // Control documents must be readable even by a disallowed crawler.
        // traffic-advice is Chrome's real prefetch protocol, never a trap.
        || matches!(path, "/robots.txt" | "/.well-known/traffic-advice")
    {
        return next.run(req).await;
    }

    let ip = client_ip(&state, &req);
    let ua = user_agent(&req).to_owned();
    let (flags, blocked) = decision(&state, &ip, &ua).await;
    if blocked {
        if crawlers::should_tarpit(&flags)
            && let Ok(_permit) = state.crawler_tarpit_slots.clone().try_acquire_owned()
        {
            return private_response(super::tarpit_response(path).await);
        }
        return private_response(StatusCode::FORBIDDEN.into_response());
    }

    // Respect the search-indexing policy. UA classification is advisory,
    // not identity verification; an IP ban still takes precedence above.
    let allowed_search = flags.seo_index
        && crawlers::classify_ua(&ua)
            .is_some_and(|bot| bot.category == crawlers::BotCategory::SearchEngine);
    let challenge = crawlers::js_challenge_active(&flags)
        && !allowed_search
        && !crawlers::js_challenge_exempt(path, crate::CRAWLER_TRAP_PATH);
    if challenge {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let ua = user_agent(&req);
        // Reject duplicate Cookie header fields; browsers send one. This avoids
        // disagreement between clearance parsing and other HTTP components.
        let mut cookies = req.headers().get_all(header::COOKIE).iter();
        let cookie = cookies
            .next()
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        let valid = cookies.next().is_none()
            && crawlers::valid_clearance_cookie(
                cookie,
                state.share_secret.as_bytes(),
                &ip,
                ua,
                now,
            );
        if !valid {
            let token = crawlers::clearance_token(state.share_secret.as_bytes(), &ip, ua, now);
            return (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                    (header::CACHE_CONTROL, "private, no-store"),
                    (header::CONTENT_SECURITY_POLICY, CHALLENGE_CSP),
                ],
                crawlers::js_challenge_page(&token),
            )
                .into_response();
        }
    }

    let observation = super::crawler_observer::prepare(
        &state,
        req.headers().clone(),
        crate::api::request_origin(req.extensions()),
        req.uri().path().to_owned(),
        req.method().clone(),
        ip,
        super::crawler_observer::Surface::Reader,
    )
    .await;
    let mut response = next.run(req).await;
    add_robots_header(&mut response, &flags);
    if flags.ai_403 || !flags.seo_index || flags.honeypot || flags.tarpit {
        // Includes allowed search UAs and feeds/assets: cached successes must
        // not bypass another client's policy or JavaScript check.
        response = private_response(response);
    }
    super::crawler_observer::wrap(&state, observation, response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Body, http::Request as HttpRequest};
    use mamori::crawlers::CrawlerPolicy;
    use tower::ServiceExt;

    async fn state(path: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        Arc::new(super::super::test_app_state(path, pool).await)
    }

    fn app(state: Arc<AppState>) -> Router {
        Router::new()
            .route(
                "/robots.txt",
                axum::routing::get(super::super::serve_robots_txt),
            )
            .route(
                crate::CRAWLER_TRAP_PATH,
                axum::routing::get(super::super::honeypot_trap),
            )
            .route("/", axum::routing::get(|| async { "public content" }))
            .layer(axum::middleware::from_fn_with_state(
                state.clone(),
                reader_middleware,
            ))
            .with_state(state)
    }

    fn request(path: &str, ua: &str, cookie: Option<&str>) -> Request {
        let mut builder = HttpRequest::builder().uri(path).header("user-agent", ua);
        if let Some(cookie) = cookie {
            builder = builder.header("cookie", cookie);
        }
        let mut request = builder.body(Body::empty()).unwrap();
        request.extensions_mut().insert(ConnectInfo(
            "203.0.113.20:1234".parse::<std::net::SocketAddr>().unwrap(),
        ));
        request
    }

    #[tokio::test]
    async fn blocked_crawlers_can_read_actual_robots_rules_in_every_preset() {
        let tmp = tempfile::tempdir().unwrap();
        let state = state(tmp.path()).await;
        let app = app(state.clone());
        for policy in [CrawlerPolicy::Restrictive, CrawlerPolicy::Lockdown] {
            sakka_db::settings::set(&state.pool, "crawler.policy", policy.as_str())
                .await
                .unwrap();
            state.crawler_cache.write().await.flags = CrawlerFlags::from_policy(policy);
            state
                .crawler_cache
                .write()
                .await
                .honeypot_ips
                .insert("203.0.113.20".into());
            let response = app
                .clone()
                .oneshot(request("/robots.txt", "GPTBot/1.4", None))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(
                response.headers()[header::CONTENT_TYPE],
                "text/plain; charset=utf-8"
            );
            let body = axum::body::to_bytes(response.into_body(), 50_000)
                .await
                .unwrap();
            assert!(String::from_utf8_lossy(&body).contains("User-agent: GPTBot\nDisallow: /"));
        }
    }

    #[test]
    fn crawler_trap_url_stays_fixed_for_cached_robots_files() {
        assert_eq!(crate::CRAWLER_TRAP_PATH, "/_sakka/crawler-trap");
        let page =
            crawlers::inject_honeypot("<html><body></body></html>", crate::CRAWLER_TRAP_PATH);
        assert!(page.contains(r#"<a id="mamori-crawler-trap" href="/_sakka/crawler-trap""#));
        let flags = CrawlerFlags::from_policy(CrawlerPolicy::Restrictive);
        let robots =
            crawlers::generate_robots_txt(&flags, "https://example.com", crate::CRAWLER_TRAP_PATH);
        assert!(
            robots.contains("Disallow: /_sakka/crawler-trap\n"),
            "{robots}"
        );
        assert_eq!(crawlers::JS_CHALLENGE_COOKIE, "mamori_crawler_clearance");
    }

    #[tokio::test]
    async fn forged_cookie_is_challenged_and_valid_clearance_is_not_cacheable() {
        let tmp = tempfile::tempdir().unwrap();
        let state = state(tmp.path()).await;
        state.crawler_cache.write().await.flags =
            CrawlerFlags::from_policy(CrawlerPolicy::Restrictive);
        let app = app(state.clone());
        for cookie in [
            None,
            Some("_sk=0"),
            Some("unrelated_sk_suffix=anything"),
            Some("mamori_crawler_clearance=forged"),
        ] {
            let response = app
                .clone()
                .oneshot(request("/?keep=this", "Mozilla/5.0", cookie))
                .await
                .unwrap();
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "private, no-store"
            );
            let text = String::from_utf8(
                axum::body::to_bytes(response.into_body(), 10_000)
                    .await
                    .unwrap()
                    .to_vec(),
            )
            .unwrap();
            assert!(text.contains("<title>Verifying</title>"));
            assert!(
                text.contains("location.reload()"),
                "preserve the complete URL including query"
            );
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let token = crawlers::clearance_token(
            state.share_secret.as_bytes(),
            "203.0.113.20",
            "Mozilla/5.0",
            now,
        );
        let cookie = format!("{}={token}", crawlers::JS_CHALLENGE_COOKIE);
        let response = app
            .oneshot(request("/", "Mozilla/5.0", Some(&cookie)))
            .await
            .unwrap();
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert_eq!(
            axum::body::to_bytes(response.into_body(), 100)
                .await
                .unwrap(),
            "public content"
        );
    }

    #[tokio::test]
    async fn challenge_script_is_allowed_by_the_response_security_policy() {
        let tmp = tempfile::tempdir().unwrap();
        let state = state(tmp.path()).await;
        state.crawler_cache.write().await.flags =
            CrawlerFlags::from_policy(CrawlerPolicy::Restrictive);
        let mut response = app(state)
            .oneshot(request("/", "Mozilla/5.0", None))
            .await
            .unwrap();
        let site = super::super::policy::security_header_map(
            &sakka_content::config::HeadersConfig::default(),
            "https://example.com",
        )
        .unwrap();
        super::super::policy::apply_security_headers(&mut response, &site);
        let csp = response.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .to_owned();
        let script_sources = csp
            .split(';')
            .find_map(|directive| directive.trim().strip_prefix("script-src "))
            .unwrap_or_default();
        assert_eq!(script_sources, "'unsafe-inline'", "{csp}");
        assert!(csp.contains("default-src 'none'"), "{csp}");
    }

    #[tokio::test]
    async fn traffic_advice_never_bans_but_the_dedicated_trap_updates_cache_immediately() {
        let tmp = tempfile::tempdir().unwrap();
        let state = state(tmp.path()).await;
        sakka_db::settings::set(&state.pool, "crawler.policy", "restrictive")
            .await
            .unwrap();
        state.crawler_cache.write().await.flags =
            CrawlerFlags::from_policy(CrawlerPolicy::Restrictive);
        let app = app(state.clone());
        let normal = app
            .clone()
            .oneshot(request(
                "/.well-known/traffic-advice",
                "PrefetchProxy",
                None,
            ))
            .await
            .unwrap();
        assert_eq!(normal.status(), StatusCode::NOT_FOUND);
        assert_eq!(sakka_db::honeypot::count(&state.pool).await.unwrap(), 0);
        assert_eq!(
            app.clone()
                .oneshot(request(crate::CRAWLER_TRAP_PATH, "Mozilla/5.0", None))
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        assert!(
            state
                .crawler_cache
                .read()
                .await
                .honeypot_ips
                .contains("203.0.113.20")
        );
        assert_eq!(
            app.oneshot(request("/", "Mozilla/5.0", None))
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn saturated_tarpit_rejects_without_waiting() {
        let tmp = tempfile::tempdir().unwrap();
        let state = state(tmp.path()).await;
        state.crawler_cache.write().await.flags =
            CrawlerFlags::from_policy(CrawlerPolicy::Lockdown);
        let permits = state.crawler_tarpit_slots.available_permits() as u32;
        let _hold = state
            .crawler_tarpit_slots
            .acquire_many(permits)
            .await
            .unwrap();
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            app(state.clone()).oneshot(request("/", "GPTBot/1.4", None)),
        )
        .await
        .expect("saturated trap must shed load")
        .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    #[tokio::test]
    async fn restrictive_allows_search_crawlers_without_challenging_or_trapping_them() {
        let tmp = tempfile::tempdir().unwrap();
        let state = state(tmp.path()).await;
        let flags = CrawlerFlags::from_policy(CrawlerPolicy::Restrictive);
        state.crawler_cache.write().await.flags = flags;
        let app = app(state.clone());
        for ua in ["Googlebot/2.1", "bingbot/2.0", "Applebot/0.1"] {
            let response = app.clone().oneshot(request("/", ua, None)).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(
                axum::body::to_bytes(response.into_body(), 10_000)
                    .await
                    .unwrap(),
                "public content"
            );
        }
        let robots =
            crawlers::generate_robots_txt(&flags, "https://example.com", crate::CRAWLER_TRAP_PATH);
        assert!(robots.contains(&format!("Disallow: {}\n", crate::CRAWLER_TRAP_PATH)));
        state
            .crawler_cache
            .write()
            .await
            .honeypot_ips
            .insert("203.0.113.20".into());
        assert_eq!(
            app.oneshot(request("/", "Googlebot/2.1", None))
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn failed_honeypot_write_does_not_claim_a_persisted_ban() {
        let tmp = tempfile::tempdir().unwrap();
        let state = state(tmp.path()).await;
        sakka_db::settings::set(&state.pool, "crawler.policy", "restrictive")
            .await
            .unwrap();
        state.crawler_cache.write().await.flags =
            CrawlerFlags::from_policy(CrawlerPolicy::Restrictive);
        state.pool.close().await;
        assert_eq!(
            app(state.clone())
                .oneshot(request(crate::CRAWLER_TRAP_PATH, "Mozilla/5.0", None))
                .await
                .unwrap()
                .status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert!(state.crawler_cache.read().await.honeypot_ips.is_empty());
    }

    #[tokio::test]
    async fn honeypot_hit_without_its_audit_row_is_not_recorded() {
        let tmp = tempfile::tempdir().unwrap();
        let state = state(tmp.path()).await;
        state.crawler_cache.write().await.flags =
            CrawlerFlags::from_policy(CrawlerPolicy::Restrictive);
        sakka_db::test_support::reject_write(&state.pool, "audit_log", "INSERT").await;
        assert_eq!(
            app(state.clone())
                .oneshot(request(crate::CRAWLER_TRAP_PATH, "Mozilla/5.0", None))
                .await
                .unwrap()
                .status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert!(!sakka_db::honeypot::is_blocked(&state.pool, "203.0.113.20").await);
        assert!(state.crawler_cache.read().await.honeypot_ips.is_empty());
    }
}
