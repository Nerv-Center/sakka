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

/// The colour of a theme that sets no `--bg`, or sets one that is not a
/// colour.
const DEFAULT_BG: Rgb = [0x1a, 0x1a, 0x2e];
/// The same for `--fg`.
const DEFAULT_FG: Rgb = [0xff, 0xff, 0xff];
/// The same for `--accent`.
const DEFAULT_ACCENT: Rgb = [0xe9, 0x45, 0x60];

impl Default for ThemeColors {
    fn default() -> Self {
        Self {
            bg: hex(DEFAULT_BG),
            fg: hex(DEFAULT_FG),
            accent: hex(DEFAULT_ACCENT),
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
    /// The cover's focal point, x and y each 0 to 10000.
    pub cover_focal: Option<(u16, u16)>,
}

/// An opaque sRGB colour.
type Rgb = [u8; 3];

const BLACK: Rgb = [0, 0, 0];
const WHITE: Rgb = [0xff, 0xff, 0xff];

/// WCAG AA minimum contrast for normal text.
const MIN_TEXT_CONTRAST: f64 = 4.5;

/// The black layer drawn over a cover, as alpha out of 255 (55%).
const COVER_SCRIM_ALPHA: u8 = 140;

/// Text over a cover. The cover is drawn over the theme background, so
/// the card is opaque, and the black layer over both leaves no pixel
/// lighter than `#737373`. White on `#737373` is 4.74:1, above
/// [`MIN_TEXT_CONTRAST`], whatever the cover shows.
const TEXT_ON_COVER: &str = "#ffffff";

/// The opacity of the site title on a card without a cover, out of 255
/// (80%). [`readable_text`] raises it on a theme where that is too faint.
const SITE_TITLE_ALPHA: u8 = 204;
/// The same for the breadcrumb, summary and date (70%).
const SECONDARY_TEXT_ALPHA: u8 = 179;
/// Opacity of the accent in a tag's pill on a card without a cover, out
/// of 255 (25%).
const TAG_PILL_ALPHA: u8 = 64;

/// The options every card SVG is parsed with: the embedded Inter
/// Variable font and a 16 px default font size.
fn svg_options() -> resvg::usvg::Options<'static> {
    let mut fontdb = fontdb::Database::new();
    fontdb.load_font_data(INTER_VARIABLE.to_vec());

    resvg::usvg::Options {
        font_size: 16.0,
        fontdb: std::sync::Arc::new(fontdb),
        ..Default::default()
    }
}

/// Generate a 1200x630 PNG social card.
pub fn generate_og_image(params: &OgParams) -> Result<Vec<u8>> {
    let svg = build_svg(params);

    let opt = svg_options();

    let tree = resvg::usvg::Tree::from_str(&svg, &opt).context("failed to parse og:image SVG")?;

    let bg = CardColors::of(params.colors).bg;
    let mut pixmap = if let Some(cover_bytes) = params.cover_bytes {
        build_cover_pixmap(cover_bytes, params.cover_focal, bg)?
    } else {
        let mut pm =
            resvg::tiny_skia::Pixmap::new(WIDTH, HEIGHT).context("failed to create pixmap")?;
        let [red, green, blue] = bg;
        pm.fill(resvg::tiny_skia::Color::from_rgba8(red, green, blue, 255));
        pm
    };

    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::default(),
        &mut pixmap.as_mut(),
    );

    pixmap.encode_png().context("failed to encode og:image PNG")
}

/// A theme's colours as opaque sRGB.
struct CardColors {
    bg: Rgb,
    fg: Rgb,
    accent: Rgb,
}

impl CardColors {
    /// Each of `theme`'s colours read as an SVG and CSS 3 colour, the
    /// forms the card renderer reads; a value in any other form takes
    /// the default. `fg` and `accent` with alpha are drawn over `bg`.
    /// The alpha of `bg` is dropped, as nothing is drawn under it.
    fn of(theme: &ThemeColors) -> Self {
        let rgb = |color: svgtypes::Color| [color.red, color.green, color.blue];
        let bg = css_color(&theme.bg).map_or(DEFAULT_BG, rgb);
        let over_bg = |value: &str, default: Rgb| {
            css_color(value).map_or(default, |color| blend(rgb(color), bg, color.alpha))
        };
        Self {
            bg,
            fg: over_bg(&theme.fg, DEFAULT_FG),
            accent: over_bg(&theme.accent, DEFAULT_ACCENT),
        }
    }
}

fn css_color(value: &str) -> Option<svgtypes::Color> {
    value.trim().parse().ok()
}

