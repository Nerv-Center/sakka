//! Raster requests answered by the worker entry in this process.
//!
//! Each limit test pairs a file at the limit, which must succeed, with one just
//! over it, so the test fails if the limit is removed.

use crate::compiler_process::{
    raster::{
        CardOutcome, CardRequest, CardText, CleanOutcome, WebpOutcome, read_card_outcome,
        read_clean_outcome, read_webp_outcome, write_card_request, write_clean_request,
        write_webp_request,
    },
    tests::support::{blank_png, png_header, png_size, test_png},
    worker::run_worker,
};
use sakka_content::render::og;
use std::io::Cursor;
use std::sync::Arc;

/// The image crate's text for a decode refused by its allocation limit.
const MEMORY_LIMIT: &str = "Memory limit exceeded";
/// A header whose decoded RGBA size, 324 MB, is over the card decoder's
/// 256 MiB, with sides inside its 20,000 px.
const OVER_CARD_ALLOCATION: u32 = 9_000;
/// A header whose decoded RGBA size, 576 MB, is over the upload decoder's
/// 512 MiB, with sides inside its 30,000 px.
const OVER_UPLOAD_ALLOCATION: u32 = 12_000;
const ICON_WARNING: &str = "site icon left out of the social card: failed to decode site icon";

fn answer(request: Vec<u8>) -> Cursor<Vec<u8>> {
    let mut output = Vec::new();
    run_worker(Cursor::new(request), &mut output).unwrap();
    Cursor::new(output)
}

fn clean(filename: &str, data: &[u8]) -> CleanOutcome {
    let mut request = Vec::new();
    write_clean_request(&mut request, filename, data).unwrap();
    read_clean_outcome(&mut answer(request)).unwrap()
}

fn webp(quality: f32, data: &[u8]) -> WebpOutcome {
    let mut request = Vec::new();
    write_webp_request(&mut request, quality, data).unwrap();
    read_webp_outcome(&mut answer(request)).unwrap()
}

/// Every field differs, so a field mapped to the wrong place changes the card.
fn card_text(site_card: bool) -> CardText {
    CardText {
        site_card,
        site_title: "Hanami Weekly".into(),
        title: "Cherry blossoms under the night sky".into(),
        summary: "A walk along the river.".into(),
        space_name: "Travel".into(),
        category_name: "Notes".into(),
        date: "2026-12-04".into(),
        tags: vec!["spring".into(), "night".into()],
        bg: "#101418".into(),
        fg: "#f4f4f4".into(),
        accent: "#d9467a".into(),
        cover_focal: None,
    }
}

fn colors(text: &CardText) -> og::ThemeColors {
    og::ThemeColors {
        bg: text.bg.clone(),
        fg: text.fg.clone(),
        accent: text.accent.clone(),
    }
}

fn card(text: CardText, icon: Option<Vec<u8>>, cover: Option<Vec<u8>>) -> CardOutcome {
    let mut request = Vec::new();
    write_card_request(
        &mut request,
        &CardRequest {
            text,
            icon: icon.map(Arc::new),
            cover: cover.map(Arc::new),
        },
    )
    .unwrap();
    read_card_outcome(&mut answer(request)).unwrap()
}

fn drawn(outcome: CardOutcome) -> (Vec<u8>, Option<String>) {
    match outcome {
        CardOutcome::Drawn { png, warning } => (png, warning),
        outcome => panic!("{outcome:?}"),
    }
}

#[test]
fn cleaning_a_png_matches_sanitize_image() {
    let png = test_png(64, 48);
    let expected = baitai_media::sanitize_image(&png, "x.png")
        .unwrap()
        .unwrap();
    assert_eq!(clean("x.png", &png), CleanOutcome::Cleaned(expected));
}

#[test]
fn cleaning_a_video_name_is_unchanged() {
    assert_eq!(clean("x.mp4", &test_png(64, 48)), CleanOutcome::Unchanged);
}

#[test]
fn a_corrupt_png_is_refused_with_the_decoder_reason() {
    assert_eq!(
        clean("x.png", b"\x89PNG\r\n\x1a\nnot a png"),
        CleanOutcome::Refused("failed to decode PNG for sanitization".into())
    );
}

#[test]
fn a_png_over_the_side_limit_is_refused() {
    let outcome = clean("x.png", &test_png(30_000, 1));
    assert!(matches!(outcome, CleanOutcome::Cleaned(_)), "{outcome:?}");
    assert_eq!(
        clean("x.png", &test_png(30_001, 1)),
        CleanOutcome::Refused("failed to decode PNG for sanitization".into())
    );
}

#[test]
fn a_png_over_the_allocation_limit_is_refused() {
    let within = baitai_media::sanitize_image(&png_header(100, 100), "x.png").unwrap_err();
    assert!(!format!("{within:#}").contains(MEMORY_LIMIT), "{within:#}");
    let over = png_header(OVER_UPLOAD_ALLOCATION, OVER_UPLOAD_ALLOCATION);
    let error = baitai_media::sanitize_image(&over, "x.png").unwrap_err();
    assert!(format!("{error:#}").contains(MEMORY_LIMIT), "{error:#}");
    assert_eq!(
        clean("x.png", &over),
        CleanOutcome::Refused("failed to decode PNG for sanitization".into())
    );
}

#[test]
fn a_webp_variant_matches_to_webp_at_the_requested_quality() {
    let png = test_png(256, 256);
    let expected = baitai_media::image::to_webp(&png, 30.0)
        .unwrap()
        .expect("a WebP variant");
    assert!(expected.starts_with(b"RIFF"));
    let default_quality = baitai_media::image::to_webp(&png, 80.0).unwrap();
    assert_ne!(default_quality.as_ref(), Some(&expected));
    assert_eq!(webp(30.0, &png), WebpOutcome::Variant(expected));
}

