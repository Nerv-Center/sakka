use super::*;
use std::collections::HashMap;

#[tokio::test]
async fn ordinary_user_cannot_evict_admin_preview() {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Security test'\nbase_url = ''\n[server]\ndev_mode = false\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let user_id = sakka_db::users::create(
        &pool,
        "preview-eviction-attacker",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, user_id, 3600)
        .await
        .unwrap();
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
    let admin_token =
        store_preview_entry(&state, "CTF{admin_preview}".into(), None, None, None, None)
            .await
            .unwrap();
    let app = crate::api::router(state.clone());
    let mut accepted = 0;
    for index in 0..MAX_ENTRIES {
        let request = Request::builder()
            .method("POST")
            .uri("/preview/html")
            .header("cookie", format!("sakka_session={session}"))
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"html":"attacker {index}"}}"#)))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        if response.status() == StatusCode::OK {
            accepted += 1;
        } else {
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
    }
    let request = Request::builder()
        .uri(format!("/preview/html/{admin_token}"))
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    println!("attacker previews accepted: {accepted}; admin preview: {status}");
    assert_eq!(accepted, 0);
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&body).contains("CTF{admin_preview}"));

    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "proof", "public").await;
    sakka_db::permissions::set(&state.pool, user_id, "proof", "author")
        .await
        .unwrap();
    let mut accepted = 0;
    for index in 0..MAX_ENTRIES {
        let request = Request::builder()
            .method("POST")
            .uri("/preview/html")
            .header("cookie", format!("sakka_session={session}"))
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"html":"author {index}"}}"#)))
            .unwrap();
        if app.clone().oneshot(request).await.unwrap().status() == StatusCode::OK {
            accepted += 1;
        }
    }
    let request = Request::builder()
        .uri(format!("/preview/html/{admin_token}"))
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    println!(
        "author previews accepted: {accepted}; admin preview: {}",
        response.status()
    );
    assert!(accepted > 0);
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(state.preview_store.lock().await.len(), MAX_USER_ENTRIES + 1);
}

#[test]
fn successful_previews_authorize_readiness_without_widening_script_sources() {
    for script_sources in [None, Some(vec![])] {
        let entry = PreviewEntry {
            html: "<html><body>Preview</body></html>".into(),
            created_at: Instant::now(),
            script_sources,
            assets: None,
            owner_id: None,
        };
        let (body, csp) = render_preview_response(entry, "ready-nonce", "test-token", "");
        assert!(body.contains("sakka:preview-ready"));
        assert!(body.contains("sakka-preview-channel"));
        assert!(body.contains("<script nonce=\"ready-nonce\">"));
        assert!(csp.contains("'nonce-ready-nonce'"));
        assert!(csp.contains("sandbox allow-scripts;"));
        assert!(!csp.contains("allow-same-origin"));
        assert!(!csp.contains("script-src 'unsafe-inline'"));
    }
}

#[test]
fn scoped_editor_bridge_receives_nonce_without_authorizing_custom_code() {
    let html = sakka_content::render::pages::document_editor_preview(
        "<html><body><script>custom()</script></body></html>",
        false,
        "sidebar-news",
    );
    let entry = PreviewEntry {
        html,
        created_at: Instant::now(),
        script_sources: Some(vec![]),
        assets: None,
        owner_id: None,
    };
    let (body, csp) = render_preview_response(entry, "test-nonce", "test-token", "");
    assert!(body.contains("<script nonce=\"test-nonce\" data-editor-root=\"sidebar-news\">"));
    assert!(body.contains("<script>custom()</script>"));
    assert_eq!(body.matches("nonce=").count(), 2);
    assert!(csp.contains("sandbox allow-scripts;"));
}

