use crate::content::graph::{type_prefix, ContentGraph};

use super::feed::xml_escape;

/// Render a sitemap.xml for the entire site.
///
/// Includes: home, space indexes, category indexes (page 1), post pages
/// (public only), and tag indexes (page 1).
pub fn render_sitemap(graph: &ContentGraph) -> String {
    let base_url = &graph.config().base_url;
    let mut urls = String::new();

    // Home page
    urls.push_str(&sitemap_url(&format!("{}/", base_url), None, "1.0"));

    for (space_id, space_data) in graph.spaces() {
        if !space_data.config.is_public() {
            continue;
        }
        let prefix = type_prefix(&space_data.config.space_type);
        // Space index
        let space_url = format!("{}/{}/{}/", base_url, prefix, space_data.slug);
        urls.push_str(&sitemap_url(&space_url, None, "0.8"));

        // Category indexes + post pages
        for (cat_id, cat_data) in graph.categories_of(space_id) {
            let cat_url = format!("{}/{}/{}/{}/", base_url, prefix, space_data.slug, cat_data.slug);
            urls.push_str(&sitemap_url(&cat_url, None, "0.6"));

            for (content_id, content_data) in graph.contents_of(cat_id) {
                if content_data.frontmatter.visibility != "public" {
                    continue;
                }
                if content_data.frontmatter.draft {
                    continue;
                }
                if content_data.frontmatter.deleted_at.is_some() {
                    continue;
                }

                let post_url = graph.url_path(content_id, base_url);
                let lastmod = &content_data.frontmatter.date;
                urls.push_str(&sitemap_url(&post_url, Some(lastmod), "0.8"));
            }
        }

        // Tag indexes (page 1 only)
        let tags = graph.tags_for_space(space_id);
        for tag in tags.keys() {
            let encoded_tag = percent_encode_path(tag);
            let tag_url = format!("{}/{}/{}/tags/{}/", base_url, prefix, space_data.slug, encoded_tag);
            urls.push_str(&sitemap_url(&tag_url, None, "0.4"));
        }
    }

    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n\
         {}\
         </urlset>\n",
        urls,
    )
}

/// Percent-encode a URL path segment (RFC 3986 unreserved chars pass through).
fn percent_encode_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

fn sitemap_url(loc: &str, lastmod: Option<&str>, priority: &str) -> String {
    let mut entry = format!(
        "  <url>\n\
         \x20   <loc>{}</loc>\n",
        xml_escape(loc),
    );
    if let Some(date) = lastmod {
        entry.push_str(&format!("    <lastmod>{}</lastmod>\n", xml_escape(date)));
    }
    entry.push_str(&format!(
        "    <priority>{}</priority>\n\
         \x20 </url>\n",
        priority,
    ));
    entry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sitemap_url_with_lastmod() {
        let xml = sitemap_url("https://example.com/blog/tech/post/", Some("2026-03-01"), "0.8");
        assert!(xml.contains("<loc>https://example.com/blog/tech/post/</loc>"));
        assert!(xml.contains("<lastmod>2026-03-01</lastmod>"));
        assert!(xml.contains("<priority>0.8</priority>"));
    }

    #[test]
    fn sitemap_url_without_lastmod() {
        let xml = sitemap_url("https://example.com/", None, "1.0");
        assert!(xml.contains("<loc>https://example.com/</loc>"));
        assert!(!xml.contains("<lastmod>"));
        assert!(xml.contains("<priority>1.0</priority>"));
    }

    #[test]
    fn sitemap_url_escapes_special_chars() {
        let xml = sitemap_url("https://example.com/a&b/", None, "0.5");
        assert!(xml.contains("<loc>https://example.com/a&amp;b/</loc>"));
    }

    // ── percent_encode_path ───────────────────────────────────────────

    #[test]
    fn percent_encode_passes_through_unreserved() {
        assert_eq!(percent_encode_path("hello-world_v2.0~draft"), "hello-world_v2.0~draft");
    }

    #[test]
    fn percent_encode_encodes_spaces() {
        assert_eq!(percent_encode_path("hello world"), "hello%20world");
    }

    #[test]
    fn percent_encode_encodes_special_chars() {
        assert_eq!(percent_encode_path("a&b#c?d"), "a%26b%23c%3Fd");
    }

    #[test]
    fn percent_encode_handles_utf8() {
        // "café" → "caf%C3%A9"
        let encoded = percent_encode_path("café");
        assert_eq!(encoded, "caf%C3%A9");
    }

    #[test]
    fn percent_encode_empty_string() {
        assert_eq!(percent_encode_path(""), "");
    }
}
