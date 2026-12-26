//! Storages in the policy of published pages, previews and admin pages.

use super::*;
use axum::body::Body;
use sakka_content::config::{BackendConfig, HeadersConfig};
use tower::ServiceExt;

const SITE: &str = "title = 'Site'\nbase_url = 'https://example.com'\n";

fn s3(name: &str, address: &str) -> String {
    format!("[media.backends.{name}]\ntype = 's3'\npublic_url = \"{address}\"\n")
}

async fn state(project: &Path, config: &str) -> Arc<AppState> {
    std::fs::write(project.join("sakka.toml"), config).unwrap();
    let pool = sakka_db::test_support::pool().await;
    Arc::new(test_app_state(project, pool).await)
}

/// The policy a page gets from a server started with `headers`.
async fn page_header(state: &Arc<AppState>, headers: &HeadersConfig) -> Option<HeaderValue> {
    let site = security_header_map(headers, "https://example.com").unwrap();
    let mut response = Router::new()
        .route(
            "/",
            axum::routing::get(|| async { axum::response::Html("page") }),
        )
        .layer(axum::middleware::from_fn_with_state(
            (state.clone(), policy::default_page_policy(headers, &site)),
            page_policy,
        ))
        .oneshot(Request::new(Body::empty()))
        .await
        .unwrap();
    apply_security_headers(&mut response, &site);
    response
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .cloned()
}

fn default_policy() -> String {
    let site = security_header_map(&HeadersConfig::default(), "https://example.com").unwrap();
    let policy = &site[header::CONTENT_SECURITY_POLICY];
    policy.to_str().unwrap().to_owned()
}

#[tokio::test]
async fn pages_play_media_from_the_storages_and_no_other_site() {
    let tmp = tempfile::tempdir().unwrap();
    let config = [
        SITE,
        &s3("b", "https://s3.example.com/bucket"),
        &s3("a", "http://10.0.0.5:9000/media/"),
        &s3("c", "https://s3.example.com/bucket/"),
        "[media.backends.local]\ntype = 'local'\npublic_url = 'https://local.example'\n",
    ]
    .concat();
    let state = state(tmp.path(), &config).await;
    let policy = page_header(&state, &HeadersConfig::default())
        .await
        .unwrap();
    let storages = " http://10.0.0.5:9000/media/ https://s3.example.com/bucket/";
    let images = "img-src 'self' data: https:";
    let default = default_policy();
    assert_eq!(default.matches(images).count(), 1, "{default}");
    let pages = default.replace(images, &format!("{images}{storages}"));
    assert_eq!(policy, format!("{pages}; media-src 'self'{storages}"));

    let mut admin = axum::response::Html("page").into_response();
    policy::apply_cms_headers(&mut admin, &for_pages(&state).await);
    let policy = admin.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap();
    for sources in [
        "img-src 'self' data: blob: https:",
        "media-src 'self' blob:",
    ] {
        let directive = format!("; {sources}{storages}; ");
        assert!(policy.contains(&directive), "{policy}");
    }
}

#[tokio::test]
async fn the_policy_is_unchanged_without_an_s3_storage() {
    let tmp = tempfile::tempdir().unwrap();
    let state = state(tmp.path(), SITE).await;
    let policy = page_header(&state, &HeadersConfig::default())
        .await
        .unwrap();
    assert_eq!(policy, default_policy());
    assert_eq!(for_pages(&state).await, "");
}

#[tokio::test]
async fn a_configured_policy_is_sent_as_written() {
    let tmp = tempfile::tempdir().unwrap();
    let config = [SITE, &s3("cold", "https://cdn.example")].concat();
    let state = state(tmp.path(), &config).await;
    for (own, sent) in [
        ("default-src 'self'", Some("default-src 'self'")),
        ("", None),
    ] {
        let headers = HeadersConfig {
            content_security_policy: Some(own.into()),
            ..Default::default()
        };
        let policy = page_header(&state, &headers).await;
        assert_eq!(policy.as_ref().map(|p| p.to_str().unwrap()), sent);
    }
}

