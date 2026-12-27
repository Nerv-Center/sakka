use super::*;

#[test]
fn cms_policy_allows_blob_previews_without_allowing_blob_scripts_or_frames() {
    let mut response = axum::response::Html("<main>Admin</main>").into_response();
    crate::serve::policy::apply_cms_headers(&mut response, "");
    apply_security_headers(&mut response, &site_default_headers());
    let policy = response.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap();
    let directive = |name: &str| {
        policy
            .split(';')
            .map(str::trim)
            .find(|value| value.starts_with(name))
            .unwrap()
    };
    assert!(directive("img-src ").contains("blob:"));
    assert!(directive("media-src ").contains("blob:"));
    assert_eq!(directive("script-src "), "script-src 'self'");
    assert!(!directive("frame-src ").contains("blob:"));
    let mut asset = (
        [(header::CONTENT_TYPE, "application/javascript")],
        "// asset",
    )
        .into_response();
    crate::serve::policy::apply_cms_headers(&mut asset, "");
    assert!(
        !asset
            .headers()
            .contains_key(header::CONTENT_SECURITY_POLICY)
    );
}

#[test]
fn published_html_must_revalidate_before_browser_reuse() {
    for path in [
        "/",
        "/lostword-characters/",
        "/blogs/example/general/post/",
        "/index.html",
    ] {
        let mut response = axum::response::Response::new(axum::body::Body::empty());
        apply_cache_headers(path, &mut response);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "public, no-cache",
            "{path}"
        );
    }
}

#[test]
fn page_cache_policy_preserves_private_handlers_and_api_boundaries() {
    for path in ["/private/", "/media/private.jpg", "/api/preview/html/token"] {
        let mut response = axum::response::Response::new(axum::body::Body::empty());
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
        apply_cache_headers(path, &mut response);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
    }
    for path in ["/api/posts", "/_kanri/admin/pages"] {
        let mut response = axum::response::Response::new(axum::body::Body::empty());
        apply_cache_headers(path, &mut response);
        assert!(!response.headers().contains_key(header::CACHE_CONTROL));
    }
}

fn site_default_headers() -> axum::http::HeaderMap {
    // A stand-in for the resolved site headers: the weaker, script-allowing CSP.
    vec![(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'self'; script-src 'self'"),
    )]
    .into_iter()
    .collect()
}

#[test]
fn security_headers_preserve_a_handler_set_csp() {
    // A preview handler set the strict CSP; the site-default layer must NOT
    // clobber it. This is the regression guard for the bug where the preview
    // CSP was only preserved for `/api/preview/` and the card-preview routes
    // (`/api/themes/.../card-preview`) were silently downgraded in production.
    let mut res = axum::response::Response::new(axum::body::Body::empty());
    res.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'self' 'unsafe-inline'"),
    );
    apply_security_headers(&mut res, &site_default_headers());
    assert_eq!(
        res.headers().get(header::CONTENT_SECURITY_POLICY).unwrap(),
        "default-src 'none'; style-src 'self' 'unsafe-inline'",
        "a handler-set CSP must survive the security-headers layer",
    );
}

#[test]
fn preview_no_referrer_survives_site_default_headers() {
    let name = HeaderName::from_static("referrer-policy");
    let mut res = axum::response::Response::new(axum::body::Body::empty());
    res.headers_mut()
        .insert(name.clone(), HeaderValue::from_static("no-referrer"));
    apply_security_headers(
        &mut res,
        &[(
            name.clone(),
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        )]
        .into_iter()
        .collect(),
    );
    assert_eq!(res.headers().get(name).unwrap(), "no-referrer");
}

#[test]
fn security_headers_apply_site_default_when_handler_set_none() {
    // The common case: a handler that sets no CSP gets the site default.
    let mut res = axum::response::Response::new(axum::body::Body::empty());
    apply_security_headers(&mut res, &site_default_headers());
    assert_eq!(
        res.headers().get(header::CONTENT_SECURITY_POLICY).unwrap(),
        "default-src 'self'; script-src 'self'",
    );
}

