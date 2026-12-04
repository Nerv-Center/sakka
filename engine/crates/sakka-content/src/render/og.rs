use anyhow::{Context, Result};

/// The width of every social card.
pub const WIDTH: u32 = 1200;
/// The height of every social card.
pub const HEIGHT: u32 = 630;
/// The side of the square the site icon is drawn in.
const ICON_SIZE: u32 = 48;

static INTER_VARIABLE: &[u8] = include_bytes!("../../fonts/InterVariable.ttf");

pub struct ThemeColors {
    pub bg: String,
    pub fg: String,
    pub accent: String,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self {
            bg: "#1a1a2e".to_string(),
            fg: "#ffffff".to_string(),
            accent: "#e94560".to_string(),
        }
    }
}

/// Extract `--bg`, `--fg`, `--accent` CSS custom properties from a theme's
/// style.css `:root { ... }` block.  Falls back to dark defaults.
pub fn extract_theme_colors(style_css: &str) -> ThemeColors {
    let mut colors = ThemeColors::default();
    apply_root_colors(&mut colors, style_css);
    colors
}

/// [`extract_theme_colors`] of `style_css`, with each variable the emitted
/// `token_css` sets taking precedence, as it does on the published page.
pub fn theme_colors_with_tokens(token_css: Option<&str>, style_css: &str) -> ThemeColors {
    let mut colors = extract_theme_colors(style_css);
    if let Some(token_css) = token_css {
        apply_root_colors(&mut colors, token_css);
    }
    colors
}

/// Set each of `--bg`, `--fg`, `--accent` that the first `:root` block of `css`
/// declares.
fn apply_root_colors(colors: &mut ThemeColors, css: &str) {
    // Find `:root { ... }` block — simple brace-depth scan.
    let Some(root_start) = css.find(":root") else {
        return;
    };
    let after_root = &css[root_start..];
    let Some(open) = after_root.find('{') else {
        return;
    };
    let block = &after_root[open..];
    let mut depth = 0;
    let mut end = block.len();
    for (i, ch) in block.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = i;
                    break;
                }
            }
            _ => {}
        }
    }
    let root_block = &block[1..end];

    fn extract_var(block: &str, name: &str) -> Option<String> {
        let needle = format!("--{name}");
        for line in block.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix(&needle) {
                let rest = rest.trim_start();
                if let Some(rest) = rest.strip_prefix(':') {
                    let val = rest.trim().trim_end_matches(';').trim();
                    if !val.is_empty() {
                        return Some(val.to_string());
                    }
                }
            }
        }
        None
    }

    if let Some(v) = extract_var(root_block, "bg") {
        colors.bg = v;
    }
    if let Some(v) = extract_var(root_block, "fg") {
        colors.fg = v;
    }
    if let Some(v) = extract_var(root_block, "accent") {
        colors.accent = v;
    }
}

pub struct OgParams<'a> {
    pub site_title: &'a str,
    pub title: &'a str,
    pub summary: &'a str,
    pub space_name: &'a str,
    pub category_name: &'a str,
    pub date: &'a str,
    pub tags: &'a [String],
    pub colors: &'a ThemeColors,
    pub icon_png: Option<&'a [u8]>,
    pub cover_bytes: Option<&'a [u8]>,
}

/// Generate a 1200x630 PNG social card.
pub fn generate_og_image(params: &OgParams) -> Result<Vec<u8>> {
    let svg = build_svg(params);

    let mut fontdb = fontdb::Database::new();
    fontdb.load_font_data(INTER_VARIABLE.to_vec());

    let opt = resvg::usvg::Options {
        font_size: 16.0,
        fontdb: std::sync::Arc::new(fontdb),
        ..Default::default()
    };

    let tree = resvg::usvg::Tree::from_str(&svg, &opt).context("failed to parse og:image SVG")?;

    let mut pixmap = if let Some(cover_bytes) = params.cover_bytes {
        build_cover_pixmap(cover_bytes)?
    } else {
        let mut pm =
            resvg::tiny_skia::Pixmap::new(WIDTH, HEIGHT).context("failed to create pixmap")?;
        // Fill with background color
        let bg = parse_hex_color(&params.colors.bg);
        pm.fill(resvg::tiny_skia::Color::from_rgba8(bg.0, bg.1, bg.2, 255));
        pm
    };

    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::default(),
        &mut pixmap.as_mut(),
    );

    pixmap.encode_png().context("failed to encode og:image PNG")
}

