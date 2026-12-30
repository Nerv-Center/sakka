//! Theme names that differ from a protected theme only in letter case. On a
//! case-insensitive filesystem `HARBOUR` and `harbour` are one folder, while
//! the server's checks for the site's default theme and for the read-only
//! built-in theme compare the exact spelling.
//!
//! The tests assert that deleting the default theme or the built-in theme
//! under another spelling, and writing a file, a font or a card into the
//! built-in theme under another spelling, are refused, and that the theme
//! folders and their settings rows are unchanged.

use super::support::{DEFAULT_THEME, Site};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

/// Every file under `root`, by relative path, with its bytes.
fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    walkdir::WalkDir::new(root)
        .into_iter()
        .map(|entry| entry.expect("walk theme folder"))
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| {
            let relative = entry
                .path()
                .strip_prefix(root)
                .expect("entry under root")
                .to_string_lossy()
                .replace('\\', "/");
            (
                relative,
                std::fs::read(entry.path()).expect("read theme file"),
            )
        })
        .collect()
}

/// One stored setting for `theme`, as the theme editor writes them.
async fn store_a_setting(site: &Site, theme: &str) {
    sakka_db::theme_configs::set(
        &site.state.pool,
        theme,
        "default",
        "tokens",
        &json!({ "color.accent": "#0f766e" }),
    )
    .await
    .expect("theme setting");
}

async fn settings_of(site: &Site, theme: &str) -> usize {
    sakka_db::theme_configs::get_all(&site.state.pool, theme)
        .await
        .expect("theme settings")
        .len()
}

#[tokio::test]
async fn an_operator_cannot_delete_the_default_theme_by_changing_its_case() {
    let site = Site::open().await;
    site.install_default_theme();
    let created = site
        .call(
            &site.admin,
            "POST",
            "/themes",
            json!({ "name": "Harbour", "from": DEFAULT_THEME }),
        )
        .await;
    assert!(
        created.status.is_success(),
        "harbour is created: {created:?}"
    );
    store_a_setting(&site, "harbour").await;
    let set = site
        .call(
            &site.admin,
            "PATCH",
            "/settings/instance",
            json!({ "site.default_theme": "harbour" }),
        )
        .await;
    assert!(set.status.is_success(), "harbour is the default: {set:?}");
    let folder = site.project.join("themes/harbour");
    let before = tree(&folder);

    let reply = site
        .call(
            &site.admin,
            "DELETE",
            "/themes/HARBOUR",
            serde_json::Value::Null,
        )
        .await;

    assert!(
        reply.status.is_client_error(),
        "DELETE /themes/HARBOUR: {} {}",
        reply.status,
        reply.body
    );
    assert!(folder.is_dir(), "themes/harbour is kept");
    assert_eq!(tree(&folder), before, "themes/harbour is unchanged");
    assert_eq!(
        settings_of(&site, "harbour").await,
        1,
        "its setting is kept"
    );
}

#[tokio::test]
async fn an_operator_cannot_delete_the_built_in_theme_by_changing_its_case() {
    let site = Site::open().await;
    site.install_default_theme();
    store_a_setting(&site, DEFAULT_THEME).await;
    let folder = site.project.join("themes").join(DEFAULT_THEME);
    let before = tree(&folder);

    let reply = site
        .call(
            &site.admin,
            "DELETE",
            "/themes/Vanilla-Base",
            serde_json::Value::Null,
        )
        .await;

    assert!(
        reply.status.is_client_error(),
        "DELETE /themes/Vanilla-Base: {} {}",
        reply.status,
        reply.body
    );
    assert!(folder.is_dir(), "the built-in theme is kept");
    assert_eq!(tree(&folder), before, "the built-in theme is unchanged");
    assert_eq!(
        settings_of(&site, DEFAULT_THEME).await,
        1,
        "its setting is kept"
    );
}

/// A WOFF2 header the font upload accepts: signature, TrueType flavour,
/// declared length, one table.
fn font() -> Vec<u8> {
    let mut font = vec![0; 48];
    font[..4].copy_from_slice(b"wOF2");
    font[4..8].copy_from_slice(b"\0\x01\0\0");
    font[12..14].copy_from_slice(&1u16.to_be_bytes());
    let length = u32::try_from(font.len()).expect("font length");
    font[8..12].copy_from_slice(&length.to_be_bytes());
    font
}

#[tokio::test]
async fn an_operator_cannot_write_into_the_built_in_theme_by_changing_its_case() {
    let site = Site::open().await;
    site.install_default_theme();
    let folder = site.project.join("themes").join(DEFAULT_THEME);
    let before = tree(&folder);

    let file = site
        .call(
            &site.admin,
            "PUT",
            "/themes/Vanilla-Base/files/theme.toml",
            json!({ "content": "name = \"Overwritten\"\n" }),
        )
        .await;
    let upload = site
        .upload(
            &site.admin,
            "/themes/Vanilla-Base/fonts",
            "probe.woff2",
            "font/woff2",
            &font(),
        )
        .await;
    let card = site
        .call(
            &site.admin,
            "PUT",
            "/themes/Vanilla-Base/cards/probe-card",
            json!({
                "spec": { "style": "probe-card", "slots": [{ "region": "title", "source": "name" }] },
                "css": ".space-card--probe-card { color: red; }"
            }),
        )
        .await;

    let mut failures = Vec::new();
    for (what, reply) in [("theme file", file), ("font", upload), ("card", card)] {
        if !reply.status.is_client_error() {
            failures.push(format!("{what}: {} {}", reply.status, reply.body));
        }
    }
    if tree(&folder) != before {
        failures.push("the built-in theme's files changed".to_string());
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