#[test]
fn theme_css_revalidates_but_hashed_assets_stay_immutable() {
    // Theme CSS has a stable URL but mutable content — it must revalidate, or
    // the immutable cache pins a stale stylesheet (the "theme edits don't
    // appear on the rendered site" trap).
    assert_eq!(
        static_cache_control("/static/style.css"),
        "public, no-cache"
    );
    assert_eq!(
        static_cache_control("/static/contact-icons.css"),
        "public, no-cache"
    );
    assert_eq!(
        static_cache_control("/static/themes/terminal/style.css"),
        "public, no-cache",
    );
    // Generated config scripts are regenerated from the DB on every admin
    // change — they have stable URLs but mutable content, so they must
    // revalidate or a background/decoration/custom-JS change never reaches a
    // returning visitor (the bug that made saved backgrounds fail to render).
    assert_eq!(
        static_cache_control("/static/bg-config.js"),
        "public, no-cache"
    );
    assert_eq!(
        static_cache_control("/static/deco-config.js"),
        "public, no-cache"
    );
    assert_eq!(
        static_cache_control("/static/custom.js"),
        "public, no-cache"
    );
    // Unhashed theme scripts also change on rebuild or engine upgrade.
    assert_eq!(
        static_cache_control("/static/backgrounds.js"),
        "public, no-cache",
    );
    // Only immutable build assets and fonts keep the long-lived cache policy.
    assert_eq!(
        static_cache_control("/static/assets/index-abc123.css"),
        "public, max-age=31536000, immutable",
    );
    assert_eq!(
        static_cache_control("/static/fonts/inter-variable.woff2"),
        "public, max-age=31536000, immutable",
    );
    assert_eq!(static_cache_control("/media/photo.jpg"), "public, no-cache",);
}

#[test]
fn loopback_bind_recognised() {
    assert!(is_loopback_bind("127.0.0.1"));
    assert!(is_loopback_bind("127.0.0.5"));
    assert!(is_loopback_bind("::1"));
    assert!(is_loopback_bind("localhost"));
}

#[test]
fn non_loopback_bind_recognised() {
    assert!(!is_loopback_bind("0.0.0.0"));
    assert!(!is_loopback_bind("::"));
    assert!(!is_loopback_bind("192.168.1.10"));
    assert!(!is_loopback_bind("10.0.0.1"));
    assert!(!is_loopback_bind("example.com"));
}

#[test]
fn token_present_skips_downgrade() {
    // With a token configured, the operator owns the exposure — leave bind alone.
    assert_eq!(
        downgrade_bind_for_dev("0.0.0.0", true),
        ("0.0.0.0".to_string(), false),
    );
    assert_eq!(
        downgrade_bind_for_dev("192.168.1.10", true),
        ("192.168.1.10".to_string(), false),
    );
}

#[test]
fn loopback_bind_skips_downgrade_when_no_token() {
    // Loopback + no token is still "dev mode" but isn't a network exposure.
    assert_eq!(
        downgrade_bind_for_dev("127.0.0.1", false),
        ("127.0.0.1".to_string(), false),
    );
    assert_eq!(
        downgrade_bind_for_dev("localhost", false),
        ("localhost".to_string(), false),
    );
    assert_eq!(
        downgrade_bind_for_dev("::1", false),
        ("::1".to_string(), false),
    );
}

#[test]
fn dev_mode_consent_blocks_when_no_token_and_no_dev_mode() {
    // Fail-closed: a fresh deploy that forgot `sakka token generate` and
    // never opted into dev mode must not be allowed to start.
    let err = check_dev_mode_consent(false, false).expect_err("must refuse to start");
    assert!(err.contains("api_token_hash"));
    assert!(err.contains("dev_mode"));
    assert!(err.contains("sakka token generate"));
}

#[test]
fn dev_mode_consent_passes_with_token() {
    // Token configured → no dev fallback needed; any dev_mode value is fine.
    assert!(check_dev_mode_consent(true, false).is_ok());
    assert!(check_dev_mode_consent(true, true).is_ok());
}

#[test]
fn dev_mode_consent_passes_with_explicit_dev_mode() {
    // Operator opted in → __dev__ fallback allowed; bind guard still
    // downgrades any non-loopback bind to 127.0.0.1.
    assert!(check_dev_mode_consent(false, true).is_ok());
}

