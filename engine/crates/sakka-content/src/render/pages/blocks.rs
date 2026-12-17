//! Render standalone JSON page blocks and escape their HTML attributes.

use crate::render::library_media::placement_alt;

/// Escape a string for use inside an HTML attribute value.
///
/// Unlike `ammonia::clean` (which sanitizes HTML body content), this
/// escapes the 5 characters that can break out of a quoted attribute:
/// `"`, `'`, `&`, `<`, `>`.
pub(crate) fn escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

/// Validate and sanitize a CSS dimension value (e.g. "100px", "50%", "auto").
/// Returns the value if valid, or an empty string if it contains suspicious chars.
pub(super) fn sanitize_css_dimension(s: &str) -> &str {
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '%' || c == '-')
    {
        s
    } else {
        ""
    }
}

/// Render block-mode page body from JSON blocks to HTML.
pub fn render_blocks(blocks_json: &str) -> String {
    let blocks: Vec<serde_json::Value> = serde_json::from_str(blocks_json).unwrap_or_default();

    let mut html = String::new();
    for block in &blocks {
        let block_type = block["type"].as_str().unwrap_or("");
        match block_type {
            "text" => render_block_text(&mut html, block),
            "image" => render_block_image(&mut html, block),
            "links" => render_block_links(&mut html, block),
            "spacer" => render_block_spacer(&mut html, block),
            "embed" => render_block_embed(&mut html, block),
            _ => {} // skip unknown block types
        }
    }
    html
}

fn render_block_text(out: &mut String, block: &serde_json::Value) {
    out.push_str("<section class=\"page-block page-block--text sakka-prose\">");
    if let Some(heading) = block["heading"].as_str()
        && !heading.is_empty()
    {
        out.push_str("<h2>");
        out.push_str(&ammonia::clean(heading));
        out.push_str("</h2>");
    }
    if let Some(body) = block["body"].as_str() {
        // Sanitize HTML body (same as post content).
        out.push_str(&ammonia::clean(body));
    }
    out.push_str("</section>");
}

pub(super) fn render_block_image(out: &mut String, block: &serde_json::Value) {
    let src = block["src"].as_str().unwrap_or("");
    if src.is_empty() {
        return;
    }
    let alt = placement_alt(
        block["alt"].as_str().unwrap_or(""),
        block["alt_decorative"].as_bool().unwrap_or(false),
    );
    let caption = block["caption"].as_str().unwrap_or("");

    out.push_str("<figure class=\"page-block page-block--image\">");
    out.push_str("<img src=\"/media/");
    out.push_str(&escape_attr(src));
    out.push_str("\" alt=\"");
    out.push_str(&escape_attr(alt));
    out.push('"');
    if let Some(width) = block["width"].as_str() {
        let safe_width = sanitize_css_dimension(width);
        if !safe_width.is_empty() {
            out.push_str(" style=\"max-width:");
            out.push_str(safe_width);
            out.push('"');
        }
    }
    out.push_str(" loading=\"lazy\">");
    if !caption.is_empty() {
        out.push_str("<figcaption>");
        out.push_str(&ammonia::clean(caption));
        out.push_str("</figcaption>");
    }
    out.push_str("</figure>");
}

pub(super) fn render_block_links(out: &mut String, block: &serde_json::Value) {
    let Some(items) = block["items"].as_array() else {
        return;
    };
    if items.is_empty() {
        return;
    }

    out.push_str("<div class=\"page-block page-block--links contacts-links\">");
    for item in items {
        let label = item["label"].as_str().unwrap_or("");
        let url = item["url"].as_str().unwrap_or("#");
        let icon = item["icon"].as_str().unwrap_or("");

        out.push_str("<a href=\"");
        out.push_str(&escape_attr(url));
        out.push_str("\" class=\"contacts-link\" target=\"_blank\" rel=\"noopener noreferrer\">");
        if !icon.is_empty() {
            if icon.starts_with("/media/") || icon.starts_with("http") {
                out.push_str("<img class=\"contacts-icon\" src=\"");
                out.push_str(&escape_attr(icon));
                out.push_str("\" alt=\"\" loading=\"lazy\">");
            } else {
                out.push_str("<span class=\"contact-icon contact-icon--");
                out.push_str(&escape_attr(icon));
                out.push_str("\"></span>");
            }
        } else {
            out.push_str("<span class=\"contact-icon contact-icon--link\"></span>");
        }
        out.push_str("<span class=\"contacts-label\">");
        out.push_str(&ammonia::clean(label));
        out.push_str("</span>");
        out.push_str("</a>");
    }
    out.push_str("</div>");
}

fn render_block_spacer(out: &mut String, block: &serde_json::Value) {
    let size = block["size"].as_str().unwrap_or("md");
    let class = match size {
        "sm" => "page-spacer--sm",
        "lg" => "page-spacer--lg",
        _ => "page-spacer--md",
    };
    out.push_str("<div class=\"page-block ");
    out.push_str(class);
    out.push_str("\"></div>");
}

fn render_block_embed(out: &mut String, block: &serde_json::Value) {
    if let Some(html) = block["html"].as_str()
        && !html.is_empty()
    {
        // Embed HTML is trusted (admin-only authoring).
        out.push_str("<div class=\"page-block page-block--embed\">");
        out.push_str(html);
        out.push_str("</div>");
    }
}
