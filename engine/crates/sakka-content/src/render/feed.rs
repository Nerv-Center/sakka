use crate::content::graph::{ContentGraph, ContentId, SpaceId, type_prefix};

fn rss_date(iso_date: &str) -> String {
    crate::publication_date::parse(iso_date)
        .map(|date| date.to_rss())
        .unwrap_or_else(|| iso_date.to_string())
}

/// `s` as XML text or an attribute value in double quotes. Characters XML 1.0
/// forbids are left out: no reference can carry them either, and one makes the
/// whole document unreadable.
pub(super) fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            '\0'..='\u{1F}' | '\u{FFFE}' | '\u{FFFF}' => {}
            _ => out.push(c),
        }
    }
    out
}

struct FeedItem<'a> {
    title: &'a str,
    date: &'a str,
    summary: &'a str,
    url: String,
}

fn render_items(items: &[FeedItem]) -> String {
    let mut out = String::new();
    for item in items {
        out.push_str(&format!(
            "    <item>\n\
             \x20     <title>{}</title>\n\
             \x20     <link>{}</link>\n\
             \x20     <description>{}</description>\n\
             \x20     <pubDate>{}</pubDate>\n\
             \x20     <guid>{}</guid>\n\
             \x20   </item>\n",
            xml_escape(item.title),
            xml_escape(&item.url),
            xml_escape(item.summary),
            xml_escape(&rss_date(item.date)),
            xml_escape(&item.url),
        ));
    }
    out
}

fn collect_feed_items<'a>(
    graph: &'a ContentGraph,
    content_ids: &[(ContentId, SpaceId, crate::content::graph::CategoryId)],
) -> Vec<FeedItem<'a>> {
    let base_url = &graph.config().base_url;
    let mut items: Vec<FeedItem> = content_ids
        .iter()
        .filter(|(cid, _, _)| graph.content(*cid).frontmatter.visibility.is_listed())
        .map(|(cid, _, _)| {
            let data = graph.content(*cid);
            let url = graph.url_path(*cid, base_url);
            FeedItem {
                title: &data.frontmatter.title,
                date: &data.frontmatter.date,
                summary: data
                    .frontmatter
                    .summary
                    .as_deref()
                    .unwrap_or(&data.frontmatter.title),
                url,
            }
        })
        .collect();
    items
        .sort_by_cached_key(|item| std::cmp::Reverse(crate::publication_date::sort_key(item.date)));
    items.truncate(50);
    items
}

pub fn render_global_feed(graph: &ContentGraph) -> String {
    let all: Vec<_> = graph
        .all_content()
        .into_iter()
        .filter(|(_, space_id, _)| graph.space(*space_id).config.visibility.is_listed())
        .collect();
    let items = collect_feed_items(graph, &all);
    let rendered = render_items(&items);

    let config = graph.config();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <rss version=\"2.0\">\n\
         \x20 <channel>\n\
         \x20   <title>{}</title>\n\
         \x20   <link>{}/</link>\n\
         \x20   <description>{}</description>\n\
         {}\
         \x20 </channel>\n\
         </rss>\n",
        xml_escape(&config.title),
        xml_escape(&config.base_url),
        xml_escape(config.description.as_deref().unwrap_or("")),
        rendered,
    )
}

pub fn render_space_feed(graph: &ContentGraph, space: SpaceId) -> String {
    let space_data = graph.space(space);
    let config = graph.config();

    let content_ids: Vec<_> = graph
        .categories_of(space)
        .iter()
        .flat_map(|(cat_id, _)| {
            graph
                .contents_of(*cat_id)
                .into_iter()
                .map(|(cid, _)| (cid, space, *cat_id))
        })
        .collect();

    let items = collect_feed_items(graph, &content_ids);
    let rendered = render_items(&items);

    let prefix = type_prefix(&space_data.config.space_type);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <rss version=\"2.0\">\n\
         \x20 <channel>\n\
         \x20   <title>{} — {}</title>\n\
         \x20   <link>{}/{}/{}/</link>\n\
         \x20   <description>{}</description>\n\
         {}\
         \x20 </channel>\n\
         </rss>\n",
        xml_escape(&space_data.config.name),
        xml_escape(&config.title),
        xml_escape(&config.base_url),
        xml_escape(prefix),
        xml_escape(&space_data.slug),
        xml_escape(space_data.config.description.as_deref().unwrap_or("")),
        rendered,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn publication_time_rss_preserves_seconds_and_converts_timezone() {
        assert_eq!(
            rss_date("2026-10-09T07:00:53+09:00"),
            "Thu, 08 Oct 2026 22:00:53 GMT"
        );
        let rendered = render_items(&[FeedItem {
            title: "Title",
            date: "</pubDate><injected>",
            summary: "",
            url: "/".into(),
        }]);
        assert!(rendered.contains("&lt;/pubDate&gt;&lt;injected&gt;"));
        assert!(!rendered.contains("<injected>"));
    }

    #[test]
    fn rss_dates_match_chrono() {
        for (input, expected) in crate::dates::chrono_cases::PUBLICATION {
            assert_eq!(rss_date(input), expected.rss, "{input:?}");
        }
    }

    proptest! {
        #[test]
        fn rss_date_never_panics(s in "\\PC*") {
            let _ = rss_date(&s);
        }

        #[test]
        fn rss_date_valid_dates_produce_rfc2822(y in 2000u32..2100, m in 1u32..=12, d in 1u32..=28) {
            let iso = format!("{}-{:02}-{:02}", y, m, d);
            let result = rss_date(&iso);
            prop_assert!(result.contains("GMT"), "missing GMT: {}", result);
            prop_assert!(!result.contains('-'), "raw date leaked: {}", result);
        }

        #[test]
        fn rss_date_invalid_returns_input(s in "[^0-9-]{1,20}") {
            let result = rss_date(&s);
            prop_assert_eq!(result, s);
        }

        #[test]
        fn xml_escape_keeps_only_characters_xml_allows(s in "[\\x00-\\x22\\x7E-\\x9F\\u{FFF0}-\\u{FFFF}a-z]{0,40}") {
            let allowed = |c: char| {
                matches!(c, '\t' | '\n' | '\r')
                    || (c >= ' ' && !matches!(c, '\u{FFFE}' | '\u{FFFF}'))
            };
            prop_assert!(xml_escape(&s).chars().all(allowed), "{:?}", s);
        }

        #[test]
        fn xml_escape_no_raw_special_chars(s in "\\PC{0,100}") {
            let escaped = xml_escape(&s);
            // After escaping, no raw &, <, >, " should remain
            // (& only as &amp; prefix, < only as &lt; etc.)
            let without_entities = escaped
                .replace("&amp;", "")
                .replace("&lt;", "")
                .replace("&gt;", "")
                .replace("&quot;", "");
            prop_assert!(!without_entities.contains('&'), "unescaped & in: {}", escaped);
            prop_assert!(!without_entities.contains('<'), "unescaped < in: {}", escaped);
            prop_assert!(!without_entities.contains('>'), "unescaped > in: {}", escaped);
        }
    }
}
