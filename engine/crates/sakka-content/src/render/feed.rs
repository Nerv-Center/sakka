use crate::content::graph::{type_prefix, ContentGraph, ContentId, SpaceId};

fn rss_date(iso_date: &str) -> String {
    chrono::NaiveDate::parse_from_str(iso_date, "%Y-%m-%d")
        .map(|d| d.format("%a, %d %b %Y 00:00:00 GMT").to_string())
        .unwrap_or_else(|_| iso_date.to_string())
}

pub(super) fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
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
            rss_date(item.date),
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
        .filter(|(cid, _, _)| graph.content(*cid).frontmatter.visibility == "public")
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
    items.sort_by(|a, b| b.date.cmp(&a.date));
    items.truncate(50);
    items
}

pub fn render_global_feed(graph: &ContentGraph) -> String {
    let all: Vec<_> = graph
        .all_content()
        .into_iter()
        .filter(|(_, space_id, _)| graph.space(*space_id).config.is_public())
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
        fn xml_escape_never_panics(s in "\\PC*") {
            let _ = xml_escape(&s);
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
