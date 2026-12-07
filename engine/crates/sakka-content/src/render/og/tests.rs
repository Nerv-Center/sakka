use super::*;

#[test]
fn test_extract_theme_colors_parses_root() {
    let css = r#"
:root {
  --bg: #1e1e2e;
  --fg: #cdd6f4;
  --accent: #f38ba8;
  --other: something;
}
body { color: var(--fg); }
"#;
    let colors = extract_theme_colors(css);
    assert_eq!(colors.bg, "#1e1e2e");
    assert_eq!(colors.fg, "#cdd6f4");
    assert_eq!(colors.accent, "#f38ba8");
}

#[test]
fn test_extract_theme_colors_fallback() {
    let colors = extract_theme_colors("");
    assert_eq!(colors.bg, "#1a1a2e");
    assert_eq!(colors.fg, "#ffffff");
    assert_eq!(colors.accent, "#e94560");
}

#[test]
fn test_extract_theme_colors_partial() {
    let css = ":root { --bg: #000; }";
    let colors = extract_theme_colors(css);
    assert_eq!(colors.bg, "#000");
    assert_eq!(colors.fg, "#ffffff"); // default
    assert_eq!(colors.accent, "#e94560"); // default
}

#[test]
fn test_wrap_text_short() {
    let lines = wrap_text("Hello world", 40, 3);
    assert_eq!(lines, vec!["Hello world"]);
}

#[test]
fn test_wrap_text_wraps() {
    let lines = wrap_text("This is a longer title that should wrap", 20, 3);
    assert!(lines.len() >= 2, "should wrap into multiple lines");
    assert!(lines[0].len() <= 20, "first line should respect max_chars");
}

#[test]
fn test_wrap_text_truncates_with_ellipsis() {
    let text = "word ".repeat(30);
    let lines = wrap_text(text.trim(), 20, 2);
    assert_eq!(lines.len(), 2);
    assert!(
        lines[1].ends_with("..."),
        "last line should end with ellipsis: {:?}",
        lines[1]
    );
}

#[test]
fn test_wrap_text_empty() {
    let lines = wrap_text("", 40, 3);
    assert!(lines.is_empty());
}

#[test]
fn test_xml_escape() {
    assert_eq!(
        xml_escape("<b>Hello & \"world\"</b>"),
        "&lt;b&gt;Hello &amp; &quot;world&quot;&lt;/b&gt;"
    );
}

#[test]
fn test_parse_hex_color() {
    assert_eq!(parse_hex_color("#ff0000"), (255, 0, 0));
    assert_eq!(parse_hex_color("#1a1a2e"), (26, 26, 46));
    assert_eq!(parse_hex_color("ffffff"), (255, 255, 255));
}

#[test]
fn test_theme_color_stays_inside_its_attribute() {
    let value = "#000\"/><circle r=\"9\"/><rect a=\"";
    let colors = ThemeColors {
        bg: value.to_string(),
        fg: value.to_string(),
        accent: value.to_string(),
    };
    let tags = ["tag".to_string()];
    let svg = build_svg(&OgParams {
        site_title: "Site",
        title: "Title",
        summary: "Summary",
        space_name: "",
        category_name: "",
        date: "2026-11-02",
        tags: &tags,
        colors: &colors,
        icon_png: None,
        cover_bytes: None,
    });
    assert!(!svg.contains("<circle"), "{svg}");
}

#[test]
fn test_card_is_generated_for_a_long_theme_color() {
    let value = format!("#000\"/>{}", "<g>".repeat(100_000));
    let colors = ThemeColors {
        bg: value.clone(),
        fg: value.clone(),
        accent: value,
    };
    let png = generate_site_card("Site", "Description", &colors, None).unwrap();
    assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
}

#[test]
fn test_generate_og_image_produces_png() {
    let colors = ThemeColors::default();
    let params = OgParams {
        site_title: "My Blog",
        title: "Hello World",
        summary: "A test post about things",
        space_name: "Blog",
        category_name: "General",
        date: "2026-03-07",
        tags: &["rust".to_string(), "blog".to_string()],
        colors: &colors,
        icon_png: None,
        cover_bytes: None,
    };
    let png = generate_og_image(&params).unwrap();
    // PNG magic bytes
    assert_eq!(&png[..4], &[0x89, 0x50, 0x4E, 0x47], "output must be PNG");
    assert!(png.len() > 1000, "PNG should be non-trivial size");
}

#[test]
fn test_generate_site_card() {
    let colors = ThemeColors::default();
    let png = generate_site_card("My Site", "A description", &colors, None).unwrap();
    assert_eq!(&png[..4], &[0x89, 0x50, 0x4E, 0x47]);
}