/// Build the SVG template string with text content.
fn build_svg(params: &OgParams) -> String {
    let fg = xml_escape(&params.colors.fg);
    let accent = xml_escape(&params.colors.accent);

    // Determine if we have a cover (use transparent bg so cover shows through)
    let bg_fill = if params.cover_bytes.is_some() {
        "transparent".to_string()
    } else {
        xml_escape(&params.colors.bg)
    };

    let title_lines = wrap_text(params.title, 32, 3);
    let summary_lines = wrap_text(params.summary, 52, 2);

    // Icon embedding
    let icon_element = if let Some(icon_data) = params.icon_png {
        let b64 = base64_encode(icon_data);
        let mime = if icon_data.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
            "image/png"
        } else {
            "image/jpeg"
        };
        format!(
            r#"<image href="data:{mime};base64,{b64}" x="48" y="36" width="{ICON_SIZE}" height="{ICON_SIZE}" />"#
        )
    } else {
        String::new()
    };

    // Site title position (shifts right if icon is present)
    let site_title_x = if params.icon_png.is_some() { 108 } else { 48 };

    // Build title <text> with <tspan> lines
    let title_y_start = 220;
    let title_line_height = 52;
    let title_tspans: String = title_lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let y = title_y_start + (i as i32) * title_line_height;
            format!(r#"<tspan x="48" y="{y}">{}</tspan>"#, xml_escape(line))
        })
        .collect::<Vec<_>>()
        .join("\n    ");

    // Summary below title
    let summary_y_start = title_y_start + (title_lines.len() as i32) * title_line_height + 24;
    let summary_line_height = 32;
    let summary_tspans: String = summary_lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let y = summary_y_start + (i as i32) * summary_line_height;
            format!(r#"<tspan x="48" y="{y}">{}</tspan>"#, xml_escape(line))
        })
        .collect::<Vec<_>>()
        .join("\n    ");

    // Tags
    let tags_y = 580;
    let tag_elements: String = if !params.tags.is_empty() {
        let visible_tags: Vec<&String> = params.tags.iter().take(4).collect();
        let mut x = 48;
        let mut els = Vec::new();
        for tag in &visible_tags {
            let tag_text = xml_escape(tag);
            let text_width = tag.len() as i32 * 10 + 24;
            els.push(format!(
                r#"<rect x="{x}" y="{}" rx="12" ry="12" width="{text_width}" height="28" fill="{accent}" opacity="0.25" />
    <text x="{}" y="{tags_y}" font-family="Inter Variable" font-size="14" fill="{accent}">{tag_text}</text>"#,
                tags_y - 22,
                x + 12,
            ));
            x += text_width + 8;
        }
        els.join("\n    ")
    } else {
        String::new()
    };

    // Date (bottom right)
    let date_element = if !params.date.is_empty() {
        format!(
            r#"<text x="1152" y="{tags_y}" font-family="Inter Variable" font-size="16" fill="{fg}" opacity="0.6" text-anchor="end">{}</text>"#,
            xml_escape(params.date)
        )
    } else {
        String::new()
    };

    // Space / category breadcrumb (top right)
    let breadcrumb = if !params.category_name.is_empty() {
        format!("{} / {}", params.space_name, params.category_name)
    } else {
        params.space_name.to_string()
    };
    let breadcrumb_element = format!(
        r#"<text x="1152" y="64" font-family="Inter Variable" font-size="16" fill="{fg}" opacity="0.5" text-anchor="end">{}</text>"#,
        xml_escape(&breadcrumb)
    );

    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" viewBox="0 0 {WIDTH} {HEIGHT}">
  <rect width="{WIDTH}" height="{HEIGHT}" fill="{bg_fill}" />
  {icon_element}
  <text x="{site_title_x}" y="68" font-family="Inter Variable" font-weight="600" font-size="22" fill="{fg}" opacity="0.8">{site_title}</text>
  {breadcrumb_element}
  <text font-family="Inter Variable" font-weight="700" font-size="42" fill="{fg}">
    {title_tspans}
  </text>
  <text font-family="Inter Variable" font-weight="400" font-size="22" fill="{fg}" opacity="0.7">
    {summary_tspans}
  </text>
  {tag_elements}
  {date_element}
