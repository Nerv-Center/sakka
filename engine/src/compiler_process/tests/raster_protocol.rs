use super::*;
use crate::compiler_process::protocol::{WorkerRequest, read_request, read_worker_request};
use crate::compiler_process::{
    CompileError, MAX_CARD_PNG_BYTES, MAX_CARD_TEXT_BYTES, MAX_RASTER_INPUT_BYTES,
    MAX_REFUSAL_BYTES, MAX_STORED_IMAGE_BYTES,
};
use std::io::Cursor;
use std::sync::Arc;

fn card_text() -> CardText {
    CardText {
        site_card: false,
        site_title: "Hanami Weekly".into(),
        title: "桜 under the night sky".into(),
        summary: "A walk along the river.".into(),
        space_name: "Travel".into(),
        category_name: "Notes".into(),
        date: "2026-12-04".into(),
        tags: vec!["spring".into(), "夜".into()],
        bg: "#101418".into(),
        fg: "#f4f4f4".into(),
        accent: "#d9467a".into(),
        cover_focal: None,
    }
}

fn card_request(icon: Option<Vec<u8>>, cover: Option<Vec<u8>>) -> CardRequest {
    CardRequest {
        text: card_text(),
        icon: icon.map(Arc::new),
        cover: cover.map(Arc::new),
    }
}

fn clean_bytes() -> Vec<u8> {
    let mut bytes = vec![];
    write_clean_request(&mut bytes, "Photo.PNG", &[1, 2, 3, 0, 255]).unwrap();
    bytes
}

fn webp_bytes() -> Vec<u8> {
    let mut bytes = vec![];
    write_webp_request(&mut bytes, 82.5, &[9, 8, 7]).unwrap();
    bytes
}

fn card_bytes(request: &CardRequest) -> Vec<u8> {
    let mut bytes = vec![];
    write_card_request(&mut bytes, request).unwrap();
    bytes
}

fn frame(magic: &[u8], parts: &[&[u8]]) -> Vec<u8> {
    let mut bytes = magic.to_vec();
    for part in parts {
        bytes.extend_from_slice(part);
    }
    bytes
}

fn length(value: u64) -> [u8; 8] {
    value.to_be_bytes()
}

fn manifest_frame(magic: &[u8], manifest: &str) -> Vec<u8> {
    frame(
        magic,
        &[&length(manifest.len() as u64), manifest.as_bytes()],
    )
}

#[test]
fn each_request_round_trips() {
    let clean = read_clean_frame(&mut Cursor::new(&clean_bytes()[8..])).unwrap();
    assert_eq!(clean.filename, "Photo.PNG");
    assert_eq!(clean.data, [1, 2, 3, 0, 255]);

    let webp = read_webp_frame(&mut Cursor::new(&webp_bytes()[8..])).unwrap();
    assert_eq!(webp.quality, 82.5);
    assert_eq!(webp.data, [9, 8, 7]);

    for (icon, cover) in [
        (Some(vec![1, 2]), Some(vec![3, 4, 5])),
        (Some(vec![6]), None),
        (None, Some(vec![7, 8])),
        (None, None),
        (Some(vec![]), Some(vec![])),
    ] {
        let request = card_request(icon.clone(), cover.clone());
        let card = read_card_frame(&mut Cursor::new(&card_bytes(&request)[8..])).unwrap();
        assert_eq!(card.text, card_text());
        assert_eq!(card.icon, icon);
        assert_eq!(card.cover, cover);
    }
}

#[test]
fn each_response_round_trips() {
    for outcome in [
        CleanOutcome::Unchanged,
        CleanOutcome::Cleaned(vec![1, 2, 3]),
        CleanOutcome::Refused("unsupported colour type".into()),
    ] {
        let mut bytes = vec![];
        write_clean_outcome(&mut bytes, &outcome).unwrap();
        assert_eq!(
            read_clean_outcome(&mut Cursor::new(bytes)).unwrap(),
            outcome
        );
    }

    for outcome in [
        WebpOutcome::NotSmaller,
        WebpOutcome::Variant(vec![4, 5, 6]),
        WebpOutcome::Refused("WebP encoder init failed".into()),
    ] {
        let mut bytes = vec![];
        write_webp_outcome(&mut bytes, &outcome).unwrap();
        assert_eq!(read_webp_outcome(&mut Cursor::new(bytes)).unwrap(), outcome);
    }

    for outcome in [
        CardOutcome::Drawn {
            png: vec![137, 80, 78, 71],
            warning: None,
        },
        CardOutcome::Drawn {
            png: vec![137, 80, 78, 71],
            warning: Some("cover could not be decoded".into()),
        },
        CardOutcome::Refused("font missing".into()),
    ] {
        let mut bytes = vec![];
        write_card_outcome(&mut bytes, &outcome).unwrap();
        assert_eq!(read_card_outcome(&mut Cursor::new(bytes)).unwrap(), outcome);
    }

    let mut bytes = vec![];
    write_card_outcome(
        &mut bytes,
        &CardOutcome::Drawn {
            png: vec![1],
            warning: Some(String::new()),
        },
    )
    .unwrap();
    assert_eq!(
        read_card_outcome(&mut Cursor::new(bytes)).unwrap(),
        CardOutcome::Drawn {
            png: vec![1],
            warning: None,
        }
    );
}