#[test]
fn test_space_identity_card_composes_png_with_and_without_cover() {
    let colors = ThemeColors::default();
    // No cover → themed title-card composition (the coverless fallback path).
    let no_cover = OgParams {
        site_title: "Test Blog",
        title: "Karryn's Prison",
        summary: "Community wiki — guides, walkthroughs, character info.",
        space_name: "",
        category_name: "",
        date: "",
        tags: &[],
        colors: &colors,
        icon_png: None,
        cover_bytes: None,
    };
    let png = generate_og_image(&no_cover).expect("no-cover space card");
    assert_eq!(&png[..4], &[0x89, 0x50, 0x4E, 0x47], "must be PNG");
    assert!(png.len() > 1000, "should be a non-trivial PNG");

    // With a cover → exercises the cover-composite path (build_cover_pixmap),
    // which had no unit coverage before. A tiny tiny_skia PNG is a valid cover.
    let cover = resvg::tiny_skia::Pixmap::new(8, 8)
        .unwrap()
        .encode_png()
        .unwrap();
    let with_cover = OgParams {
        site_title: "Test Blog",
        title: "Karryn's Prison",
        summary: "Community wiki — guides, walkthroughs, character info.",
        space_name: "",
        category_name: "",
        date: "",
        tags: &[],
        colors: &colors,
        icon_png: None,
        cover_bytes: Some(&cover),
    };
    let png = generate_og_image(&with_cover).expect("with-cover space card");
    assert_eq!(&png[..4], &[0x89, 0x50, 0x4E, 0x47], "must be PNG");
    assert!(png.len() > 1000, "should be a non-trivial PNG");
}

fn blank_png(width: u32, height: u32) -> Vec<u8> {
    let mut png = Vec::new();
    image::DynamicImage::new_rgba8(width, height)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    png
}

#[test]
fn cover_crop_is_the_centred_card_region() {
    assert_eq!(cover_crop(1200, 630), (0, 0, 1200, 630));
    // resize_to_fill scales 1600 x 900 to 1200 x 675 and drops 22 rows
    // above and 23 below, which is 30 and 30 rows of the source.
    assert_eq!(cover_crop(1600, 900), (0, 30, 1600, 840));
    assert_eq!(cover_crop(2400, 630), (600, 0, 1200, 630));
}

#[test]
fn cover_crop_keeps_at_least_one_pixel() {
    assert_eq!(cover_crop(20_000, 1), (9_999, 0, 2, 1));
    assert_eq!(cover_crop(1, 20_000), (0, 9_999, 1, 1));
    assert_eq!(cover_crop(1, 1), (0, 0, 1, 1));
}

/// Smooth waves in every channel, like the shading of a photo. Per-pixel
/// noise is not used: the crop starts on a whole source row, up to half
/// an output pixel from where resize_to_fill's crop starts, and that shift
/// alone moves independent noise by about 6 of 255 on average.
fn varied_image(width: u32, height: u32) -> image::DynamicImage {
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(width, height, |x, y| {
        let (x, y) = (x as f32, y as f32);
        image::Rgba([
            (128.0 + 100.0 * (x * 0.05).sin()) as u8,
            (128.0 + 100.0 * (y * 0.07).cos()) as u8,
            (128.0 + 60.0 * ((x + y) * 0.03).sin()) as u8,
            255,
        ])
    }))
}

#[test]
fn an_ordinary_cover_fills_the_card_as_resize_to_fill_did() {
    let cover = varied_image(1600, 900);
    let before = cover
        .resize_to_fill(WIDTH, HEIGHT, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    let after = fill_card(&cover);
    assert_eq!(after.dimensions(), (WIDTH, HEIGHT));
    let total: u64 = before
        .as_raw()
        .iter()
        .zip(after.as_raw())
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    let mean = total as f64 / before.as_raw().len() as f64;
    eprintln!("mean absolute channel difference: {mean:.4}");
    assert!(mean < 2.0, "mean absolute channel difference {mean}");
}

#[test]
fn a_one_row_cover_draws_a_card() {
    // Scaling such a cover up before cropping takes tens of minutes, so
    // the draw runs on its own thread and the test fails at the bound
    // instead of waiting for it.
    let (sender, drawn) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let cover = blank_png(20_000, 1);
        let colors = ThemeColors::default();
        let _ = sender.send(generate_og_image(&OgParams {
            site_title: "Test Blog",
            title: "Title",
            summary: "Summary",
            space_name: "",
            category_name: "",
            date: "",
            tags: &[],
            colors: &colors,
            icon_png: None,
            cover_bytes: Some(&cover),
        }));
    });
    let png = drawn
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("the card was not drawn within 60 s")
        .unwrap();
    assert_eq!(&png[..4], &[0x89, 0x50, 0x4E, 0x47]);
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), WIDTH);
    assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), HEIGHT);
}

