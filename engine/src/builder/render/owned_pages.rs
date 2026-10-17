//! Writes supporting pages with inherited space chrome and stable script paths.
use super::*;
use sakka_content::page_document::ManagedSnippet;

pub(super) fn render(
    templates: &TemplateEngine,
    graph: &ContentGraph,
    themes: &Path,
    snippets: &[ManagedSnippet],
    output: &Path,
    chrome: impl Fn(&str, &str, &str) -> String,
) -> Result<()> {
    let spaces: std::collections::HashMap<_, _> = graph
        .spaces()
        .into_iter()
        .map(|(id, data)| (data.slug.as_str(), id))
        .collect();
    for page in graph
        .owned_pages()
        .iter()
        .filter(|p| graph.published_destinations().get(&p.key).is_some())
    {
        let space = *spaces
            .get(page.space.as_str())
            .context("Published page owner is missing")?;
        let renderer = pages::SectionPageRenderer::for_space_page(
            templates,
            graph,
            themes,
            space,
            page,
            snippets,
            graph.config().security.allow_custom_js,
            false,
        )?;
        let base = format!("blogs/{}/{}", page.space, page.draft.slug);
        let admin = format!("s/{}/pages/{}", page.space, page.key.as_str());
        for number in 1..=renderer.page_count() {
            let path = if number == 1 {
                base.clone()
            } else {
                format!("{base}/page/{number}")
            };
            let directory = output.join(&path);
            std::fs::create_dir_all(&directory)?;
            std::fs::write(
                directory.join("index.html"),
                chrome(&renderer.render(number)?, &admin, &format!("/{path}")),
            )?;
        }
        let scripts = renderer.scripts()?;
        if !scripts.is_empty() {
            let directory = output.join("static/space-pages");
            std::fs::create_dir_all(&directory)?;
            std::fs::write(directory.join(format!("{}.js", page.key.as_str())), scripts)?;
        }
    }
    Ok(())
}