#[test]
fn a_public_site_without_a_trusted_proxy_gets_a_warning() {
    let none = crate::api::client_ip::TrustedProxies::default();
    for base_url in [
        "https://example.com",
        "http://example.com/blog",
        "http://192.168.1.10:4444",
        "https://[2001:db8::1]",
    ] {
        let warning = unnamed_proxy_warning(base_url, &none).expect(base_url);
        for part in [base_url, "trusted_proxies", "X-Forwarded-For", "sakka.toml"] {
            assert!(warning.contains(part), "{part} missing: {warning}");
        }
    }
    for base_url in [
        "",
        "not a url",
        "http://localhost:4444",
        "https://site.localhost",
        "http://127.0.0.1:4444",
        "http://127.8.8.8",
        "http://[::1]:4444",
    ] {
        assert_eq!(unnamed_proxy_warning(base_url, &none), None, "{base_url}");
    }
    let warning = |entry: &str| {
        let (proxies, _) = split_proxies(&[entry.into()]);
        let trusted = crate::api::client_ip::TrustedProxies::from_strings(&proxies);
        unnamed_proxy_warning("https://example.com", &trusted)
    };
    for no_proxy in ["caddy", "10.89.244.1/33", "0.0.0.0"] {
        assert!(warning(no_proxy).is_some(), "{no_proxy}");
    }
    for proxy in ["127.0.0.1", "10.89.244.0/24"] {
        assert_eq!(warning(proxy), None, "{proxy}");
    }
}

#[test]
fn trusted_proxies_that_are_no_address_are_reported() {
    let entries = [
        "127.0.0.1",
        "caddy",
        "10.89.244.0/24",
        "10.0.0.1/99",
        "::1",
        "",
    ]
    .map(String::from);
    let (proxies, ignored) = split_proxies(&entries);
    assert_eq!(proxies, ["127.0.0.1", "10.89.244.0/24", "::1"]);
    assert_eq!(ignored, ["caddy", "10.0.0.1/99", ""]);
}

#[test]
fn non_loopback_bind_without_token_is_downgraded() {
    // Regression: the silent __dev__ admin fallback must never bind a
    // public interface. Operators who forget `sakka token generate` get
    // a localhost bind + WARN, not an open admin API on the LAN/WAN.
    assert_eq!(
        downgrade_bind_for_dev("0.0.0.0", false),
        ("127.0.0.1".to_string(), true),
    );
    assert_eq!(
        downgrade_bind_for_dev("::", false),
        ("127.0.0.1".to_string(), true),
    );
    assert_eq!(
        downgrade_bind_for_dev("192.168.1.10", false),
        ("127.0.0.1".to_string(), true),
    );
    assert_eq!(
        downgrade_bind_for_dev("10.0.0.1", false),
        ("127.0.0.1".to_string(), true),
    );
}

#[test]
fn rebuilt_theme_scripts_revalidate() {
    for path in [
        "/static/components.js",
        "/static/themes/vanilla-base/components.js",
        "/static/backgrounds.js",
    ] {
        assert_eq!(static_cache_control(path), "public, no-cache", "{path}");
    }
    assert_eq!(
        static_cache_control("/static/assets/index-abc123.js"),
        "public, max-age=31536000, immutable"
    );
}

#[test]
fn cms_parser_worker_can_compile_wasm_without_relaxing_document_or_javascript_eval() {
    for name in [
        "assets/syntax-worker-Ab_c-12.js",
        "assets/app-Ab_c-12.js",
        "assets/syntax-worker-../app.js",
        "assets/syntax-worker-.js",
    ] {
        let mut response =
            ([(header::CONTENT_TYPE, "text/javascript")], "// worker").into_response();
        crate::serve::policy::apply_parser_worker_headers(name, &mut response);
        apply_security_headers(&mut response, &site_default_headers());
        let csp = response.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap();
        let scripts = csp
            .split(';')
            .map(str::trim)
            .find(|line| line.starts_with("script-src "))
            .unwrap();
        assert_eq!(
            scripts
                .split_whitespace()
                .any(|token| token == "'wasm-unsafe-eval'"),
            name == "assets/syntax-worker-Ab_c-12.js"
        );
        assert!(
            !scripts
                .split_whitespace()
                .any(|token| token == "'unsafe-eval'")
        );
    }
    let mut fallback = axum::response::Html("<main>Admin</main>").into_response();
    crate::serve::policy::apply_cms_headers(&mut fallback, "");
    crate::serve::policy::apply_parser_worker_headers(
        "assets/syntax-worker-missing.js",
        &mut fallback,
    );
    apply_security_headers(&mut fallback, &site_default_headers());
    assert!(
        !fallback.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("wasm-unsafe-eval")
    );
}
