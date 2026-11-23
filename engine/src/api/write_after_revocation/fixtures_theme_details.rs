//! Fixtures for theme details: card and section styles, decoration, fonts,
//! theme import and the live style previews.

use super::fixtures::{
    Fixture, FixtureRequest, RequestBody, SetupFuture, body, empty, fixture, refuses,
    writes_nothing,
};
use super::world::{Actor, DEFAULT_THEME, World};
use axum::http::Method;
use serde_json::{Value, json};
use std::io::{Cursor, Write};

const THEME: &str = "waw-theme";
const BOUNDARY: &str = "waw-boundary";
const FONT: &str = "waw-font.woff2";

/// A theme that has only a manifest and a stylesheet, so style blocks have a
/// place to go.
fn install_minimal_theme(world: &World) {
    let theme = world.state.project_dir.join("themes").join(THEME);
    std::fs::create_dir_all(theme.join("static")).expect("theme directory");
    std::fs::write(theme.join("theme.toml"), "name = \"Waw\"\n").expect("theme manifest");
    std::fs::write(theme.join("static/style.css"), "/* base */\n").expect("theme stylesheet");
}

fn setup_minimal_theme(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        install_minimal_theme(world);
    })
}

fn setup_card(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        install_minimal_theme(world);
        world
            .setup_as(
                Actor::Operator,
                "PUT",
                &format!("/themes/{THEME}/cards/waw"),
                Some(card_body()),
            )
            .await;
    })
}

fn setup_section(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        install_minimal_theme(world);
        world
            .setup_as(
                Actor::Operator,
                "PUT",
                &format!("/themes/{THEME}/sections/waw"),
                Some(section_body()),
            )
            .await;
    })
}

fn setup_font(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        install_minimal_theme(world);
        let fonts = world
            .state
            .project_dir
            .join("themes")
            .join(THEME)
            .join("static/fonts");
        std::fs::create_dir_all(&fonts).expect("fonts directory");
        std::fs::write(fonts.join(FONT), woff2()).expect("font file");
    })
}

fn setup_preview_theme(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.install_default_theme(DEFAULT_THEME);
    })
}

fn card_body() -> Value {
    json!({
        "spec": {"style": "waw", "slots": [{"region": "title", "source": "name"}]},
        "css": ".space-card--waw .card-title { color: red; }",
    })
}

fn section_body() -> Value {
    json!({
        "spec": {"style": "waw", "slots": [{"region": "title", "source": "title"}]},
        "css": ".section--waw .item-title { color: blue; }",
    })
}

/// The smallest font file the upload check accepts: a 48-byte WOFF2 header.
fn woff2() -> Vec<u8> {
    let mut header = vec![0_u8; 48];
    header[0..4].copy_from_slice(b"wOF2");
    header[4..8].copy_from_slice(&[0, 1, 0, 0]);
    header[8..12].copy_from_slice(&48_u32.to_be_bytes());
    header[12..14].copy_from_slice(&1_u16.to_be_bytes());
    header
}

fn multipart(filename: &str, content_type: &str, bytes: &[u8]) -> RequestBody {
    let mut payload = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
    )
    .into_bytes();
    payload.extend_from_slice(bytes);
    payload.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    RequestBody::Raw {
        content_type: "multipart/form-data; boundary=waw-boundary",
        bytes: payload,
    }
}

fn raw(uri: impl Into<String>, body: RequestBody) -> FixtureRequest {
    FixtureRequest {
        uri: uri.into(),
        body,
    }
}

/// A theme archive the import accepts.
fn theme_archive() -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (path, data) in [
        (
            "theme.toml",
            &b"name = 'Waw Import'\ninherits = 'vanilla-base'\n"[..],
        ),
        ("static/style.css", &b"body { color: red; }"[..]),
    ] {
        zip.start_file(path, options).expect("archive entry");
        zip.write_all(data).expect("archive data");
    }
    zip.finish().expect("archive").into_inner()
}

fn card_put() -> Fixture {
    fixture(
        Method::PUT,
        "/themes/{name}/cards/{key}",
        Actor::Operator,
        Some(setup_minimal_theme),
        |_| body(format!("/themes/{THEME}/cards/waw"), card_body()),
    )
}

