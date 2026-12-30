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

/// The SVG parser refuses a document with a character XML 1.0 forbids.
#[test]
fn test_xml_escape_drops_characters_xml_forbids() {
    assert_eq!(xml_escape("a\u{1}\u{FFFE}b'\tc"), "ab&apos;\tc");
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
        cover_focal: None,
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
        cover_focal: None,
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
        cover_focal: None,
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
        cover_focal: None,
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
    assert_eq!(cover_crop(1200, 630, None), (0, 0, 1200, 630));
    // resize_to_fill scales 1600 x 900 to 1200 x 675 and drops 22 rows
    // above and 23 below, which is 30 and 30 rows of the source.
    assert_eq!(cover_crop(1600, 900, None), (0, 30, 1600, 840));
    assert_eq!(cover_crop(2400, 630, None), (600, 0, 1200, 630));
}

#[test]
fn cover_crop_moves_to_focal_point() {
    assert_eq!(
        cover_crop(2400, 630, Some((10000, 5000))),
        (1200, 0, 1200, 630)
    );
    assert_eq!(cover_crop(2400, 630, Some((0, 5000))), (0, 0, 1200, 630));
    assert_eq!(cover_crop(2400, 630, Some((2500, 5000))), (0, 0, 1200, 630));
    assert_eq!(cover_crop(1600, 900, Some((5000, 0))), (0, 0, 1600, 840));
    assert_eq!(
        cover_crop(1600, 900, Some((5000, 10000))),
        (0, 60, 1600, 840)
    );
    assert_eq!(
        cover_crop(1600, 900, Some((5000, 5000))),
        cover_crop(1600, 900, None)
    );
}

#[test]
fn cover_crop_keeps_at_least_one_pixel() {
    assert_eq!(cover_crop(20_000, 1, None), (9_999, 0, 2, 1));
    assert_eq!(cover_crop(1, 20_000, None), (0, 9_999, 1, 1));
    assert_eq!(cover_crop(1, 1, None), (0, 0, 1, 1));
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
    let after = fill_card(&cover, None);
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
            cover_focal: None,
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
    theme("#fafafa", "#222222", "#2563eb")
}

fn theme(bg: &str, fg: &str, accent: &str) -> ThemeColors {
    ThemeColors {
        bg: bg.to_string(),
        fg: fg.to_string(),
        accent: accent.to_string(),
    }
}

fn png_of(image: image::DynamicImage) -> Vec<u8> {
    let mut png = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    png
}

fn white_image(width: u32, height: u32) -> image::DynamicImage {
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        width,
        height,
        image::Rgb([255, 255, 255]),
    ))
}

/// Black and white one-pixel squares: the largest change from one pixel
/// to the next, where scaling the cover overshoots most.
fn checkerboard(width: u32, height: u32) -> image::DynamicImage {
    image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(width, height, |x, y| {
        image::Rgb([if (x + y) % 2 == 0 { 255 } else { 0 }; 3])
    }))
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
        cover_focal: None,
    }
}

fn contrast_tags() -> Vec<String> {
    vec!["intro".to_string(), "sakka".to_string()]
}

/// Titles and summaries for [`contrast_card`]: a one-line title, no
/// title, and a three-line title over a two-line summary.
const LAYOUTS: [(&str, &str); 3] = [
    ("Hello World", "Your first Sakka blog post"),
    ("", "Your first Sakka blog post"),
    (
        "Field notes from a long walk along the northern coast in early spring weather",
        "What the tide pools, the cliffs and the weather looked like over three days of walking, with notes",
    ),
];

/// `params` with every text element and tag left out: the cover or
/// background alone.
fn without_text<'a>(params: &OgParams<'a>) -> OgParams<'a> {
    OgParams {
        site_title: "",
        title: "",
        summary: "",
        space_name: "",
        category_name: "",
        date: "",
        tags: &[],
        ..*params
    }
}

/// The card [`generate_og_image`] draws for `params`, decoded.
fn draw(params: &OgParams) -> image::RgbaImage {
    let png = generate_og_image(params).unwrap();
    image::load_from_memory(&png).unwrap().to_rgba8()
}

/// WCAG AA minimum contrast for normal text.
const MIN_CONTRAST: f64 = 4.5;

/// The lightest any channel of a cover can be under the black layer:
/// 255 x (255 - 140) / 255.
const LIGHTEST_UNDER_LAYER: u8 = 0x73;

