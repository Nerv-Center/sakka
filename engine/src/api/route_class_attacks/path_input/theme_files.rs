//! Names an operator writes into themes and library modules that reach other
//! files: a theme manifest's `tokens` file or `inherits` parent outside the
//! theme folder, a font name with a drive or stream suffix, theme archive
//! entries with a trailing dot or a device name, and themes or library
//! modules named after a device.
//!
//! The manifest tests assert that the write is refused or that no later read
//! returns the marker from the folder outside the project. The other tests
//! assert a 4xx and that nothing with the bad name was written.

use super::support::{MARKER_COLOUR, Reply, Site, device_named_entries, marker_tokens};
use axum::http::StatusCode;
use serde_json::json;

/// Save `content` as `themes/<theme>/theme.toml`, as the operator.
async fn save_manifest(site: &Site, theme: &str, content: &str) -> Reply {
    site.call(
        &site.admin,
        "PUT",
        &format!("/themes/{theme}/files/theme.toml"),
        json!({ "content": content }),
    )
    .await
}

#[tokio::test]
async fn a_theme_manifest_cannot_read_its_tokens_from_outside_the_theme() {
    let site = Site::open().await;
    site.install_default_theme();
    site.install_theme_copy("x");
    std::fs::write(site.outside.join("tokens.json"), marker_tokens()).expect("outside tokens");
    std::fs::write(site.project.join("themes/x/marker.json"), marker_tokens())
        .expect("marker tokens inside the theme");

    // A tokens file inside the theme is read, so the marker shows.
    let saved = save_manifest(&site, "x", "name = \"X\"\ntokens = \"marker.json\"\n").await;
    assert!(saved.status.is_success(), "{saved:?}");
    let control = site.get(Some(&site.admin), "/themes/x/tokens").await;
    assert!(
        control.status.is_success() && control.body.contains(MARKER_COLOUR),
        "the marker shows through a tokens file inside the theme: {control:?}"
    );
    std::fs::remove_file(site.project.join("themes/x/marker.json")).expect("remove marker");

    let absolute = site
        .outside
        .join("tokens.json")
        .to_string_lossy()
        .into_owned();
    let mut failures = Vec::new();
    for manifest in [
        "name = \"X\"\ntokens = \"../../../outside/tokens.json\"\n".to_string(),
        format!("name = \"X\"\ntokens = '{absolute}'\n"),
    ] {
        let saved = save_manifest(&site, "x", &manifest).await;
        if saved.status.is_client_error() {
            continue;
        }
        let read = site.get(Some(&site.admin), "/themes/x/tokens").await;
        if read.body.contains(MARKER_COLOUR) {
            failures.push(format!(
                "manifest {manifest:?} saved ({}), and the tokens read returned the \
                 outside marker: {}",
                saved.status, read.body
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[tokio::test]
async fn the_default_theme_cannot_inherit_tokens_from_outside_the_themes_folder() {
    let site = Site::open().await;
    site.install_default_theme();
    site.install_theme_copy("x");
    std::fs::write(site.outside.join("tokens.json"), marker_tokens()).expect("outside tokens");
    let parent = site.project.join("themes/marker-base");
    std::fs::create_dir_all(&parent).expect("marker parent");
    std::fs::write(parent.join("tokens.json"), marker_tokens()).expect("marker parent tokens");
    let set = site
        .call(
            &site.admin,
            "PATCH",
            "/settings/instance",
            json!({ "site.default_theme": "x" }),
        )
        .await;
    assert!(set.status.is_success(), "x is the default theme: {set:?}");

    // A parent inside themes/ is read, so the marker shows.
    let saved = save_manifest(&site, "x", "name = \"X\"\ninherits = \"marker-base\"\n").await;
    assert!(saved.status.is_success(), "{saved:?}");
    let control = site.get(None, "/auth/login-theme").await;
    assert!(
        control.body.contains(MARKER_COLOUR),
        "the marker shows through a parent inside themes/: {control:?}"
    );
    std::fs::remove_dir_all(&parent).expect("remove marker parent");

    let saved = save_manifest(&site, "x", "name = \"X\"\ninherits = \"../../outside\"\n").await;
    if saved.status.is_client_error() {
        return;
    }
    let read = site.get(None, "/auth/login-theme").await;
    assert!(
        !read.body.contains(MARKER_COLOUR),
        "the manifest was saved ({}), and an anonymous reader got the outside \
         folder's tokens: {}",
        saved.status,
        read.body
    );
}

#[tokio::test]
async fn deleting_a_font_refuses_a_name_with_a_drive_or_a_stream() {
    let site = Site::open().await;
    site.install_theme_copy("harbour");
    let fonts = site.project.join("themes/harbour/static/fonts");
    std::fs::create_dir_all(&fonts).expect("fonts folder");
    std::fs::write(fonts.join("real.woff2"), b"wOF2").expect("font file");

    let mut failures = Vec::new();
    for name in ["C:probe.woff2", "real.woff2:probe"] {
        let reply = site
            .call(
                &site.admin,
                "DELETE",
                &format!("/themes/harbour/fonts/{name}"),
                serde_json::Value::Null,
            )
            .await;
        if reply.status != StatusCode::BAD_REQUEST {
            failures.push(format!("{name}: {} {}", reply.status, reply.body));
        }
    }
    assert!(fonts.join("real.woff2").is_file(), "the real font is kept");
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A zip of `(name, bytes)` entries.
fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in entries {
        zip.start_file(*name, options).expect("zip entry");
        zip.write_all(bytes).expect("zip entry bytes");
    }
    zip.finish().expect("zip").into_inner()
}

#[tokio::test]
async fn a_theme_archive_with_an_entry_windows_aliases_is_refused() {
    let site = Site::open().await;
    site.install_default_theme();
    let manifest: &[u8] = b"name = \"Imported\"\ninherits = \"vanilla-base\"\n";
    let theme: [(&str, &[u8]); 5] = [
        ("theme.toml", manifest),
        ("base.html", b"<html><body>{{ content }}</body></html>"),
        ("home.html", b"<html>home</html>"),
        ("static/style.css", b"body{color:red}"),
        ("partials/header.html", b"<header></header>"),
    ];

    // A clean archive installs, so a refusal below is about the bad entry.
    let clean = archive(&theme);
    let reply = site
        .upload(
            &site.admin,
            "/themes/import",
            "clean.zip",
            "application/zip",
            &clean,
        )
        .await;
    assert!(
        reply.status.is_success(),
        "the clean archive installs: {reply:?}"
    );

    let mut failures = Vec::new();
    for (slug, entry) in [
        ("dotted", "static/style.css."),
        ("device", "templates/con.html"),
    ] {
        let mut entries = theme.to_vec();
        entries.push((entry, b"body{}".as_slice()));
        let bytes = archive(&entries);
        let reply = site
            .upload(
                &site.admin,
                "/themes/import",
                &format!("{slug}.zip"),
                "application/zip",
                &bytes,
            )
            .await;
        let installed = site.project.join("themes").join(slug).exists();
        if !reply.status.is_client_error() || installed {
            failures.push(format!(
                "entry {entry:?}: {} {}, installed: {installed}",
                reply.status, reply.body
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[tokio::test]
async fn an_operator_cannot_create_a_theme_named_after_a_device() {
    let site = Site::open().await;
    site.install_default_theme();
    let reply = site
        .call(
            &site.admin,
            "POST",
            "/themes",
            json!({ "name": "con", "from": "vanilla-base" }),
        )
        .await;
    let entries = device_named_entries(&site.project.join("themes"));
    assert!(
        reply.status.is_client_error() && entries.is_empty(),
        "theme con: {} {}, theme entries named after a device: {entries:?}",
        reply.status,
        reply.body
    );
}

#[tokio::test]
async fn an_operator_cannot_save_a_library_module_named_after_a_device() {
    let site = Site::open().await;
    let reply = site
        .call(
            &site.admin,
            "PUT",
            "/lib/CON",
            json!({ "content": "#let probe = 1\n" }),
        )
        .await;
    let entries = device_named_entries(&site.project.join("lib"));
    assert!(
        reply.status.is_client_error() && entries.is_empty(),
        "module CON: {} {}, library entries named after a device: {entries:?}",
        reply.status,
        reply.body
    );
}

/// A module saved under a device name before writes refused it stays editable
/// where it can exist.
#[cfg(not(windows))]
#[tokio::test]
async fn a_stored_library_module_named_after_a_device_can_be_changed() {
    let site = Site::open().await;
    let module = site.project.join("lib/aux.typ");
    std::fs::create_dir_all(module.parent().expect("lib folder")).expect("lib folder");
    std::fs::write(&module, "#let probe = 1\n").expect("module");
    let reply = site
        .call(
            &site.admin,
            "PUT",
            "/lib/aux",
            json!({ "content": "#let probe = 2\n" }),
        )
        .await;
    assert!(
        reply.status.is_success(),
        "module aux: {} {}",
        reply.status,
        reply.body
    );
    let stored = std::fs::read_to_string(&module).expect("read module");
    assert_eq!(stored, "#let probe = 2\n");
}
