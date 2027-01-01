//! Navigation links in the instance settings (`site.nav_links`) are written
//! into `href` on every page that has no published navigation. A site admin
//! without operator rights may change them, so a URL whose scheme runs script
//! or carries a document must be refused: by `PATCH /settings/instance` and
//! by a settings import with 400, and by the settings validator itself.

use super::support::{Actor, Site};
use crate::api::settings_manifest::{SettingScope, validate_patch};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

/// The two URLs that leave HTML attribute context for a script or a document.
const HOSTILE: [&str; 2] = ["javascript:x", "data:text/html,x"];

/// The stored form of `site.nav_links`: a JSON array encoded as a string.
fn nav_links(url: &str) -> Value {
    json!(json!([{"label": "x", "url": url}]).to_string())
}

#[tokio::test]
async fn a_site_admin_cannot_save_a_script_url_as_a_navigation_link() {
    let site = Site::build().await;
    let ordinary = site
        .call(
            Actor::SiteAdmin,
            Method::PATCH,
            "/settings/instance",
            Some(json!({"site.nav_links": nav_links("https://example.com/")})),
        )
        .await;
    assert_eq!(
        ordinary.status,
        StatusCode::OK,
        "a site admin saves an https link: {}",
        ordinary.text()
    );

    for url in HOSTILE {
        let reply = site
            .call(
                Actor::SiteAdmin,
                Method::PATCH,
                "/settings/instance",
                Some(json!({"site.nav_links": nav_links(url)})),
            )
            .await;
        assert_eq!(
            reply.status,
            StatusCode::BAD_REQUEST,
            "{url}: {}",
            reply.text()
        );
    }
    let stored = sakka_db::settings::get(&site.state.pool, "site.nav_links")
        .await
        .expect("read navigation links")
        .unwrap_or_default();
    for url in HOSTILE {
        assert!(!stored.contains(url), "{url} was stored: {stored}");
    }
}

/// An export lists the settings its sakka did not declare under `extra`. One
/// that is declared by now is checked there too.
#[tokio::test]
async fn a_settings_import_cannot_store_a_script_url_as_a_navigation_link() {
    let site = Site::build().await;
    for part in ["settings", "extra"] {
        let import = |url: &str| {
            let mut body = json!({ "version": 2, "settings": {} });
            body[part] = json!({ "site.nav_links": nav_links(url) });
            site.call(
                Actor::Operator,
                Method::POST,
                "/admin/settings/import",
                Some(body),
            )
        };
        let ordinary = format!("https://example.com/{part}");
        let reply = import(&ordinary).await;
        assert_eq!(reply.status, StatusCode::OK, "{part}: {}", reply.text());
        for url in HOSTILE {
            let reply = import(url).await;
            assert_eq!(
                reply.status,
                StatusCode::BAD_REQUEST,
                "{part} {url}: {}",
                reply.text()
            );
        }
        let stored = sakka_db::settings::get(&site.state.pool, "site.nav_links")
            .await
            .expect("read navigation links")
            .unwrap_or_default();
        assert!(stored.contains(&ordinary), "{part}: {stored}");
    }
}

#[test]
fn the_settings_validator_refuses_script_and_data_urls_in_navigation_links() {
    let patch = |url: &str| {
        let mut patch = serde_json::Map::new();
        patch.insert("site.nav_links".into(), nav_links(url));
        patch
    };
    for url in [
        "https://example.com/",
        "/about",
        "about/team",
        "#contact",
        "mailto:editor@example.com",
        "tel:+4912345",
    ] {
        assert!(
            validate_patch(SettingScope::Instance, &patch(url)).is_ok(),
            "{url} is refused"
        );
    }
    let spellings = [
        "JavaScript:x",
        " javascript:x",
        "java\tscript:x",
        "vbscript:x",
    ];
    for url in HOSTILE.into_iter().chain(spellings) {
        assert!(
            validate_patch(SettingScope::Instance, &patch(url)).is_err(),
            "{url} is accepted"
        );
    }
}