#[test]
fn prepare_icon_refuses_a_side_over_20000_pixels() {
    assert!(prepare_icon(&blank_png(20_000, 1)).is_ok());
    let error = format!("{:#}", prepare_icon(&blank_png(20_001, 1)).unwrap_err());
    assert!(error.starts_with("failed to decode site icon: "), "{error}");
    assert!(error.contains("Image size exceeds limit"), "{error}");
}

#[test]
fn prepare_icon_fits_the_icon_box() {
    let mut source = Vec::new();
    image::DynamicImage::new_rgba8(300, 200)
        .write_to(
            &mut std::io::Cursor::new(&mut source),
            image::ImageFormat::Png,
        )
        .unwrap();
    let icon = prepare_icon(&source).unwrap();
    assert_eq!(&icon[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&icon[12..16], b"IHDR");
    assert_eq!(u32::from_be_bytes(icon[16..20].try_into().unwrap()), 48);
    assert_eq!(u32::from_be_bytes(icon[20..24].try_into().unwrap()), 32);
}

#[test]
fn test_base64_encode() {
    assert_eq!(base64_encode(b"Hello"), "SGVsbG8=");
    assert_eq!(base64_encode(b"Hi"), "SGk=");
    assert_eq!(base64_encode(b"Hey"), "SGV5");
}

/// vanilla-base, the default theme.
fn default_theme() -> ThemeColors {
    ThemeColors {
        bg: "#fafafa".to_string(),
        fg: "#222222".to_string(),
        accent: "#2563eb".to_string(),
    }
}

/// A 120 x 63 PNG of one opaque colour.
fn solid_png(rgb: [u8; 3]) -> Vec<u8> {
    let mut png = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(120, 63, image::Rgb(rgb)))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    png
}

/// The post card the contrast tests draw.
fn contrast_card<'a>(
    colors: &'a ThemeColors,
    tags: &'a [String],
    cover: Option<&'a [u8]>,
) -> OgParams<'a> {
    OgParams {
        site_title: "Field Notes",
        title: "Hello World",
        summary: "Your first Sakka blog post",
        space_name: "Example",
        category_name: "General",
        date: "2026-02-19",
        tags,
        colors,
        icon_png: None,
        cover_bytes: cover,
    }
}

fn contrast_tags() -> Vec<String> {
    vec!["intro".to_string(), "sakka".to_string()]
}

/// WCAG AA minimum contrast for normal text.
const MIN_CONTRAST: f64 = 4.5;

/// Each text element of [`contrast_card`] and a box at card scale,
/// `[x0, y0, x1, y1)`, that holds its glyphs and the backdrop right
/// behind them and nothing else drawn. The first tag's box lies inside
/// its pill, clear of the pill's outline.
const TEXT_BOXES: [(&str, [u32; 4]); 6] = [
    ("site title", [48, 46, 400, 76]),
    ("breadcrumb", [900, 46, 1152, 70]),
    ("title", [48, 184, 700, 232]),
    ("summary", [48, 276, 700, 304]),
    ("first tag", [58, 566, 104, 584]),
    ("date", [1000, 562, 1152, 584]),
];

/// WCAG 2 relative luminance of an sRGB pixel.
fn luminance(pixel: &image::Rgba<u8>) -> f64 {
    let channel = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(pixel[0]) + 0.7152 * channel(pixel[1]) + 0.0722 * channel(pixel[2])
}

/// Contrast between the lightest and the darkest pixel of `area` in
/// `card`, which is drawn at `scale` times the card size: the contrast
/// of the text in that box against what is right behind it.
fn box_contrast(card: &image::RgbaImage, [x0, y0, x1, y1]: [u32; 4], scale: u32) -> f64 {
    let mut lightest = 0.0_f64;
    let mut darkest = 1.0_f64;
    for y in y0 * scale..y1 * scale {
        for x in x0 * scale..x1 * scale {
            let l = luminance(card.get_pixel(x, y));
            lightest = lightest.max(l);
            darkest = darkest.min(l);
        }
    }
    (lightest + 0.05) / (darkest + 0.05)
}