</svg>"#,
        site_title = xml_escape(params.site_title),
    )
}

/// Decode an image with explicit resource limits. `image::load_from_memory`
/// applies NO limits, so a tiny "pixel bomb" whose header declares enormous
/// dimensions would allocate gigabytes and OOM the process. Bound it.
/// `what` names the image in the error.
fn decode_limited(bytes: &[u8], what: &str) -> Result<image::DynamicImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .with_context(|| format!("failed to read {what} header"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(20_000);
    limits.max_image_height = Some(20_000);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .with_context(|| format!("failed to decode {what}"))
}

/// The site icon decoded within the cover's limits and fitted, aspect ratio
/// kept, into the 48 x 48 box the card draws it in, as PNG.
pub fn prepare_icon(bytes: &[u8]) -> Result<Vec<u8>> {
    let icon = decode_limited(bytes, "site icon")?.resize(
        ICON_SIZE,
        ICON_SIZE,
        image::imageops::FilterType::Lanczos3,
    );
    let mut png = Vec::new();
    icon.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .context("failed to encode site icon")?;
    Ok(png)
}

/// The centred region of a `width` x `height` image with the card's aspect
/// ratio, as `(x, y, width, height)`: the part `resize_to_fill` keeps. Each
/// side is at least one pixel.
fn cover_crop(width: u32, height: u32) -> (u32, u32, u32, u32) {
    let (card_width, card_height) = (u64::from(WIDTH), u64::from(HEIGHT));
    let (width, height) = (u64::from(width), u64::from(height));
    let (crop_width, crop_height) = if width * card_height > height * card_width {
        let crop = (height * card_width + card_height / 2) / card_height;
        (crop.max(1).min(width), height)
    } else {
        let crop = (width * card_height + card_width / 2) / card_width;
        (width, crop.max(1).min(height))
    };
    // Every value is at most the source size, so it fits in u32.
    (
        ((width - crop_width) / 2) as u32,
        ((height - crop_height) / 2) as u32,
        crop_width as u32,
        crop_height as u32,
    )
}

/// The cover cropped to the card's aspect ratio and then scaled to the card,
/// so no intermediate image is larger than the card or the source.
/// `resize_to_fill` scales before cropping, which turns a very wide or tall
/// cover into millions of pixels.
fn fill_card(cover: &image::DynamicImage) -> image::RgbaImage {
    let (x, y, width, height) = cover_crop(cover.width(), cover.height());
    cover
        .crop_imm(x, y, width, height)
        .resize_exact(WIDTH, HEIGHT, image::imageops::FilterType::Lanczos3)
        .to_rgba8()
}

/// Build a pixmap from cover image bytes with a dark overlay.
fn build_cover_pixmap(cover_bytes: &[u8]) -> Result<resvg::tiny_skia::Pixmap> {
    let img = decode_limited(cover_bytes, "cover image")?;
    let rgba = fill_card(&img);

    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(WIDTH, HEIGHT).context("failed to create cover pixmap")?;

    // Copy image pixels
    let src = rgba.as_raw();
    let dst = pixmap.data_mut();
    // tiny_skia stores premultiplied RGBA
    for i in (0..src.len()).step_by(4) {
        if i + 3 >= dst.len() {
            break;
        }
        let r = src[i];
        let g = src[i + 1];
        let b = src[i + 2];
        let a = src[i + 3];
        // Premultiply
        dst[i] = premultiply(r, a);
        dst[i + 1] = premultiply(g, a);
        dst[i + 2] = premultiply(b, a);
        dst[i + 3] = a;
    }

    // Dark overlay (rgba 0,0,0, 0.55) — blend over each pixel
    let overlay_a = (0.55 * 255.0) as u8;
    let data = pixmap.data_mut();
    for i in (0..data.len()).step_by(4) {
        // src_over blend: overlay (0,0,0,overlay_a) over existing pixel
        let da = data[i + 3];
        let inv = 255 - overlay_a;
        data[i] = (u16::from(data[i]) * u16::from(inv) / 255) as u8;
        data[i + 1] = (u16::from(data[i + 1]) * u16::from(inv) / 255) as u8;
        data[i + 2] = (u16::from(data[i + 2]) * u16::from(inv) / 255) as u8;
        data[i + 3] = overlay_a + (u16::from(da) * u16::from(inv) / 255) as u8;
    }

    Ok(pixmap)
}

fn premultiply(c: u8, a: u8) -> u8 {
    ((u16::from(c) * u16::from(a) + 127) / 255) as u8
}

/// Word-wrap text to `max_chars` per line, up to `max_lines` lines.
/// Last line gets ellipsis if truncated.
fn wrap_text(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![];
    }

    let words: Vec<&str> = text.split_whitespace().collect();
    let mut lines = Vec::new();
    let mut current_line = String::new();

    for word in &words {
        if current_line.is_empty() {
            current_line = word.to_string();
        } else if current_line.len() + 1 + word.len() <= max_chars {
            current_line.push(' ');
            current_line.push_str(word);
        } else {
            lines.push(current_line);
            current_line = word.to_string();
            if lines.len() >= max_lines {
                break;
            }
        }
    }

    if !current_line.is_empty() && lines.len() < max_lines {
        lines.push(current_line);
    }

    // If there are remaining words, add ellipsis to last line
    let total_words_used: usize = lines.iter().map(|l| l.split_whitespace().count()).sum();
    if total_words_used < words.len()
        && let Some(last) = lines.last_mut()
    {
        if last.len() + 1 > max_chars.saturating_sub(1) {
            // Truncate last line and add ellipsis
            let truncated: String = last.chars().take(max_chars - 1).collect();
            *last = format!("{}...", truncated.trim_end());
        } else {
            last.push_str("...");
        }
    }

    lines
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn parse_hex_color(hex: &str) -> (u8, u8, u8) {
    let hex = hex.trim_start_matches('#');
    // Only attempt parsing if the string is pure ASCII hex chars
    if hex.len() >= 6 && hex.is_ascii() {
        let r = u8::from_str_radix(&hex[0..2], 16).unwrap_or(26);
        let g = u8::from_str_radix(&hex[2..4], 16).unwrap_or(26);
        let b = u8::from_str_radix(&hex[4..6], 16).unwrap_or(46);
        (r, g, b)
    } else {
        (26, 26, 46) // dark default
    }
}

fn base64_encode(data: &[u8]) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        result.push(CHARS[((triple >> 18) & 0x3F) as usize] as char);
        result.push(CHARS[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            result.push(CHARS[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
        if chunk.len() > 2 {
            result.push(CHARS[(triple & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
    }
    result
}

/// Generate a default site-level og:image card (no post-specific content).
pub fn generate_site_card(
    site_title: &str,
    site_description: &str,
    colors: &ThemeColors,
    icon_png: Option<&[u8]>,
) -> Result<Vec<u8>> {
    let params = OgParams {
        site_title,
        title: site_title,
        summary: site_description,
        space_name: "",
        category_name: "",
        date: "",
        tags: &[],
        colors,
        icon_png,
        cover_bytes: None,
    };
    generate_og_image(&params)
}

#[cfg(test)]
mod tests {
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
}
