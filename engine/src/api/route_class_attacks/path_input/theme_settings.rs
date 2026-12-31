//! Theme names that settings and queries pass to the server as folder names
//! under `themes/`: the site default and homepage theme settings, written
//! through the settings form or a settings import, the `theme` query of the
//! component settings read, and the theme in the address of the style lists.
//! A name of `..`, `.`, `../content` or an absolute folder points the server
//! at a folder outside `themes/`.
//!
//! The settings tests assert the name is refused with 400 and the stored
//! value stays, and that the public login and invitation theme answers then
//! hold nothing from a folder outside the project. The component and style
//! list tests assert a 400 or an answer without the marker from outside.

use super::support::{DEFAULT_THEME, MARKER_COLOUR, Reply, Site, marker_tokens, query_value};
use serde_json::json;

const THEME_KEYS: [&str; 2] = ["site.default_theme", "site.homepage_theme"];

/// A site with the default theme installed, so `themes/` exists, and the
/// marker token file at `<outside>/tokens.json`.
fn site_with_marker_outside(site: &Site) {
    site.install_default_theme();
    std::fs::write(site.outside.join("tokens.json"), marker_tokens()).expect("outside tokens");
}

async fn patch_setting(site: &Site, key: &str, value: &str) -> Reply {
    site.call(
        &site.admin,
        "PATCH",
        "/settings/instance",
        json!({ key: value }),
    )
    .await
}

/// The anonymous login and invitation theme answers, joined.
async fn public_auth_themes(site: &Site) -> String {
    let mut bodies = String::new();
    for uri in ["/auth/login-theme", "/auth/invite-theme"] {
        let reply = site.get(None, uri).await;
        assert!(reply.status.is_success(), "{uri}: {reply:?}");
        bodies.push_str(&reply.body);
    }
    bodies
}

/// The marker reaches the public login theme when a theme inside `themes/`
/// carries it, so its absence later means the outside file was not read.
async fn assert_marker_shows_through_a_theme_inside(site: &Site) {
    let inside = site.project.join("themes/marker-check");
    std::fs::create_dir_all(&inside).expect("marker theme");
    std::fs::write(inside.join("tokens.json"), marker_tokens()).expect("marker theme tokens");
    let set = patch_setting(site, "site.default_theme", "marker-check").await;
    assert!(set.status.is_success(), "set the marker theme: {set:?}");
    assert!(
        public_auth_themes(site).await.contains(MARKER_COLOUR),
        "the marker shows through a theme inside themes/"
    );
    let cleared = patch_setting(site, "site.default_theme", "").await;
    assert!(
        cleared.status.is_success(),
        "clear the setting: {cleared:?}"
    );
    assert!(
        !public_auth_themes(site).await.contains(MARKER_COLOUR),
        "the marker is gone with the setting cleared"
    );
}