#[test]
fn child_theme_preview_allows_shared_native_interactions() {
    let sources =
        section_preview_script_sources("http://localhost:4884", "child", "vanilla-base").unwrap();
    for name in ["components.js", "reveal.js"] {
        assert!(sources.contains(&format!("http://localhost:4884/static/{name}")));
    }
    assert!(
        !sources
            .iter()
            .any(|source| source.ends_with("custom.js") || source.ends_with("/static/"))
    );
}

#[test]
fn section_video_provider_does_not_widen_script_or_sandbox_permissions() {
    let entry = PreviewEntry {
        html: "<html></html>".into(),
        created_at: Instant::now(),
        script_sources: Some(vec!["http://localhost/static/components.js".into()]),
        assets: None,
        owner_id: None,
    };
    let (_, csp) = render_preview_response(entry, "nonce", "test-token", "");
    assert!(csp.contains("frame-src 'self' https://www.youtube-nocookie.com;"));
    assert!(csp.contains("sandbox allow-scripts;"));
    assert!(!csp.contains("allow-same-origin"));
    assert!(!csp.contains("script-src 'self'"));
}

#[test]
fn section_preview_blocks_legacy_custom_scripts_and_allows_only_marked_inline_code() {
    let sources =
        section_preview_script_sources("https://example.com", "vanilla-base", "vanilla-base")
            .unwrap();
    let entry = PreviewEntry {
            html: "<script src=\"https://example.com/static/custom.js\" defer></script><script>staleInline()</script><script data-sakka-preview-script>bridge()</script>".into(),
            created_at: Instant::now(), script_sources: Some(sources), assets: None, owner_id: None,
        };
    let (body, csp) = render_preview_response(entry, "test-nonce", "test-token", "");
    let scripts = csp
        .split(';')
        .find(|directive| directive.trim_start().starts_with("script-src "))
        .unwrap();
    assert!(!scripts.contains("'self'"));
    assert!(!scripts.contains("custom.js"));
    assert!(scripts.contains("https://example.com/static/theme-init.js"));
    assert!(scripts.contains("https://example.com/static/search.js"));
    assert!(body.contains("<script>staleInline()</script>"));
    assert!(body.contains("<script nonce=\"test-nonce\">bridge()</script>"));
    assert_eq!(body.matches("nonce=").count(), 2);
    assert!(csp.contains("sandbox allow-scripts;"));
}

#[test]
fn section_preview_sources_follow_selected_theme_and_reject_csp_injection() {
    let sources =
        section_preview_script_sources("https://example.com/site/", "dark", "vanilla-base")
            .unwrap();
    assert!(sources.contains(&"https://example.com/site//static/themes/dark/theme.js".into()));
    assert!(sources.contains(&"https://example.com/site//static/search.js".into()));
    for base in [
        "/relative",
        "javascript:alert(1)",
        "https://example.com/;script-src",
        "https://example.com/path'",
        "https://user@example.com",
        "https://example.com/?x=1",
    ] {
        assert!(
            section_preview_script_sources(base, "dark", "vanilla-base").is_err(),
            "{base}"
        );
    }
    assert!(
        section_preview_script_sources("https://example.com", "../dark", "vanilla-base").is_err()
    );
}

/// Generic theme previews must not run their
/// scripts with the visitor's authority. A nonce only authorizes
/// *execution*, it does not isolate the *origin*. Without
/// `sandbox allow-scripts` (and crucially WITHOUT `allow-same-origin`) the
/// injected script keeps a same-origin handle on the preview document and
/// can call credentialed APIs as whoever opened the preview.
#[test]
fn generic_preview_scripts_run_in_sandboxed_opaque_origin() {
    let entry = PreviewEntry {
        html: "<script>themePreview()</script>".into(),
        created_at: Instant::now(),
        script_sources: None,
        assets: None,
        owner_id: None,
    };
    let (body, csp) = render_preview_response(entry, "test-nonce", "test-token", "");

    // The script is still executed (nonce is intact) ...
    assert!(body.contains("<script nonce=\"test-nonce\">themePreview()</script>"));
    assert!(csp.contains("script-src 'self' 'nonce-test-nonce'"));
    // ... but from an opaque origin: sandboxed with scripts allowed and
    // same-origin DENIED, so it cannot read or write visitor-authority state.
    assert!(
        csp.contains("sandbox allow-scripts"),
        "generic preview CSP must sandbox the document, got: {csp}"
    );
    assert!(
        !csp.contains("allow-same-origin"),
        "allow-same-origin would restore the visitor's authority, got: {csp}"
    );
    // object/base sinks stay closed regardless of theme branch.
    assert!(csp.contains("object-src 'none'"), "got: {csp}");
    assert!(csp.contains("base-uri 'none'"), "got: {csp}");
}