/// Each text line of `params` as [`build_svg`] lays it out, and a box at
/// card scale, `[x0, y0, x1, y1)`, that holds part of its glyphs and the
/// backdrop right behind them and nothing else drawn. The first tag's
/// box lies inside its pill, clear of the pill's outline.
fn text_boxes(params: &OgParams) -> Vec<(String, [u32; 4])> {
    let mut boxes = vec![
        ("site title".to_string(), [48, 46, 400, 76]),
        ("breadcrumb".to_string(), [900, 46, 1152, 70]),
    ];
    let title_lines = wrap_text(params.title, 32, 3).len() as u32;
    for line in 0..title_lines {
        let baseline = 220 + 52 * line;
        boxes.push((
            format!("title line {}", line + 1),
            [48, baseline - 36, 700, baseline + 12],
        ));
    }
    let summary_start = 220 + 52 * title_lines + 24;
    for line in 0..wrap_text(params.summary, 52, 2).len() as u32 {
        let baseline = summary_start + 32 * line;
        boxes.push((
            format!("summary line {}", line + 1),
            [48, baseline - 20, 700, baseline + 8],
        ));
    }
    boxes.push(("first tag".to_string(), [58, 566, 104, 584]));
    boxes.push(("date".to_string(), [1000, 562, 1152, 584]));
    boxes
}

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

/// `params` drawn as [`generate_og_image`] draws it, at four times the
/// card size: the card `generate_og_image` draws without text, scaled
/// up, with the card's SVG drawn over it at that scale. At this scale
/// the strokes of 14 and 16 px text cover whole pixels, so a box's
/// contrast is the contrast of the text colour itself.
fn draw_at_4x(params: &OgParams) -> image::RgbaImage {
    let background = image::imageops::resize(
        &draw(&without_text(params)),
        WIDTH * 4,
        HEIGHT * 4,
        image::imageops::FilterType::Nearest,
    );
    let size = resvg::tiny_skia::IntSize::from_wh(WIDTH * 4, HEIGHT * 4).unwrap();
    // The card is opaque, so its RGBA is the same premultiplied.
    let mut pixmap = resvg::tiny_skia::Pixmap::from_vec(background.into_raw(), size).unwrap();
    let tree = resvg::usvg::Tree::from_str(&build_svg(params), &svg_options()).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(4.0, 4.0),
        &mut pixmap.as_mut(),
    );
    image::RgbaImage::from_raw(WIDTH * 4, HEIGHT * 4, pixmap.take()).unwrap()
}

/// Each text line of `params` under [`MIN_CONTRAST`], with its contrast.
/// A box with no text in it measures 1:1, so a layout the boxes miss
/// shows up here too.
fn low_contrast_text(params: &OgParams) -> Vec<(String, f64)> {
    let card = draw_at_4x(params);
    text_boxes(params)
        .into_iter()
        .map(|(name, area)| (name, box_contrast(&card, area, 4)))
        .filter(|(_, contrast)| *contrast < MIN_CONTRAST)
        .collect()
}

#[test]
fn no_cover_pixel_is_lighter_than_the_black_layer_allows() {
    let colors = default_theme();
    let half_transparent_white = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        64,
        64,
        image::Rgba([255, 255, 255, 128]),
    ));
    let covers = [
        ("white", white_image(1200, 630)),
        ("1 x 1 white", white_image(1, 1)),
        ("20000 x 1 white", white_image(20_000, 1)),
        ("1 x 20000 white", white_image(1, 20_000)),
        ("black and white checkerboard", checkerboard(1600, 900)),
        ("half transparent white", half_transparent_white),
    ];
    for (name, cover) in covers {
        let cover = png_of(cover);
        let card = draw(&without_text(&contrast_card(&colors, &[], Some(&cover))));
        let over: Vec<_> = card
            .enumerate_pixels()
            .filter(|(_, _, pixel)| {
                pixel.0[..3].iter().any(|c| *c > LIGHTEST_UNDER_LAYER) || pixel[3] != u8::MAX
            })
            .take(3)
            .collect();
        assert!(
            over.is_empty(),
            "{name} cover: pixels lighter than #737373 or not opaque, first {over:?}"
        );
    }
}

#[test]
fn a_transparent_cover_is_drawn_over_the_theme_background() {
    let colors = default_theme();
    let cover = blank_png(64, 64);
    let card = draw(&without_text(&contrast_card(&colors, &[], Some(&cover))));
    let expected = image::Rgba([scrim(0xfa), scrim(0xfa), scrim(0xfa), u8::MAX]);
    let other = card.pixels().find(|pixel| **pixel != expected);
    assert_eq!(other, None, "expected every pixel to be {expected:?}");
}