#[test]
fn request_lengths_are_checked_before_allocating() {
    let over_input = length(MAX_RASTER_INPUT_BYTES as u64 + 1);
    let over_image = length(MAX_STORED_IMAGE_BYTES as u64 + 1);
    let over_text = length(MAX_CARD_TEXT_BYTES as u64 + 1);
    let huge = length(u64::MAX);
    let clean_manifest = r#"{"filename":"a.png"}"#;
    let webp_manifest = r#"{"quality":80.0}"#;
    let card_manifest = serde_json::to_string(&card_text()).unwrap();
    let frames = [
        frame(
            b"SAKKAI01",
            &[&manifest_frame(b"", clean_manifest), &over_input],
        ),
        frame(b"SAKKAI01", &[&manifest_frame(b"", clean_manifest), &huge]),
        frame(b"SAKKAI01", &[&huge]),
        frame(
            b"SAKKAW01",
            &[&manifest_frame(b"", webp_manifest), &over_input],
        ),
        frame(b"SAKKAW01", &[&huge]),
        frame(
            b"SAKKAO01",
            &[
                &manifest_frame(b"", &card_manifest),
                &[0],
                &[1],
                &over_image,
            ],
        ),
        frame(
            b"SAKKAO01",
            &[&manifest_frame(b"", &card_manifest), &[1], &over_image],
        ),
        frame(
            b"SAKKAO01",
            &[&manifest_frame(b"", &card_manifest), &[1], &huge],
        ),
        frame(b"SAKKAO01", &[&over_text]),
        frame(b"SAKKAO01", &[&huge]),
    ];
    for bytes in frames {
        assert!(
            matches!(
                read_worker_request(&mut Cursor::new(&bytes)),
                Err(CompileError::InputLimit)
            ),
            "{:?}",
            &bytes[..8]
        );
    }

    let oversized = vec![0; MAX_RASTER_INPUT_BYTES + 1];
    assert!(matches!(
        write_clean_request(&mut vec![], "a.png", &oversized),
        Err(CompileError::InputLimit)
    ));
    assert!(matches!(
        write_webp_request(&mut vec![], 80.0, &oversized),
        Err(CompileError::InputLimit)
    ));
    assert!(matches!(
        write_clean_request(&mut vec![], &"a".repeat(64 * 1024), &[]),
        Err(CompileError::InputLimit)
    ));
    let mut text = card_text();
    text.summary = "x".repeat(MAX_CARD_TEXT_BYTES);
    let request = CardRequest {
        text,
        icon: None,
        cover: None,
    };
    assert!(matches!(
        write_card_request(&mut vec![], &request),
        Err(CompileError::InputLimit)
    ));

    // Raw text under the cap whose JSON escaping takes it over.
    let mut text = card_text();
    text.summary = "\"".repeat(600 * 1024);
    let manifest = serde_json::to_vec(&text).unwrap();
    assert!(text.summary.len() < MAX_CARD_TEXT_BYTES && manifest.len() > MAX_CARD_TEXT_BYTES);
    let request = CardRequest {
        text,
        icon: None,
        cover: None,
    };
    assert!(matches!(
        write_card_request(&mut vec![], &request),
        Err(CompileError::InputLimit)
    ));
    let bytes = frame(
        b"SAKKAO01",
        &[&length(manifest.len() as u64), &manifest, &[0, 0]],
    );
    assert!(matches!(
        read_worker_request(&mut Cursor::new(bytes)),
        Err(CompileError::InputLimit)
    ));
}