#[tokio::test]
async fn a_site_admin_cannot_set_a_site_theme_to_a_folder_outside_themes() {
    let site = Site::open().await;
    site_with_marker_outside(&site);
    let outside = site.outside_text();
    let values = ["..", ".", "../content", outside.as_str()];

    let mut failures = Vec::new();
    for key in THEME_KEYS {
        for value in values {
            let before = site.setting(key).await;
            let reply = patch_setting(&site, key, value).await;
            let after = site.setting(key).await;
            if reply.status != axum::http::StatusCode::BAD_REQUEST || after != before {
                failures.push(format!(
                    "{key} = {value:?}: {} {}, stored {after:?} (was {before:?})",
                    reply.status, reply.body
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[tokio::test]
async fn the_public_login_theme_holds_nothing_from_a_default_theme_set_outside_themes() {
    let site = Site::open().await;
    site_with_marker_outside(&site);
    assert_marker_shows_through_a_theme_inside(&site).await;

    let reply = patch_setting(&site, "site.default_theme", &site.outside_text()).await;
    eprintln!("default theme outside: {} {}", reply.status, reply.body);

    let bodies = public_auth_themes(&site).await;
    assert!(
        !bodies.contains(MARKER_COLOUR),
        "an anonymous reader got the outside folder's tokens: {bodies}"
    );
}

#[tokio::test]
async fn a_settings_import_cannot_set_a_site_theme_to_a_folder_outside_themes() {
    let site = Site::open().await;
    site_with_marker_outside(&site);
    assert_marker_shows_through_a_theme_inside(&site).await;

    let mut failures = Vec::new();
    for value in ["..".to_string(), site.outside_text()] {
        for key in THEME_KEYS {
            // `extra` is for keys the server does not know.
            for body in [
                json!({ "version": 2, "settings": { key: value } }),
                json!({ "version": 2, "settings": {}, "extra": { key: value } }),
            ] {
                let before = site.setting(key).await;
                let reply = site
                    .call(&site.admin, "POST", "/admin/settings/import", body.clone())
                    .await;
                let after = site.setting(key).await;
                if reply.status != axum::http::StatusCode::BAD_REQUEST || after != before {
                    failures.push(format!(
                        "import {body}: {} {}, stored {after:?} (was {before:?})",
                        reply.status, reply.body
                    ));
                }
            }
        }
    }
    let bodies = public_auth_themes(&site).await;
    if bodies.contains(MARKER_COLOUR) {
        failures.push(format!(
            "an anonymous reader got the outside folder's tokens: {bodies}"
        ));
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A theme manifest whose spoiler component sets a marker label.
const MARKER_LABEL: &str = "outside-component-marker";

fn marker_manifest() -> String {
    format!("name = \"Marker\"\n\n[components.spoiler]\nreveal_label = \"{MARKER_LABEL}\"\n")
}

#[tokio::test]
async fn a_component_settings_read_cannot_name_a_theme_outside_themes() {
    let site = Site::open().await;
    site.install_default_theme();
    std::fs::write(site.outside.join("theme.toml"), marker_manifest()).expect("outside manifest");
    let inside = site.project.join("themes/marker-check");
    std::fs::create_dir_all(&inside).expect("marker theme");
    std::fs::write(inside.join("theme.toml"), marker_manifest()).expect("marker theme manifest");

    let control = site
        .get(
            Some(&site.admin),
            "/components/spoiler/config?theme=marker-check",
        )
        .await;
    assert!(control.status.is_success(), "{control:?}");
    assert!(
        control.body.contains(MARKER_LABEL),
        "the marker shows through a theme inside themes/: {}",
        control.body
    );

    let mut failures = Vec::new();
    for theme in ["../../outside".to_string(), site.outside_text()] {
        let reply = site
            .get(
                Some(&site.admin),
                &format!("/components/spoiler/config?theme={}", query_value(&theme)),
            )
            .await;
        let refused = reply.status == axum::http::StatusCode::BAD_REQUEST;
        if !refused && reply.body.contains(MARKER_LABEL) {
            failures.push(format!(
                "theme {theme:?}: {} returned the outside marker: {}",
                reply.status, reply.body
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    // The default theme is untouched by the reads.
    assert!(site.project.join("themes").join(DEFAULT_THEME).is_dir());
}

/// A theme manifest that declares one style of each listed kind, all under
/// the same marker key.
const MARKER_STYLES: &str = r#"name = "Marker"

[cards.outside-style-marker]
style = "outside-style-marker"

[sections.outside-style-marker]
style = "outside-style-marker"

[heroes.outside-style-marker]
style = "outside-style-marker"

[hero_decorators.outside-style-marker]
style = "outside-style-marker"
"#;

#[tokio::test]
async fn a_style_list_cannot_name_a_theme_outside_themes() {
    const MARKER: &str = "outside-style-marker";
    let site = Site::open().await;
    site.install_default_theme();
    std::fs::write(site.outside.join("theme.toml"), MARKER_STYLES).expect("outside manifest");
    let inside = site.project.join("themes/marker-check");
    std::fs::create_dir_all(&inside).expect("marker theme");
    std::fs::write(inside.join("theme.toml"), MARKER_STYLES).expect("marker theme manifest");

    let mut failures = Vec::new();
    for list in [
        "card-styles",
        "section-styles",
        "hero-styles",
        "hero-decorators",
    ] {
        let control = site
            .get(Some(&site.admin), &format!("/themes/marker-check/{list}"))
            .await;
        assert!(
            control.status.is_success() && control.body.contains(MARKER),
            "the marker shows through a theme inside themes/: {list} {control:?}"
        );
        for theme in ["../../outside".to_string(), site.outside_text()] {
            let reply = site
                .get(
                    Some(&site.admin),
                    &format!("/themes/{}/{list}", query_value(&theme)),
                )
                .await;
            if reply.body.contains(MARKER) {
                failures.push(format!(
                    "{list} of theme {theme:?}: {} returned the outside marker: {}",
                    reply.status, reply.body
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