#[test]
fn text_on_a_white_cover_meets_wcag_aa() {
    let colors = default_theme();
    let tags = contrast_tags();
    let cover = png_of(white_image(1200, 630));
    for (title, summary) in LAYOUTS {
        let params = OgParams {
            title,
            summary,
            ..contrast_card(&colors, &tags, Some(&cover))
        };
        let low = low_contrast_text(&params);
        assert!(
            low.is_empty(),
            "title {title:?}: text under {MIN_CONTRAST}:1 on a white cover: {low:?}"
        );
    }
}

#[test]
fn text_without_a_cover_meets_wcag_aa_on_any_theme() {
    let themes = [
        ("the default theme", default_theme()),
        (
            "mid-tone text on white",
            theme("#ffffff", "#595959", "#2563eb"),
        ),
        (
            "text almost white on white",
            theme("#ffffff", "#f0f0f0", "#2563eb"),
        ),
        (
            "mid-tone text on near black",
            theme("#141414", "#9a9a9a", "#60a5fa"),
        ),
        (
            "text close to its tag pill",
            theme("#ffffff", "#2563eb", "#2563eb"),
        ),
        (
            "named and short colours",
            theme("white", "#666", "rgb(37, 99, 235)"),
        ),
        (
            "colours that are not CSS 3",
            theme("var(--paper)", "oklch(0.3 0 0)", ""),
        ),
    ];
    let tags = contrast_tags();
    // The layout with the most lines; the colours do not depend on it.
    let (title, summary) = LAYOUTS[2];
    for (name, colors) in &themes {
        let params = OgParams {
            title,
            summary,
            ..contrast_card(colors, &tags, None)
        };
        let low = low_contrast_text(&params);
        assert!(
            low.is_empty(),
            "{name}: text under {MIN_CONTRAST}:1: {low:?}"
        );
    }
}

#[test]
fn text_keeps_its_designed_opacity_where_that_is_readable() {
    let white = [0xff; 3];
    // The default theme reaches 4.5:1 at the designed 70%.
    let designed = blend([0x22; 3], [0xfa; 3], SECONDARY_TEXT_ALPHA);
    assert_eq!(
        readable_text([0x22; 3], [0xfa; 3], SECONDARY_TEXT_ALPHA),
        designed
    );
    // #595959 on white does not; the lowest opacity that does is used.
    let raised = readable_text([0x59; 3], white, SECONDARY_TEXT_ALPHA);
    let alpha = (SECONDARY_TEXT_ALPHA..=u8::MAX)
        .find(|alpha| blend([0x59; 3], white, *alpha) == raised)
        .unwrap();
    assert!(alpha > SECONDARY_TEXT_ALPHA);
    assert!(contrast(blend([0x59; 3], white, alpha - 1), white) < MIN_CONTRAST);
    // Text too close to its background at full opacity becomes black
    // on a light one and white on a dark one.
    assert_eq!(readable_text([0xf0; 3], white, u8::MAX), [0; 3]);
    assert_eq!(readable_text([0x20; 3], [0x10; 3], u8::MAX), white);
}

#[test]
fn theme_colours_are_read_as_css() {
    let colors = CardColors::of(&theme(" white ", "#222", "rgb(37, 99, 235)"));
    assert_eq!(colors.bg, [0xff; 3]);
    assert_eq!(colors.fg, [0x22; 3]);
    assert_eq!(colors.accent, [37, 99, 235]);
    // `fg` with alpha is drawn over `bg`; `bg` drops its own alpha.
    let colors = CardColors::of(&theme("#ffffff80", "#00000080", "var(--accent)"));
    assert_eq!(colors.bg, [0xff; 3]);
    assert_eq!(colors.fg, [127; 3]);
    assert_eq!(colors.accent, DEFAULT_ACCENT);
}

mod proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn theme_colours_never_panic(value in "\\PC{0,24}") {
            let _ = CardColors::of(&theme(&value, &value, &value));
        }

        #[test]
        fn text_always_reaches_the_minimum_contrast(
            fg in any::<[u8; 3]>(), backdrop in any::<[u8; 3]>(), alpha in any::<u8>(),
        ) {
            let text = readable_text(fg, backdrop, alpha);
            let [a, b] = [text, backdrop].map(|[r, g, b]| luminance(&image::Rgba([r, g, b, 255])));
            let measured = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            prop_assert!(measured >= MIN_CONTRAST, "{:?} on {:?}: {}", text, backdrop, measured);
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