/// The colour of each text element of a card and of its tag pills, as
/// `#rrggbb`.
struct TextPaint {
    site_title: String,
    breadcrumb: String,
    title: String,
    summary: String,
    date: String,
    tag: String,
    /// The fill of each tag's pill. `None` draws an outline instead.
    pill_fill: Option<String>,
}

impl TextPaint {
    /// White, with outlined tag pills, over a cover. Without one, the
    /// theme's `--fg` over `--bg` at the opacity each element is
    /// designed with (100% for the title, [`SITE_TITLE_ALPHA`] and
    /// [`SECONDARY_TEXT_ALPHA`] for the rest), with each raised as
    /// [`readable_text`] needs it to reach [`MIN_TEXT_CONTRAST`]. The
    /// tag text is drawn the same way over its pill, which is `--accent`
    /// at [`TAG_PILL_ALPHA`] over `--bg`.
    fn for_card(params: &OgParams) -> Self {
        if params.cover_bytes.is_some() {
            let white = || TEXT_ON_COVER.to_string();
            return Self {
                site_title: white(),
                breadcrumb: white(),
                title: white(),
                summary: white(),
                date: white(),
                tag: white(),
                pill_fill: None,
            };
        }
        let colors = CardColors::of(params.colors);
        let text = |alpha| hex(readable_text(colors.fg, colors.bg, alpha));
        let pill = blend(colors.accent, colors.bg, TAG_PILL_ALPHA);
        Self {
            site_title: text(SITE_TITLE_ALPHA),
            breadcrumb: text(SECONDARY_TEXT_ALPHA),
            title: text(u8::MAX),
            summary: text(SECONDARY_TEXT_ALPHA),
            date: text(SECONDARY_TEXT_ALPHA),
            tag: hex(readable_text(colors.fg, pill, u8::MAX)),
            pill_fill: Some(hex(pill)),
        }
    }
}

/// The opaque colour of `fg` drawn at `alpha` over `backdrop`, with
/// `alpha` raised as far as it takes to reach [`MIN_TEXT_CONTRAST`]
/// against `backdrop`. If `fg` does not reach it even at full opacity,
/// black or white instead, whichever contrasts more with `backdrop`;
/// one of them always reaches it.
fn readable_text(fg: Rgb, backdrop: Rgb, alpha: u8) -> Rgb {
    if contrast(fg, backdrop) < MIN_TEXT_CONTRAST {
        return if contrast(BLACK, backdrop) >= contrast(WHITE, backdrop) {
            BLACK
        } else {
            WHITE
        };
    }
    // Contrast grows with alpha, and at full alpha the colour is `fg`,
    // which reaches the minimum.
    (alpha..=u8::MAX)
        .map(|alpha| blend(fg, backdrop, alpha))
        .find(|color| contrast(*color, backdrop) >= MIN_TEXT_CONTRAST)
        .unwrap_or(fg)
}

/// `top` drawn at `alpha` out of 255 over `bottom`.
fn blend(top: Rgb, bottom: Rgb, alpha: u8) -> Rgb {
    [0, 1, 2].map(|i| blend_channel(top[i], bottom[i], alpha))
}

fn blend_channel(top: u8, bottom: u8, alpha: u8) -> u8 {
    let (top, bottom, alpha) = (u16::from(top), u16::from(bottom), u16::from(alpha));
    // At most 255 * 255 + 127, which fits in u16; the quotient is at
    // most 255.
    ((top * alpha + bottom * (255 - alpha) + 127) / 255) as u8
}