#[test]
fn response_lengths_over_their_caps_are_output_limits() {
    let frames = [
        frame(
            b"SAKKAJ01",
            &[&[1], &length(MAX_STORED_IMAGE_BYTES as u64 + 1)],
        ),
        frame(b"SAKKAJ01", &[&[2], &length(MAX_REFUSAL_BYTES as u64 + 1)]),
        frame(b"SAKKAJ01", &[&[1], &length(u64::MAX)]),
    ];
    for bytes in frames {
        assert!(matches!(
            read_clean_outcome(&mut Cursor::new(bytes)),
            Err(CompileError::OutputLimit)
        ));
    }
    let frames = [
        frame(
            b"SAKKAX01",
            &[&[1], &length(MAX_RASTER_INPUT_BYTES as u64 + 1)],
        ),
        frame(b"SAKKAX01", &[&[2], &length(MAX_REFUSAL_BYTES as u64 + 1)]),
    ];
    for bytes in frames {
        assert!(matches!(
            read_webp_outcome(&mut Cursor::new(bytes)),
            Err(CompileError::OutputLimit)
        ));
    }
    let frames = [
        frame(b"SAKKAP01", &[&[1], &length(MAX_CARD_PNG_BYTES as u64 + 1)]),
        frame(
            b"SAKKAP01",
            &[
                &[1],
                &length(1),
                &[0],
                &length(MAX_REFUSAL_BYTES as u64 + 1),
            ],
        ),
        frame(b"SAKKAP01", &[&[2], &length(MAX_REFUSAL_BYTES as u64 + 1)]),
    ];
    for bytes in frames {
        assert!(matches!(
            read_card_outcome(&mut Cursor::new(bytes)),
            Err(CompileError::OutputLimit)
        ));
    }

    assert!(matches!(
        write_clean_outcome(
            &mut vec![],
            &CleanOutcome::Refused("x".repeat(MAX_REFUSAL_BYTES + 1))
        ),
        Err(CompileError::OutputLimit)
    ));
    assert!(matches!(
        write_webp_outcome(
            &mut vec![],
            &WebpOutcome::Variant(vec![0; MAX_RASTER_INPUT_BYTES + 1])
        ),
        Err(CompileError::OutputLimit)
    ));
    assert!(matches!(
        write_webp_outcome(
            &mut vec![],
            &WebpOutcome::Refused("x".repeat(MAX_REFUSAL_BYTES + 1))
        ),
        Err(CompileError::OutputLimit)
    ));
    assert!(matches!(
        write_card_outcome(
            &mut vec![],
            &CardOutcome::Drawn {
                png: vec![0; MAX_CARD_PNG_BYTES + 1],
                warning: None,
            }
        ),
        Err(CompileError::OutputLimit)
    ));
}

#[test]
fn wrong_magic_status_and_trailing_bytes_are_invalid() {
    let mut clean = vec![];
    write_clean_outcome(&mut clean, &CleanOutcome::Refused("no".into())).unwrap();
    let mut webp = vec![];
    write_webp_outcome(&mut webp, &WebpOutcome::Variant(vec![1])).unwrap();
    let mut card = vec![];
    write_card_outcome(&mut card, &CardOutcome::Refused("no".into())).unwrap();

    type Reader = fn(&[u8]) -> Result<(), CompileError>;
    let readers: [(Vec<u8>, Reader); 3] = [
        (clean, |bytes| {
            read_clean_outcome(&mut Cursor::new(bytes)).map(|_| ())
        }),
        (webp, |bytes| {
            read_webp_outcome(&mut Cursor::new(bytes)).map(|_| ())
        }),
        (card, |bytes| {
            read_card_outcome(&mut Cursor::new(bytes)).map(|_| ())
        }),
    ];
    for (valid, read) in readers {
        read(&valid).unwrap();
        let mut wrong_magic = valid.clone();
        wrong_magic[7] = b'9';
        let mut wrong_status = valid.clone();
        wrong_status[8] = 7;
        let mut trailing = valid.clone();
        trailing.push(0);
        for bytes in [wrong_magic, wrong_status, trailing] {
            assert!(matches!(read(&bytes), Err(CompileError::InvalidInput(_))));
        }
    }
    let mut card_status_zero = vec![];
    write_card_outcome(&mut card_status_zero, &CardOutcome::Refused("no".into())).unwrap();
    card_status_zero[8] = 0;
    assert!(matches!(
        read_card_outcome(&mut Cursor::new(card_status_zero)),
        Err(CompileError::InvalidInput(_))
    ));

    let manifest = serde_json::to_string(&card_text()).unwrap();
    for flags in [[2u8, 0], [0, 2]] {
        let bytes = frame(b"SAKKAO01", &[&manifest_frame(b"", &manifest), &flags[..]]);
        assert!(matches!(
            read_worker_request(&mut Cursor::new(bytes)),
            Err(CompileError::InvalidInput(_))
        ));
    }

    for mut bytes in [
        clean_bytes(),
        webp_bytes(),
        card_bytes(&card_request(None, None)),
    ] {
        assert!(read_worker_request(&mut Cursor::new(&bytes)).is_ok());
        bytes.push(0);
        assert!(matches!(
            read_worker_request(&mut Cursor::new(bytes)),
            Err(CompileError::InvalidInput(_))
        ));
    }
}