#[tokio::test]
async fn a_saved_storage_change_reaches_the_next_response() {
    let tmp = tempfile::tempdir().unwrap();
    let state = state(tmp.path(), SITE).await;
    assert_eq!(for_pages(&state).await, "");
    let mut config = crate::site_config::load(tmp.path()).await.unwrap();
    let storage = |address: &str| BackendConfig {
        backend_type: "s3".into(),
        endpoint: None,
        bucket: None,
        region: None,
        access_key: None,
        secret_key: None,
        public_url: Some(address.into()),
        path_style: false,
    };
    for (address, sources) in [
        (Some("https://one.example"), " https://one.example/"),
        (
            Some("https://second.example/b"),
            " https://second.example/b/",
        ),
        (None, ""),
    ] {
        match address {
            Some(address) => config
                .media
                .backends
                .insert("cold".into(), storage(address)),
            None => config.media.backends.remove("cold"),
        };
        crate::site_config::save(&config, tmp.path()).await.unwrap();
        assert_eq!(for_pages(&state).await, sources);
    }
}

#[tokio::test]
async fn an_unreadable_configuration_keeps_the_storages() {
    let tmp = tempfile::tempdir().unwrap();
    let config = [SITE, &s3("cold", "https://cdn.example")].concat();
    let state = state(tmp.path(), &config).await;
    for broken in [None, Some("title = ")] {
        assert_eq!(for_pages(&state).await, " https://cdn.example/");
        match broken {
            Some(text) => std::fs::write(tmp.path().join("sakka.toml"), text).unwrap(),
            None => std::fs::remove_file(tmp.path().join("sakka.toml")).unwrap(),
        }
        assert_eq!(for_pages(&state).await, " https://cdn.example/");
    }
}

#[test]
fn an_address_cannot_change_the_policy() {
    for (address, expected) in [
        (
            "https://cdn.example/a;script-src *",
            Some("https://cdn.example/a%3Bscript-src%20*/"),
        ),
        (
            "https://cdn.example/a,b",
            Some("https://cdn.example/a%2Cb/"),
        ),
        (
            "https://cdn.example/'unsafe-inline'\"",
            Some("https://cdn.example/%27unsafe-inline%27%22/"),
        ),
        (
            "https://cdn.example/a\r\nX-Injected: b",
            Some("https://cdn.example/aX-Injected:%20b/"),
        ),
        (
            "https://user:secret@cdn.example/a",
            Some("https://cdn.example/a/"),
        ),
        ("https://*/", None),
        ("https://*.example/a", None),
        ("https://cdn.example;script-src/a", None),
        ("https://cdn.example,b/a", None),
        ("https://'self'/a", None),
        ("https://[::1]/a", None),
        ("https://cdn.example/a?b", None),
        ("https://cdn.example/a#b", None),
        ("data:video/mp4,a", None),
        ("/media", None),
        ("", None),
    ] {
        assert_eq!(source(address).as_deref(), expected, "{address}");
    }
}

/// Writes `text`, padded to `length`, with the file time `time`.
fn write_at(path: &Path, text: &str, length: usize, time: SystemTime) {
    std::fs::write(path, format!("{text:\n<length$}")).unwrap();
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

#[tokio::test]
async fn a_broken_configuration_is_read_once_for_each_change() {
    let tmp = tempfile::tempdir().unwrap();
    let state = state(tmp.path(), SITE).await;
    let path = tmp.path().join("sakka.toml");
    let changed = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    write_at(&path, "title = ", 400, changed);
    assert_eq!(for_pages(&state).await, "");

    let repaired = [SITE, &s3("cold", "https://cdn.example")].concat();
    write_at(&path, &repaired, 400, changed);
    assert_eq!(for_pages(&state).await, "");

    write_at(&path, &repaired, 400, changed + Duration::from_secs(1));
    assert_eq!(for_pages(&state).await, " https://cdn.example/");
}

#[test]
fn a_policy_that_leaves_out_a_storage_is_recognised() {
    let source = "https://s3.example.com/bucket/";
    for (policy, named) in [
        ("default-src 'self'", false),
        ("default-src *; media-src 'self'", false),
        ("media-src https://s3.example.com/other/", false),
        ("media-src https://s3.example.com.evil", false),
        ("media-src http://s3.example.com", false),
        ("script-src 'self'", true),
        ("default-src 'self'; Media-Src https:", true),
        ("media-src https://s3.example.com", true),
        ("media-src s3.example.com/bucket/", true),
        ("default-src *", true),
    ] {
        assert_eq!(names(policy, "media-src", source), named, "{policy}");
    }
    let policy = "img-src 'self'; media-src https:";
    assert!(!names(policy, "img-src", source));
    assert!(names(policy, "media-src", source));
}