#[test]
fn a_webp_variant_not_smaller_than_its_source_is_not_kept() {
    let png = test_png(4, 4);
    assert_eq!(baitai_media::image::to_webp(&png, 100.0).unwrap(), None);
    assert_eq!(webp(100.0, &png), WebpOutcome::NotSmaller);
}

#[test]
fn a_corrupt_image_refuses_the_webp_variant_with_the_decoder_reason() {
    let outcome = webp(80.0, b"\x89PNG\r\n\x1a\nnot a png");
    assert!(
        matches!(&outcome, WebpOutcome::Refused(reason)
            if reason.starts_with("Failed to decode image for WebP conversion: ")),
        "{outcome:?}"
    );
}

#[test]
fn an_image_over_the_decode_limits_refuses_the_webp_variant() {
    let outcome = webp(80.0, &test_png(30_001, 1));
    assert!(
        matches!(&outcome, WebpOutcome::Refused(reason)
            if reason.starts_with("Failed to decode image for WebP conversion: ")),
        "{outcome:?}"
    );
    let over = png_header(OVER_UPLOAD_ALLOCATION, OVER_UPLOAD_ALLOCATION);
    let outcome = webp(80.0, &over);
    assert!(
        matches!(&outcome, WebpOutcome::Refused(reason) if reason.contains(MEMORY_LIMIT)),
        "{outcome:?}"
    );
}

#[test]
fn a_post_card_matches_generate_og_image() {
    let text = card_text(false);
    let icon = test_png(64, 64);
    let cover = test_png(1600, 900);
    let prepared = og::prepare_icon(&icon).unwrap();
    let expected = og::generate_og_image(&og::OgParams {
        site_title: &text.site_title,
        title: &text.title,
        summary: &text.summary,
        space_name: &text.space_name,
        category_name: &text.category_name,
        date: &text.date,
        tags: &text.tags,
        colors: &colors(&text),
        icon_png: Some(&prepared),
        cover_bytes: Some(&cover),
        cover_focal: None,
    })
    .unwrap();
    let (png, warning) = drawn(card(text, Some(icon), Some(cover)));
    assert_eq!(warning, None);
    assert_eq!(png_size(&png), (1200, 630));
    assert!(
        png == expected,
        "the worker's card differs from generate_og_image"
    );
}

#[test]
fn the_site_card_matches_generate_site_card() {
    let text = card_text(true);
    let icon = test_png(64, 64);
    let prepared = og::prepare_icon(&icon).unwrap();
    let expected = og::generate_site_card(
        &text.site_title,
        &text.summary,
        &colors(&text),
        Some(&prepared),
    )
    .unwrap();
    let (png, warning) = drawn(card(text, Some(icon), None));
    assert_eq!(warning, None);
    assert_eq!(png_size(&png), (1200, 630));
    assert!(
        png == expected,
        "the worker's card differs from generate_site_card"
    );
}

#[test]
fn an_icon_over_the_side_limit_is_left_out_with_a_warning() {
    let (_, warning) = drawn(card(card_text(false), Some(test_png(20_000, 1)), None));
    assert_eq!(warning, None);
    let (png, warning) = drawn(card(card_text(false), Some(test_png(20_001, 1)), None));
    assert_eq!(warning.as_deref(), Some(ICON_WARNING));
    assert_eq!(png_size(&png), (1200, 630));
}

#[test]
fn an_icon_over_the_allocation_limit_is_left_out_with_a_warning() {
    let within = og::prepare_icon(&png_header(100, 100)).unwrap_err();
    assert!(!format!("{within:#}").contains(MEMORY_LIMIT), "{within:#}");
    let over = png_header(OVER_CARD_ALLOCATION, OVER_CARD_ALLOCATION);
    let error = og::prepare_icon(&over).unwrap_err();
    assert!(format!("{error:#}").contains(MEMORY_LIMIT), "{error:#}");
    let (_, warning) = drawn(card(card_text(false), Some(over), None));
    assert_eq!(warning.as_deref(), Some(ICON_WARNING));
}

#[test]
fn a_cover_over_the_side_limit_refuses_the_card() {
    // 20,000 columns is the cover decoder's side limit.
    drawn(card(card_text(false), None, Some(blank_png(20_000, 630))));
    assert_eq!(
        card(card_text(false), None, Some(blank_png(20_001, 630))),
        CardOutcome::Refused("failed to decode cover image".into())
    );
}

#[test]
fn a_cover_over_the_allocation_limit_refuses_the_card() {
    let text = card_text(false);
    let draw = |cover: &[u8]| {
        og::generate_og_image(&og::OgParams {
            site_title: &text.site_title,
            title: &text.title,
            summary: &text.summary,
            space_name: &text.space_name,
            category_name: &text.category_name,
            date: &text.date,
            tags: &text.tags,
            colors: &colors(&text),
            icon_png: None,
            cover_bytes: Some(cover),
            cover_focal: None,
        })
        .unwrap_err()
    };
    let within = draw(&png_header(100, 100));
    assert!(!format!("{within:#}").contains(MEMORY_LIMIT), "{within:#}");
    let over = png_header(OVER_CARD_ALLOCATION, OVER_CARD_ALLOCATION);
    let error = draw(&over);
    assert!(format!("{error:#}").contains(MEMORY_LIMIT), "{error:#}");
    assert_eq!(
        card(card_text(false), None, Some(over)),
        CardOutcome::Refused("failed to decode cover image".into())
    );
}