/// Each text element of `card` under [`MIN_CONTRAST`], with its contrast.
fn low_contrast_text(card: &image::RgbaImage, scale: u32) -> Vec<(&'static str, f64)> {
    TEXT_BOXES
        .iter()
        .map(|(name, area)| (*name, box_contrast(card, *area, scale)))
        .filter(|(_, contrast)| *contrast < MIN_CONTRAST)
        .collect()
}

/// `svg` drawn at four times the card size over `backdrop`. At this
/// scale the strokes of 14 and 16 px text cover whole pixels, so a box's
/// contrast is the contrast of the text colour itself.
fn draw_at_4x(svg: &str, backdrop: [u8; 3]) -> image::RgbaImage {
    let tree = resvg::usvg::Tree::from_str(svg, &svg_options()).unwrap();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(WIDTH * 4, HEIGHT * 4).unwrap();
    pixmap.fill(resvg::tiny_skia::Color::from_rgba8(
        backdrop[0],
        backdrop[1],
        backdrop[2],
        255,
    ));
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(4.0, 4.0),
        &mut pixmap.as_mut(),
    );
    image::RgbaImage::from_raw(WIDTH * 4, HEIGHT * 4, pixmap.take()).unwrap()
}

#[test]
fn text_on_a_dark_cover_meets_wcag_aa() {
    let colors = default_theme();
    let tags = contrast_tags();
    let cover = solid_png([32, 32, 32]);
    let png = generate_og_image(&contrast_card(&colors, &tags, Some(&cover))).unwrap();
    let card = image::load_from_memory(&png).unwrap().to_rgba8();
    let low = low_contrast_text(&card, 1);
    assert!(
        low.is_empty(),
        "text under {MIN_CONTRAST}:1 on a dark cover: {low:?}"
    );
}

#[test]
fn text_on_the_lightest_cover_meets_wcag_aa() {
    let colors = default_theme();
    let tags = contrast_tags();
    let cover = solid_png([255, 255, 255]);
    let svg = build_svg(&contrast_card(&colors, &tags, Some(&cover)));
    // A white pixel under the black layer: the lightest a cover can be.
    let card = draw_at_4x(&svg, [scrim(255); 3]);
    let low = low_contrast_text(&card, 4);
    assert!(
        low.is_empty(),
        "text under {MIN_CONTRAST}:1 on the lightest cover: {low:?}"
    );
}

#[test]
fn text_without_a_cover_meets_wcag_aa_on_the_default_theme() {
    let colors = default_theme();
    let tags = contrast_tags();
    let svg = build_svg(&contrast_card(&colors, &tags, None));
    let card = draw_at_4x(&svg, [0xfa, 0xfa, 0xfa]);
    let low = low_contrast_text(&card, 4);
    assert!(
        low.is_empty(),
        "text under {MIN_CONTRAST}:1 without a cover: {low:?}"
    );
}

mod proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn parse_hex_color_never_panics(s in "\\PC{0,20}") {
            let _ = parse_hex_color(&s);
        }

        #[test]
        fn parse_hex_color_output_in_bounds(
            r in 0u8..=255u8, g in 0u8..=255u8, b in 0u8..=255u8,
        ) {
            let hex = format!("#{:02x}{:02x}{:02x}", r, g, b);
            let (pr, pg, pb) = parse_hex_color(&hex);
            prop_assert_eq!(pr, r);
            prop_assert_eq!(pg, g);
            prop_assert_eq!(pb, b);
        }

        #[test]
        fn wrap_text_never_panics(s in "\\PC{0,200}", max_chars in 1usize..80, max_lines in 1usize..10) {
            let _ = wrap_text(&s, max_chars, max_lines);
        }

        #[test]
        fn wrap_text_respects_max_lines(s in "[a-zA-Z ]{1,200}", max_lines in 1usize..10) {
            let lines = wrap_text(&s, 20, max_lines);
            prop_assert!(lines.len() <= max_lines,
                "got {} lines, max {}", lines.len(), max_lines);
        }

        #[test]
        fn base64_encode_length(data in proptest::collection::vec(proptest::num::u8::ANY, 0..100)) {
            let encoded = base64_encode(&data);
            // Base64 output length is ceil(n/3)*4
            let expected = data.len().div_ceil(3) * 4;
            prop_assert_eq!(encoded.len(), expected);
        }

        #[test]
        fn base64_encode_only_valid_chars(data in proptest::collection::vec(proptest::num::u8::ANY, 0..50)) {
            let encoded = base64_encode(&data);
            prop_assert!(encoded.chars().all(|c|
                c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '='
            ), "invalid base64 char in: {}", encoded);
        }
    }
}