#[test]
fn refusal_text_loses_control_characters() {
    let text = "bad\u{1b}[31m\nname";
    let mut bytes = vec![];
    write_clean_outcome(&mut bytes, &CleanOutcome::Refused(text.into())).unwrap();
    assert_eq!(
        read_clean_outcome(&mut Cursor::new(bytes)).unwrap(),
        CleanOutcome::Refused("bad[31mname".into())
    );
    let mut bytes = vec![];
    write_webp_outcome(&mut bytes, &WebpOutcome::Refused(text.into())).unwrap();
    assert_eq!(
        read_webp_outcome(&mut Cursor::new(bytes)).unwrap(),
        WebpOutcome::Refused("bad[31mname".into())
    );
    let mut bytes = vec![];
    write_card_outcome(&mut bytes, &CardOutcome::Refused(text.into())).unwrap();
    assert_eq!(
        read_card_outcome(&mut Cursor::new(bytes)).unwrap(),
        CardOutcome::Refused("bad[31mname".into())
    );
    let mut bytes = vec![];
    write_card_outcome(
        &mut bytes,
        &CardOutcome::Drawn {
            png: vec![1],
            warning: Some(text.into()),
        },
    )
    .unwrap();
    assert_eq!(
        read_card_outcome(&mut Cursor::new(bytes)).unwrap(),
        CardOutcome::Drawn {
            png: vec![1],
            warning: Some("bad[31mname".into()),
        }
    );
}

#[test]
fn refusal_text_loses_line_separators_and_direction_overrides() {
    let text = "a\u{2028}b\u{2029}c\u{202A}\u{202B}\u{202C}\u{202D}\u{202E}d\
                \u{2066}\u{2067}\u{2068}\u{2069}e\u{200B}f";
    let mut bytes = vec![];
    write_clean_outcome(&mut bytes, &CleanOutcome::Refused(text.into())).unwrap();
    assert_eq!(
        read_clean_outcome(&mut Cursor::new(bytes)).unwrap(),
        CleanOutcome::Refused("abcde\u{200B}f".into())
    );
}

#[test]
fn long_text_is_cut_at_a_character_boundary() {
    // The cut at 1024 bytes falls on a boundary for the first input and
    // inside a character for the other two.
    for (input, kept) in [
        ("é".repeat(600), MAX_REFUSAL_BYTES),
        (format!("a{}", "é".repeat(600)), MAX_REFUSAL_BYTES - 1),
        ("€".repeat(400), MAX_REFUSAL_BYTES - 1),
    ] {
        let cut = fit_text(input.clone());
        assert_eq!(cut.len(), kept);
        assert!(std::str::from_utf8(cut.as_bytes()).is_ok());
        assert!(input.starts_with(&cut));
    }
    assert_eq!(fit_text("short".into()), "short");
}

#[test]
fn the_card_manifest_refuses_unknown_fields() {
    let mut manifest = serde_json::to_value(card_text()).unwrap();
    manifest["extra"] = serde_json::Value::Bool(true);
    let bytes = frame(
        b"SAKKAO01",
        &[&manifest_frame(b"", &manifest.to_string()), &[0, 0]],
    );
    assert!(matches!(
        read_worker_request(&mut Cursor::new(bytes)),
        Err(CompileError::InvalidInput(_))
    ));
}

#[test]
fn a_quality_that_is_not_finite_is_refused() {
    for quality in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(matches!(
            write_webp_request(&mut vec![], quality, &[1]),
            Err(CompileError::InvalidInput(_))
        ));
    }
    // A JSON number beyond f32's range reads as infinity.
    let bytes = frame(
        b"SAKKAW01",
        &[
            &manifest_frame(b"", r#"{"quality":1e39}"#),
            &length(1),
            &[1],
        ],
    );
    assert!(matches!(
        read_worker_request(&mut Cursor::new(bytes)),
        Err(CompileError::InvalidInput(_))
    ));
}

