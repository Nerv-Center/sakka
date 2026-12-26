//! Rewrites generated markup and builds the public search index.

use sakka_content::content::graph::ContentGraph;
use sakka_content::content::graph::ContentId;

/// Build the reader-facing search index as a JSON array.
///
/// Only listed (public) posts are included; the public build's graph holds
/// no drafts.
/// The index is written to `output/search-index.json` and fetched
/// lazily by `search.js` when the visitor first opens the search modal.
pub(super) fn generate_search_index(graph: &ContentGraph) -> String {
    let base_url = &graph.config().base_url;
    let mut entries: Vec<serde_json::Value> = Vec::new();

    for (space_id, space_data) in graph.spaces() {
        if !space_data.config.visibility.is_listed() {
            continue;
        }
        let space_type = &space_data.config.space_type;
        for (cat_id, cat_data) in graph.categories_of(space_id) {
            for (content_id, content_data) in graph.contents_of(cat_id) {
                let fm = &content_data.frontmatter;
                if !fm.visibility.is_listed() {
                    continue;
                }
                let url = graph.url_path(content_id, base_url);
                entries.push(serde_json::json!({
                    "title": fm.title,
                    "url": url,
                    "summary": fm.summary,
                    "tags": fm.tags,
                    "space": space_data.config.name,
                    "type": space_type,
                    "category": cat_data.config.name,
                }));
            }
        }
    }

    serde_json::to_string(&entries).unwrap_or_else(|_| "[]".to_string())
}

/// Replace `href="__wikilink:SLUG"` placeholders in compiled HTML with real URLs.
///
/// For `[[slug]]` wikilinks (where link text equals the slug), the text is
/// also replaced with the page's title. For `[[slug|Custom Text]]` wikilinks,
/// the custom text is preserved.
pub(super) fn resolve_wikilinks_in_html(html: &str, graph: &ContentGraph) -> String {
    const MARKER: &str = "href=\"__wikilink:";
    if !html.contains(MARKER) {
        return html.to_string();
    }

    let base_url = &graph.config().base_url;
    let mut out = String::with_capacity(html.len());
    let mut rest = html;

    while let Some(m) = rest.find(MARKER) {
        out.push_str(&rest[..m]);
        rest = &rest[m + MARKER.len()..];

        // Extract the slug (up to the closing `"`)
        let Some(q) = rest.find('"') else {
            // Malformed — emit the marker verbatim and move on
            out.push_str(MARKER);
            continue;
        };
        let slug = &rest[..q];
        rest = &rest[q + 1..]; // advance past the closing `"`

        let (url, opt_title) = match graph.resolve_wikilink(slug) {
            Some(cid) => {
                let url = graph.url_path(cid, base_url);
                let title = graph.content(cid).frontmatter.title.clone();
                (url, Some(title))
            }
            None => {
                eprintln!("  warning: unresolved wikilink [[{}]]", slug);
                (format!("#broken-wikilink-{}", slug), None)
            }
        };

        out.push_str("href=\"");
        out.push_str(&url);
        out.push('"');

        // Auto-replace slug text with the page title when the link text is
        // exactly the slug (i.e. author used `[[slug]]` without a label).
        // Pattern after href attr: `...>SLUG</a>`
        if let Some(ref title) = opt_title
            && let Some(tag_close) = rest.find('>')
        {
            let remaining_attrs = &rest[..tag_close]; // attrs between `"` and `>`
            let after_gt = &rest[tag_close + 1..];
            let slug_end_tag = format!("{}</a>", slug);
            if after_gt.starts_with(slug_end_tag.as_str()) {
                // Emit any remaining attrs, then replace slug text with title
                out.push_str(remaining_attrs);
                out.push('>');
                // Frontmatter is text and enters after compiler sanitization.
                out.push_str(
                    &title
                        .replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;"),
                );
                out.push_str("</a>");
                rest = &after_gt[slug_end_tag.len()..];
                continue;
            }
            // Not a slug-only link — emit normally
            out.push_str(remaining_attrs);
            out.push('>');
            rest = after_gt;
        }
    }

    out.push_str(rest);
    out
}

/// Extract resolved ContentIds from wikilink placeholders in HTML.
/// Used to create References edges in the content graph.
pub(super) fn extract_wikilink_targets(html: &str, graph: &ContentGraph) -> Vec<ContentId> {
    const MARKER: &str = "href=\"__wikilink:";
    let mut targets = Vec::new();
    let mut rest = html;
    while let Some(m) = rest.find(MARKER) {
        rest = &rest[m + MARKER.len()..];
        let Some(q) = rest.find('"') else { continue };
        let slug = &rest[..q];
        rest = &rest[q..];
        if let Some(cid) = graph.resolve_wikilink(slug) {
            targets.push(cid);
        }
    }
    targets.sort();
    targets.dedup();
    targets
}