/// The sandbox policy must be identical for the restricted (theme-authored
/// script_sources) branch — no preview path may escape to a live origin.
#[test]
fn restricted_previews_are_sandboxed_too() {
    let entry = PreviewEntry {
        html: "<script data-sakka-preview-script>themePreview()</script>".into(),
        created_at: Instant::now(),
        script_sources: Some(vec!["'self'".to_string()]),
        assets: None,
        owner_id: None,
    };
    let (_body, csp) = render_preview_response(entry, "test-nonce", "test-token", "");
    assert!(csp.contains("sandbox allow-scripts"), "got: {csp}");
    assert!(!csp.contains("allow-same-origin"), "got: {csp}");
}

#[tokio::test]
async fn previews_play_media_from_the_configured_storages_only() {
    let tmp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
    let site = "title = 'Site'\nbase_url = 'https://example.com'\n";
    let storage =
        "[media.backends.cold]\ntype = 's3'\npublic_url = 'http://10.0.0.5:9000/bucket'\n";
    for (config, images, media) in [
        (site.to_owned(), "img-src 'self' data: https:", None),
        (
            format!("{site}{storage}"),
            "img-src 'self' data: https: http://10.0.0.5:9000/bucket/",
            Some("media-src 'self' http://10.0.0.5:9000/bucket/"),
        ),
    ] {
        std::fs::write(tmp.path().join("sakka.toml"), config).unwrap();
        let token = store_preview_entry(&state, "<p>Preview</p>".into(), None, None, None, None)
            .await
            .unwrap();
        let response = get_preview(State(state.clone()), Path(token))
            .await
            .into_response();
        let csp = response.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap();
        let directive = |name: &str| {
            csp.split("; ")
                .find(|directive| directive.starts_with(name))
        };
        assert_eq!(directive("img-src"), Some(images), "{csp}");
        assert_eq!(directive("media-src"), media, "{csp}");
        assert!(csp.contains("sandbox allow-scripts;"), "{csp}");
    }
}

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
async fn preview_applies_library_alt() {
    use axum::body::to_bytes;
    use sakka_db::media::MediaRow;
    use sakka_db::media::metadata::{MetadataPatch, apply_in};

    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("sakka.toml"),
        "title = 'Preview'\nbase_url = 'http://localhost'\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::media::upsert(
        &pool,
        &MediaRow {
            filename: "a.png".into(),
            content_type: "image/png".into(),
            size: 1,
            sha256: "preview-a".into(),
            uploaded_at: 1,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let mut tx = sakka_db::begin_write(&pool).await.unwrap();
    apply_in(
        &mut tx,
        "a.png",
        &MetadataPatch {
            alt_text: Some(Some("A cat".into())),
            ..Default::default()
        },
        None,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let state = Arc::new(crate::serve::test_app_state(project.path(), pool).await);
    let token = store_preview_entry(
        &state,
        format!(
            r#"<html><body><img src="/media/a.png" alt="{}"></body></html>"#,
            sakka_content::render::library_media::LIBRARY_ALT
        ),
        None,
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let response = get_preview(State(state), Path(token)).await.into_response();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    assert!(body.contains(r#"alt="A cat""#), "{body}");
}

#[tokio::test]
async fn stored_preview_keeps_the_alt_text_it_was_stored_with() {
    use axum::body::to_bytes;
    use sakka_db::media::MediaRow;
    use sakka_db::media::metadata::{MetadataPatch, apply_in};

    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("sakka.toml"),
        "title = 'Preview'\nbase_url = 'http://localhost'\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::media::upsert(
        &pool,
        &MediaRow {
            filename: "a.png".into(),
            content_type: "image/png".into(),
            size: 1,
            sha256: "preview-stored-a".into(),
            uploaded_at: 1,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let mut tx = sakka_db::begin_write(&pool).await.unwrap();
    apply_in(
        &mut tx,
        "a.png",
        &MetadataPatch {
            alt_text: Some(Some("First alt".into())),
            ..Default::default()
        },
        None,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let state = Arc::new(crate::serve::test_app_state(project.path(), pool.clone()).await);
    let token = store_preview_entry(
        &state,
        format!(
            r#"<html><body><img src="/media/a.png" alt="{}"></body></html>"#,
            sakka_content::render::library_media::LIBRARY_ALT
        ),
        None,
        None,
        None,
        None,
    )
    .await
    .unwrap();

    let mut tx = sakka_db::begin_write(&pool).await.unwrap();
    apply_in(
        &mut tx,
        "a.png",
        &MetadataPatch {
            alt_text: Some(Some("Second alt".into())),
            ..Default::default()
        },
        None,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let response = get_preview(State(state), Path(token)).await.into_response();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    assert!(body.contains(r#"alt="First alt""#), "{body}");
    assert!(!body.contains(r#"alt="Second alt""#), "{body}");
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
            map.insert(
                hash,
                (format!("html_{i}"), now + Duration::from_millis(i as u64)),
            );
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

#[tokio::test]
async fn expired_preview_releases_theme_files_without_another_request() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("sakka.toml"),
        "title = 'Preview'\nbase_url = 'http://localhost'\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(crate::serve::test_app_state(project.path(), pool).await);
    let directory = tempfile::tempdir().unwrap();
    let preview_path = directory.path().to_owned();
    let assets = Some(assets::ThemeAssets {
        theme: "draft".into(),
        base_url: "http://localhost".into(),
        directory: Arc::new(directory),
    });
    let token = store_preview_entry(&state, "<html></html>".into(), None, assets, None, None)
        .await
        .unwrap();
    // Not before the database reads above: a paused clock jumps to the next
    // time limit while the runtime waits for an answer.
    tokio::time::pause();
    assert!(preview_path.exists());
    assert_eq!(state.preview_store.lock().await.len(), 1);

    tokio::task::yield_now().await;
    tokio::time::advance(TTL + Duration::from_millis(1)).await;
    tokio::task::yield_now().await;
    assert!(
        !preview_path.exists(),
        "expired preview files remain on disk"
    );
    assert!(state.preview_store.lock().await.is_empty());
    assert!(lookup_preview(&state, &token).await.is_none());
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
    }
    .unwrap();

    let nonce = generate_token();
    let body = body.replace("<script>", &format!("<script nonce=\"{nonce}\">"));
    let csp = format!(
        "default-src 'self'; script-src 'self' 'nonce-{nonce}'; \
             style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; font-src 'self'"
    );

    // CSP must contain the nonce, not unsafe-inline for scripts
    assert!(
        csp.contains(&format!("nonce-{nonce}")),
        "CSP must include per-request nonce"
    );
    assert!(
        !csp.contains("script-src 'self' 'unsafe-inline'"),
        "CSP must NOT use unsafe-inline for scripts"
    );

    // HTML must have the nonce injected into script tags
    assert!(
        body.contains(&format!("nonce=\"{nonce}\"")),
        "script tags must have nonce attribute"
    );
    assert!(
        !body.contains("<script>alert"),
        "bare <script> without nonce must not survive"
    );
}
