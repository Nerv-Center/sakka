//! Raster requests answered by the worker entry in this process.

use crate::compiler_process::{
    raster::{
        CardOutcome, CardRequest, CardText, CleanOutcome, read_card_outcome, read_clean_outcome,
        read_webp_outcome, write_card_request, write_clean_request, write_webp_request,
    },
    tests::support::{png_header, png_size, test_png},
    worker::run_worker,
};
use std::io::Cursor;
use std::sync::Arc;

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
    let outcome = clean("x.png", &png_header(30_001, 1));
    assert!(matches!(outcome, CleanOutcome::Refused(_)), "{outcome:?}");
}

#[test]
fn a_png_over_the_allocation_limit_is_refused() {
    let outcome = clean("x.png", &png_header(20_000, 20_000));
    assert!(matches!(outcome, CleanOutcome::Refused(_)), "{outcome:?}");
}

#[test]
fn a_webp_variant_is_returned() {
    let mut request = Vec::new();
    write_webp_request(&mut request, 80.0, &test_png(256, 256)).unwrap();
    let webp = read_webp_outcome(&mut answer(request))
        .unwrap()
        .expect("a WebP variant");
    assert!(webp.starts_with(b"RIFF"));
}

#[test]
fn a_post_card_is_drawn() {
    match card(card_text(false), None, Some(test_png(1600, 900))) {
        CardOutcome::Drawn { png, warning } => {
            assert_eq!(warning, None);
            assert_eq!(png_size(&png), (1200, 630));
        }
        outcome => panic!("{outcome:?}"),
    }
}

#[test]
fn the_site_card_is_drawn() {
    match card(card_text(true), None, None) {
        CardOutcome::Drawn { png, .. } => assert_eq!(png_size(&png), (1200, 630)),
        outcome => panic!("{outcome:?}"),
    }
}

#[test]
fn an_icon_over_the_limits_is_left_out_with_a_warning() {
    match card(card_text(false), Some(png_header(20_001, 20_001)), None) {
        CardOutcome::Drawn {
            warning: Some(warning),
            png,
        } => {
            assert!(
                warning.starts_with("site icon left out of the social card"),
                "{warning}"
            );
            assert_eq!(png_size(&png), (1200, 630));
        }
        outcome => panic!("{outcome:?}"),
    }
}

#[test]
fn a_cover_over_the_limits_refuses_the_card() {
    let outcome = card(card_text(false), None, Some(png_header(20_001, 1)));
    assert!(matches!(outcome, CardOutcome::Refused(_)), "{outcome:?}");
}