/// Find a `name="value"` attribute inside an opening tag's attribute string.
/// Returns `(start, end, value)` where `[start, end)` spans `name="value"`
/// (without leading whitespace). Matches only at a token boundary, so
/// `data-src=` is not mistaken for `src=`.
pub(super) fn attr_span(attrs: &str, name: &str) -> Option<(usize, usize, String)> {
    let pat = format!("{name}=\"");
    let bytes = attrs.as_bytes();
    let mut from = 0;
    while let Some(rel) = attrs[from..].find(&pat) {
        let pos = from + rel;
        let boundary = pos == 0 || bytes[pos - 1].is_ascii_whitespace();
        if boundary {
            let val_start = pos + pat.len();
            if let Some(qrel) = attrs[val_start..].find('"') {
                let val_end = val_start + qrel;
                return Some((pos, val_end + 1, attrs[val_start..val_end].to_string()));
            }
        }
        from = pos + pat.len();
    }
    None
}

/// Rewrite content `<video src="{media_base}/{file}">` elements into `<source>`
/// children preferring AV1, then the normalized H.264 MP4, for videos baitai has
/// already encoded. The original comes last: a browser takes the next source
/// when one is refused, and encodes are refused once the video changes, while
/// the page is only written again by the next build. `manifest` maps a media filename to whether an AV1 variant
/// exists; a normalized MP4 always exists for any entry (a *done* video job
/// guarantees every listed variant was produced and uploaded). Videos with no
/// completed job — and external/absolute URLs — are left untouched, so they keep
/// serving the original upload until an encode lands.
pub(super) fn rewrite_video_variants(
    html: &str,
    media_base: &str,
    manifest: &std::collections::HashMap<String, bool>,
) -> String {
    use sakka_content::render::library_media::decode_attribute;
    use sakka_content::video_paths::video_variant_path;
    let prefix = format!("{}/", media_base.trim_end_matches('/'));
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find("<video") {
        out.push_str(&rest[..start]);
        let tag_region = &rest[start..];
        // The opening tag ends at the first '>'.
        let Some(gt) = tag_region.find('>') else {
            out.push_str(tag_region);
            return out;
        };
        let attrs = &tag_region[6..gt]; // between "<video" and ">"
        let after_open = &tag_region[gt + 1..];
        // The #media() video element is empty-bodied (`<video …></video>`).
        let Some(close_rel) = after_open.find("</video>") else {
            out.push_str(&tag_region[..=gt]);
            rest = after_open;
            continue;
        };
        let elem_end = gt + 1 + close_rel + "</video>".len();
        let original = &tag_region[..elem_end];

        // The manifest has the plain name. `file` stays as the page writes it,
        // so the new addresses are escaped the same way.
        let encoded = attr_span(attrs, "src").and_then(|(s, e, src)| {
            let file = src.strip_prefix(&prefix)?.to_owned();
            let av1 = *manifest.get(decode_attribute(&file).as_ref())?;
            Some((s, e, src, file, av1))
        });
        let replacement = match encoded {
            Some((s, e, src, file, av1)) => {
                // Drop the src attribute (and one leading space) from the tag.
                let lead = if s > 0 && attrs.as_bytes()[s - 1] == b' ' {
                    s - 1
                } else {
                    s
                };
                let kept = format!("{}{}", &attrs[..lead], &attrs[e..]);
                let mut sources = String::new();
                if av1 {
                    sources.push_str(&format!(
                        "<source src=\"{prefix}{}\" type='video/mp4; codecs=\"av01.0.08M.08\"'>",
                        video_variant_path(&file, "av1"),
                    ));
                }
                sources.push_str(&format!(
                    "<source src=\"{prefix}{}\" type=\"video/mp4\">",
                    video_variant_path(&file, "mp4"),
                ));
                let media_type = original_video_type(&file)
                    .map(|media_type| format!(" type=\"{media_type}\""))
                    .unwrap_or_default();
                sources.push_str(&format!("<source src=\"{src}\"{media_type}>"));
                format!("<video{kept}>{sources}</video>")
            }
            None => original.to_string(),
        };
        out.push_str(&replacement);
        rest = &tag_region[elem_end..];
    }
    out.push_str(rest);
    out
}

/// The media type of an uploaded video, where uploads check that the file is
/// what its name says. A browser skips a source whose type it does not name as
/// playable, and `video/quicktime` is one although most such files play, so any
/// other name gets no type and the browser reads the file itself.
fn original_video_type(file: &str) -> Option<&'static str> {
    let (_, extension) = file.rsplit_once('.')?;
    match extension.to_ascii_lowercase().as_str() {
        "mp4" => Some("video/mp4"),
        "webm" => Some("video/webm"),
        _ => None,
    }
}

/// Rewrite space-card cover videos (`card.html` emits `<video src="/media/…">`)
/// to prefer the AV1 / normalized-MP4 variants baitai produced — the page-level
/// counterpart of the content-body pass. Cards always use `/media/` (not a
/// per-space CDN), and already-rewritten content videos (no `src` on `<video>`)
/// are skipped, so this is safe to run over the whole finalized page. A no-op
/// (borrow, no alloc) when the manifest is empty (CLI/watcher builds).
pub(super) fn finalize_card_videos<'a>(
    html: &'a str,
    manifest: &std::collections::HashMap<String, bool>,
) -> std::borrow::Cow<'a, str> {
    if manifest.is_empty() {
        std::borrow::Cow::Borrowed(html)
    } else {
        std::borrow::Cow::Owned(rewrite_video_variants(html, "/media", manifest))
    }
}