#[test]
fn the_worker_dispatches_each_new_magic() {
    let card = card_bytes(&card_request(Some(vec![1]), None));
    match read_worker_request(&mut Cursor::new(clean_bytes())) {
        Ok(WorkerRequest::Clean(request)) => assert_eq!(request.filename, "Photo.PNG"),
        _ => panic!("A clean frame read as another request"),
    }
    match read_worker_request(&mut Cursor::new(webp_bytes())) {
        Ok(WorkerRequest::Webp(request)) => assert_eq!(request.data, [9, 8, 7]),
        _ => panic!("A WebP frame read as another request"),
    }
    match read_worker_request(&mut Cursor::new(&card)) {
        Ok(WorkerRequest::Card(input)) => assert_eq!(input.icon, Some(vec![1])),
        _ => panic!("A card frame read as another request"),
    }
    for bytes in [clean_bytes(), webp_bytes(), card] {
        assert!(matches!(
            read_request(&mut Cursor::new(bytes)),
            Err(CompileError::InvalidInput(_))
        ));
    }
}

/// A clean response that claims a cleaned image at the cap and then ends.
fn claimed_but_missing_image() -> Vec<u8> {
    frame(
        b"SAKKAJ01",
        &[&[1], &length(MAX_STORED_IMAGE_BYTES as u64), &[1, 2, 3]],
    )
}

#[test]
fn a_frame_shorter_than_its_length_is_an_error() {
    let result = read_clean_outcome(&mut Cursor::new(claimed_but_missing_image()));
    assert!(
        matches!(result, Err(CompileError::Protocol(_))),
        "{result:?}"
    );
    let bytes = frame(
        b"SAKKAI01",
        &[
            &manifest_frame(b"", r#"{"filename":"a.png"}"#),
            &length(4),
            &[1, 2, 3],
        ],
    );
    assert!(matches!(
        read_worker_request(&mut Cursor::new(bytes)),
        Err(CompileError::Protocol(_))
    ));
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
#[ignore = "reads this process's peak memory; run it alone"]
fn a_claimed_length_reserves_no_memory_before_its_bytes_arrive() {
    const MIB: u64 = 1024 * 1024;
    let bytes = claimed_but_missing_image();
    let before = crate::compiler_process::tests::support::peak_memory_bytes();
    let result = read_clean_outcome(&mut Cursor::new(bytes));
    let after = crate::compiler_process::tests::support::peak_memory_bytes();
    let growth = after.saturating_sub(before);
    eprintln!(
        "peak memory {} MiB before, {} MiB after, grew by {} MiB",
        before / MIB,
        after / MIB,
        growth / MIB
    );
    assert!(result.is_err(), "{result:?}");
    assert!(
        growth < 64 * MIB,
        "peak memory grew by {} MiB",
        growth / MIB
    );
}

#[test]
fn a_webp_variant_must_start_like_a_webp_file() {
    let mut webp = b"RIFF\x10\0\0\0WEBPVP8 ".to_vec();
    check_webp_variant(&webp).unwrap();
    for bad in [&b"RIFF\x10\0\0\0WAVE"[..], b"<html></html>", b"RIFF", b""] {
        assert!(matches!(
            check_webp_variant(bad),
            Err(CompileError::Protocol(_))
        ));
    }
    webp[8] = b'X';
    assert!(check_webp_variant(&webp).is_err());
}

#[test]
fn a_card_must_be_a_png_of_the_social_card_size() {
    let card = crate::compiler_process::tests::support::blank_png(1200, 630);
    check_card_png(&card).unwrap();
    for (width, height) in [(1200, 631), (1199, 630), (1, 1)] {
        let png = crate::compiler_process::tests::support::png_header(width, height);
        assert!(matches!(
            check_card_png(&png),
            Err(CompileError::Protocol(_))
        ));
    }
    let mut not_png = card.clone();
    not_png[1] = b'X';
    for bad in [&not_png[..], &card[..20], b"<svg></svg>", b""] {
        assert!(matches!(
            check_card_png(bad),
            Err(CompileError::Protocol(_))
        ));
    }
}

/// Gives at most 8,000 bytes per read, as a pipe does.
struct Trickle(Cursor<Vec<u8>>);
impl std::io::Read for Trickle {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let end = buffer.len().min(8_000);
        self.0.read(&mut buffer[..end])
    }
}

#[test]
fn a_read_buffer_is_exactly_its_frame_length() {
    let length = 3 * 1024 * 1024 + 7;
    let mut frame = (length as u64).to_be_bytes().to_vec();
    frame.extend(std::iter::repeat_n(1u8, length));
    let bytes = read_sized(
        &mut Trickle(Cursor::new(frame)),
        MAX_STORED_IMAGE_BYTES,
        output_limit,
    )
    .unwrap();
    assert_eq!((bytes.len(), bytes.capacity()), (length, length));
}