fn card_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/themes/{name}/cards/{key}",
        Actor::Operator,
        Some(setup_card),
        |_| empty(format!("/themes/{THEME}/cards/waw")),
    )
}

fn section_put() -> Fixture {
    fixture(
        Method::PUT,
        "/themes/{name}/sections/{key}",
        Actor::Operator,
        Some(setup_minimal_theme),
        |_| body(format!("/themes/{THEME}/sections/waw"), section_body()),
    )
}

fn section_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/themes/{name}/sections/{key}",
        Actor::Operator,
        Some(setup_section),
        |_| empty(format!("/themes/{THEME}/sections/waw")),
    )
}

fn decoration_put() -> Fixture {
    fixture(
        Method::PUT,
        "/themes/{name}/decoration",
        Actor::Operator,
        Some(setup_minimal_theme),
        |_| {
            body(
                format!("/themes/{THEME}/decoration?scope=default"),
                json!([{
                    "id": "a", "placement": "wallpaper", "visible": true,
                    "url": "/media/waw-banner.png", "filename": "waw-banner.png",
                    "size": "cover", "position": "center center"
                }]),
            )
        },
    )
}

fn font_upload() -> Fixture {
    fixture(
        Method::POST,
        "/themes/{name}/fonts",
        Actor::Operator,
        Some(setup_minimal_theme),
        |_| {
            raw(
                format!("/themes/{THEME}/fonts"),
                multipart(FONT, "font/woff2", &woff2()),
            )
        },
    )
}

fn font_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/themes/{name}/fonts/{filename}",
        Actor::Operator,
        Some(setup_font),
        |_| empty(format!("/themes/{THEME}/fonts/{FONT}")),
    )
}

fn theme_import() -> Fixture {
    fixture(
        Method::POST,
        "/themes/import",
        Actor::Operator,
        None,
        |_| {
            raw(
                "/themes/import",
                multipart("waw-import.zip", "application/zip", &theme_archive()),
            )
        },
    )
}

fn card_preview() -> Fixture {
    fixture(
        Method::POST,
        "/themes/{name}/card-preview",
        Actor::Operator,
        Some(setup_preview_theme),
        |_| {
            let mut preview = card_body();
            preview["key"] = json!("waw");
            body(format!("/themes/{DEFAULT_THEME}/card-preview"), preview)
        },
    )
}

fn section_preview() -> Fixture {
    fixture(
        Method::POST,
        "/themes/{name}/section-preview",
        Actor::Operator,
        Some(setup_preview_theme),
        |_| {
            let mut preview = section_body();
            preview["key"] = json!("waw");
            body(format!("/themes/{DEFAULT_THEME}/section-preview"), preview)
        },
    )
}

fn hero_preview() -> Fixture {
    fixture(
        Method::POST,
        "/themes/{name}/hero-preview",
        Actor::Operator,
        Some(setup_preview_theme),
        |_| {
            body(
                format!("/themes/{DEFAULT_THEME}/hero-preview"),
                json!({"hero_style": "focus", "decorator": "rune"}),
            )
        },
    )
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        card_put(),
        card_delete(),
        section_put(),
        section_delete(),
        decoration_put(),
        font_upload(),
        font_delete(),
        theme_import(),
    ]
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    vec![card_preview(), section_preview(), hero_preview()]
}

refuses! {
    card_put_refuses_after_revocation => card_put,
    card_delete_refuses_after_revocation => card_delete,
    section_put_refuses_after_revocation => section_put,
    section_delete_refuses_after_revocation => section_delete,
    decoration_put_refuses_after_revocation => decoration_put,
    font_upload_refuses_after_revocation => font_upload,
    font_delete_refuses_after_revocation => font_delete,
    theme_import_refuses_after_revocation => theme_import,
}

writes_nothing! {
    card_preview_makes_no_lasting_write => card_preview,
    section_preview_makes_no_lasting_write => section_preview,
    hero_preview_makes_no_lasting_write => hero_preview,
}
