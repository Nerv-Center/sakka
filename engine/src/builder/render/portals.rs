//! Writes authored space indexes and archives through the shared document
//! renderer. Existing category and article generation remains independent.

use super::*;
use sakka_content::page_document::ManagedSnippet;

pub(super) fn render(
    templates: &TemplateEngine,
    graph: &ContentGraph,
    themes: &Path,
    space: SpaceId,
    snippets: &[ManagedSnippet],
    output: &Path,
    chrome: impl Fn(&str, &str) -> String,
) -> Result<()> {
    let data = graph.space(space);
    let document = graph.portal(space).context("Missing Portal document")?;
    let renderer = pages::SectionPageRenderer::for_portal(
        templates,
        graph,
        themes,
        space,
        document,
        snippets,
        graph.config().security.allow_custom_js,
        false,
    )?;
    let base = format!("{}/{}", type_prefix(&data.config.space_type), data.slug);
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
            chrome(&renderer.render(number)?, &format!("/{path}")),
        )?;
    }
    let scripts = renderer.scripts()?;
    if !scripts.is_empty() {
        let directory = output.join("static/portals");
        std::fs::create_dir_all(&directory)?;
        std::fs::write(directory.join(format!("{}.js", data.slug)), scripts)?;
    }
    Ok(())
}
