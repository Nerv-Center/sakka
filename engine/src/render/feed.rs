use crate::content::graph::{ContentGraph, ContentId, SubblogId};

fn rss_date(iso_date: &str) -> String {
    chrono::NaiveDate::parse_from_str(iso_date, "%Y-%m-%d")
        .map(|d| d.format("%a, %d %b %Y 00:00:00 GMT").to_string())
        .unwrap_or_else(|_| iso_date.to_string())
}

fn xml_escape(s: &str) -> String {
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
    content_ids: &[(ContentId, SubblogId, crate::content::graph::CategoryId)],
) -> Vec<FeedItem<'a>> {
    let base_url = &graph.config().base_url;
    let mut items: Vec<FeedItem> = content_ids
        .iter()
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
    let all = graph.all_content();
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

pub fn render_subblog_feed(graph: &ContentGraph, subblog: SubblogId) -> String {
    let sub_data = graph.subblog(subblog);
    let config = graph.config();

    let content_ids: Vec<_> = graph
        .categories_of(subblog)
        .iter()
        .flat_map(|(cat_id, _)| {
            graph
                .contents_of(*cat_id)
                .into_iter()
                .map(|(cid, _)| (cid, subblog, *cat_id))
        })
        .collect();

    let items = collect_feed_items(graph, &content_ids);
    let rendered = render_items(&items);

    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <rss version=\"2.0\">\n\
         \x20 <channel>\n\
         \x20   <title>{} — {}</title>\n\
         \x20   <link>{}/{}/</link>\n\
         \x20   <description>{}</description>\n\
         {}\
         \x20 </channel>\n\
         </rss>\n",
        xml_escape(&sub_data.config.name),
        xml_escape(&config.title),
        xml_escape(&config.base_url),
        xml_escape(&sub_data.slug),
        xml_escape(sub_data.config.description.as_deref().unwrap_or("")),
        rendered,
    )
}