/// WCAG 2 contrast ratio of two colours, from 1 to 21.
fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (relative_luminance(a), relative_luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// WCAG 2 relative luminance of an sRGB colour.
fn relative_luminance(color: Rgb) -> f64 {
    let linear = |channel: u8| {
        let c = f64::from(channel) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color[0]) + 0.7152 * linear(color[1]) + 0.0722 * linear(color[2])
}

/// `color` as `#rrggbb`.
fn hex([red, green, blue]: Rgb) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

/// Build the SVG template string with text content.
fn build_svg(params: &OgParams) -> String {
    let paint = TextPaint::for_card(params);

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
            let tag_pill = match &paint.pill_fill {
                Some(fill) => format!(
                    r#"<rect x="{x}" y="{}" rx="12" ry="12" width="{text_width}" height="28" fill="{fill}" />"#,
                    tags_y - 22,
                ),
                None => format!(
                    r#"<rect x="{}" y="{}" rx="12" ry="12" width="{}" height="26.5" fill="none" stroke="{TEXT_ON_COVER}" stroke-opacity="0.7" stroke-width="1.5" />"#,
                    f64::from(x) + 0.75,
                    f64::from(tags_y - 22) + 0.75,
                    f64::from(text_width) - 1.5,
                ),
            };
            els.push(format!(
                r#"{tag_pill}
    <text x="{}" y="{tags_y}" font-family="Inter Variable" font-size="14" fill="{}">{tag_text}</text>"#,
                x + 12,
                paint.tag,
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
            r#"<text x="1152" y="{tags_y}" font-family="Inter Variable" font-size="16" fill="{}" text-anchor="end">{}</text>"#,
            paint.date,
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
        r#"<text x="1152" y="64" font-family="Inter Variable" font-size="16" fill="{}" text-anchor="end">{}</text>"#,
        paint.breadcrumb,
        xml_escape(&breadcrumb)
    );

    // The background is in the pixmap the SVG is drawn over.
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" viewBox="0 0 {WIDTH} {HEIGHT}">
  {icon_element}
  <text x="{site_title_x}" y="68" font-family="Inter Variable" font-weight="600" font-size="22" fill="{site_title_fill}">{site_title}</text>
  {breadcrumb_element}
  <text font-family="Inter Variable" font-weight="700" font-size="42" fill="{title_fill}">
    {title_tspans}
  </text>
  <text font-family="Inter Variable" font-weight="400" font-size="22" fill="{summary_fill}">
    {summary_tspans}
  </text>
  {tag_elements}
  {date_element}
</svg>"#,
        site_title_fill = paint.site_title,
        title_fill = paint.title,
        summary_fill = paint.summary,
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

/// The region of a `width` x `height` image with the card's aspect ratio, as
/// `(x, y, width, height)`: the part `resize_to_fill` keeps. The region is
/// centred on the focal point as far as the image allows, or centred when no
/// focal point is given. Each side is at least one pixel.
fn cover_crop(width: u32, height: u32, focal: Option<(u16, u16)>) -> (u32, u32, u32, u32) {
    let (card_width, card_height) = (u64::from(WIDTH), u64::from(HEIGHT));
    let (width, height) = (u64::from(width), u64::from(height));
    let (crop_width, crop_height) = if width * card_height > height * card_width {
        let crop = (height * card_width + card_height / 2) / card_height;
        (crop.max(1).min(width), height)
    } else {
        let crop = (width * card_height + card_width / 2) / card_width;
        (width, crop.max(1).min(height))
    };
    let offset = |size: u64, crop: u64, focal: Option<u16>| {
        focal
            .map(|f| {
                (size * u64::from(f) / 10_000)
                    .saturating_sub(crop / 2)
                    .min(size - crop)
            })
            .unwrap_or((size - crop) / 2)
    };
    // Every value is at most the source size, so it fits in u32.
    (
        offset(width, crop_width, focal.map(|f| f.0)) as u32,
        offset(height, crop_height, focal.map(|f| f.1)) as u32,
        crop_width as u32,
        crop_height as u32,
    )
}

/// The cover cropped to the card's aspect ratio and then scaled to the card,
/// so no intermediate image is larger than the card or the source.
/// `resize_to_fill` scales before cropping, which turns a very wide or tall
/// cover into millions of pixels.
fn fill_card(cover: &image::DynamicImage, focal: Option<(u16, u16)>) -> image::RgbaImage {
    let (x, y, width, height) = cover_crop(cover.width(), cover.height(), focal);
    cover
        .crop_imm(x, y, width, height)
        .resize_exact(WIDTH, HEIGHT, image::imageops::FilterType::Lanczos3)
        .to_rgba8()
}

/// The cover in `cover_bytes` filled into the card, drawn over `bg`
/// and then under the black layer. Every pixel is opaque.
fn build_cover_pixmap(
    cover_bytes: &[u8],
    focal: Option<(u16, u16)>,
    bg: Rgb,
) -> Result<resvg::tiny_skia::Pixmap> {
    let img = decode_limited(cover_bytes, "cover image")?;
    let rgba = fill_card(&img, focal);

    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(WIDTH, HEIGHT).context("failed to create cover pixmap")?;

    // RGBA data has no remainder after whole pixels. Opaque pixels are
    // the same premultiplied, which tiny_skia stores, as straight.
    let (pixels, _) = pixmap.data_mut().as_chunks_mut::<4>();
    for (pixel, source) in pixels.iter_mut().zip(rgba.pixels()) {
        let [red, green, blue, alpha] = source.0;
        let [red, green, blue] = blend([red, green, blue], bg, alpha).map(scrim);
        *pixel = [red, green, blue, u8::MAX];
    }

    Ok(pixmap)
}

/// `channel` of an opaque pixel with the black layer drawn over it.
fn scrim(channel: u8) -> u8 {
    (u16::from(channel) * u16::from(255 - COVER_SCRIM_ALPHA) / 255) as u8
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
        cover_focal: None,
    };
    generate_og_image(&params)
}

#[cfg(test)]
mod tests;
