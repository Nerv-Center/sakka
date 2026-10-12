//! Section-page rendering shared by publication and isolated editor previews.
//! Theme templates own the chrome; document validation precedes rendering.
use super::*;
use crate::page_document::{
    ManagedSnippet, PageDocument, PageSectionProps, SnippetPlacement, scoped_css,
};
use anyhow::bail;

/// Render one validated document using the same theme and feed partials as the site.
/// `run_scripts` is false for ordinary editor previews, regardless of permission.
#[allow(clippy::too_many_arguments)]
pub fn render_section_page(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
    title: &str,
    slug: &str,
    document: &PageDocument,
    snippets: &[ManagedSnippet],
    run_scripts: bool,
    preview: bool,
) -> Result<String> {
    document.validate(slug)?;
    let space = document
        .space
        .as_ref()
        .and_then(|slug| graph.spaces().into_iter().find(|(_, s)| &s.slug == slug));
    let theme = document
        .theme
        .as_deref()
        .or_else(|| space.as_ref().and_then(|(_, s)| s.config.theme.as_deref()))
        .unwrap_or_else(|| graph.config().theme());
    let scope = space
        .as_ref()
        .map(|(_, s)| format!("space.{}", s.slug))
        .unwrap_or_else(|| "default".into());
    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &scope);
    insert_nav(&mut ctx, graph);
    ctx.insert("page_title", title);
    ctx.insert("page_editor_preview", &preview);
    ctx.insert("card_specs", &build_card_specs(themes_dir, graph));
    ctx.insert("catalog", &build_card_catalog(themes_dir, theme));
    ctx.insert(
        "card_style_default",
        &theme_default_card_style(themes_dir, theme),
    );

    let posts = all_public_posts(graph);
    let spaces = build_spaces_list(graph);
    let public_urls: std::collections::HashSet<_> =
        posts.iter().map(|&id| post_card(graph, id).url).collect();
    let mut css = include_str!("section_page/styles.css").to_owned();
    let mut scripts = String::new();
    let page_id = format!("page-{slug}");
    if document.css_enabled {
        css.push_str(&scoped_css(&document.css, &page_id)?);
    }
    if preview && run_scripts && document.script_enabled {
        append_script(
            &mut scripts,
            snippets,
            document.script.as_deref(),
            &page_id,
            preview,
        )?;
    }
    let mut content = format!("<div id=\"{page_id}\" class=\"section-page\">");
    for (index, section) in document.sections.iter().enumerate() {
        let root = format!("section-{}", section.id);
        let mut data = serde_json::to_value(section)?;
        match &section.props {
            PageSectionProps::Posts { count, .. } | PageSectionProps::Spaces { count, .. } => {
                // An empty space selection means all public spaces.
                if data.get("space").and_then(|v| v.as_str()) == Some("") {
                    data.as_object_mut().unwrap().remove("space");
                }
                let mut resolved = resolve_home_sections(
                    graph,
                    &serde_json::to_string(&vec![data])?,
                    themes_dir,
                    theme,
                    &posts,
                    &spaces,
                );
                let view = resolved
                    .first_mut()
                    .expect("validated collection type resolves");
                view.posts.retain(|post| public_urls.contains(&post.url));
                view.posts.truncate(*count as usize);
                view.spaces.truncate(*count as usize);
                data = serde_json::to_value(view)?;
            }
            PageSectionProps::Text { body, .. } | PageSectionProps::Buttons { body, .. } => {
                data["body"] = ammonia::clean(body).into();
            }
            PageSectionProps::Hero { hero_image, .. } => {
                data["hero_image"] = normalize_media_src(hero_image).into();
            }
            PageSectionProps::Gallery { images, .. } => {
                for (index, image) in images.iter().enumerate() {
                    data["images"][index]["src"] = normalize_media_src(&image.src).into();
                }
            }
        }
        ctx.insert("section", &data);
        ctx.insert("first_section", &(index == 0));
        let template = match section.props {
            PageSectionProps::Posts { .. } => "partials/home_posts.html",
            PageSectionProps::Spaces { .. } => "partials/home_spaces.html",
            _ => "partials/page_section.html",
        };
        // Built-in authored sections are rendered from a fixed template, never user HTML templates.
        let mut body = if template == "partials/page_section.html" {
            authored_sections().render("section.html", &ctx)?
        } else {
            engine.render(theme, template, &ctx)?
        };
        if let PageSectionProps::Spaces { title, .. } = &section.props {
            if !title.is_empty() {
                body = format!("<h2>{}</h2>{body}", escape_attr(title));
            }
        }
        content.push_str(&format!("<section id=\"{root}\" data-page-section=\"{}\" class=\"page-section\">{body}</section>",section.id));
        if section.css_enabled {
            css.push_str(&scoped_css(&section.css, &root)?);
        }
        if preview && run_scripts && section.script_enabled {
            append_script(
                &mut scripts,
                snippets,
                section.script.as_deref(),
                &root,
                true,
            )?;
        }
    }
    content.push_str("</div>");
    if !preview && run_scripts && !section_page_scripts(document, snippets, slug)?.is_empty() {
        scripts = format!(
            "<script src=\"{}/static/pages/{slug}.js\" defer></script>",
            escape_attr(&graph.config().base_url)
        );
    }
    ctx.insert("content", &content);
    ctx.insert(
        "has_hero_heading",
        &document.sections.first().is_some_and(
            |s| matches!(&s.props, PageSectionProps::Hero {title,..} if !title.is_empty()),
        ),
    );
    let template = if engine.has_template(theme, "section_page.html") {
        "section_page.html"
    } else {
        "page.html"
    };
    let html = engine.render(theme, template, &ctx)?;
    // CSS scanner permits strings: escaping a closing style tag keeps authored
    // text inside its stylesheet even when a string contains HTML markup.
    let css = css.replace('<', "\\3c ");
    let html = html.replacen("</head>", &format!("<style>{css}</style></head>"), 1);
    let mut html = html;
    let end = html.rfind("</body>").unwrap_or(html.len());
    html.insert_str(end, &scripts);
    Ok(html)
}

fn authored_sections() -> &'static tera::Tera {
    static TEMPLATES: LazyLock<tera::Tera> = LazyLock::new(|| {
        let mut engine = tera::Tera::default();
        engine
            .add_raw_template("section.html", include_str!("section_page/section.html"))
            .expect("built-in section template");
        engine
    });
    &TEMPLATES
}

fn append_script(
    out: &mut String,
    snippets: &[ManagedSnippet],
    id: Option<&str>,
    root: &str,
    preview: bool,
) -> Result<()> {
    let Some(script) = snippets.iter().find(|s| {
        Some(s.id.as_str()) == id
            && s.enabled
            && s.placement == SnippetPlacement::Pages
            && s.snippet_type == "js"
    }) else {
        return Ok(());
    };
    // Raw HTML closing tags are not JavaScript; reject instead of changing code
    // or allowing a script attachment to inject new elements into the document.
    if script.code.to_ascii_lowercase().contains("</script") {
        bail!("Script '{}' contains a closing script tag", script.name);
    }
    let marker = if preview {
        " data-sakka-preview-script"
    } else {
        ""
    };
    out.push_str(&format!("<script{marker}>(()=>{{const root=document.getElementById({});if(root){{\n{}\n}}}})();</script>",serde_json::to_string(root)?,script.code));
    Ok(())
}

/// External production script: keeps public pages compatible with script-src self.
pub fn section_page_scripts(
    document: &PageDocument,
    snippets: &[ManagedSnippet],
    slug: &str,
) -> Result<String> {
    document.validate(slug)?;
    let mut out = String::new();
    let mut attach = |id: Option<&str>, root: String| -> Result<()> {
        if let Some(script) = snippets.iter().find(|s| {
            Some(s.id.as_str()) == id
                && s.enabled
                && s.placement == SnippetPlacement::Pages
                && s.snippet_type == "js"
        }) {
            out.push_str(&format!(
                "(()=>{{const root=document.getElementById({});if(root){{\n{}\n}}}})();\n",
                serde_json::to_string(&root)?,
                script.code
            ));
        }
        Ok(())
    };
    if document.script_enabled {
        attach(document.script.as_deref(), format!("page-{slug}"))?;
    }
    for section in &document.sections {
        if section.script_enabled {
            attach(section.script.as_deref(), format!("section-{}", section.id))?;
        }
    }
    Ok(out)
}

/// Add preview-only selection messaging without giving the parent DOM access.
pub fn page_editor_preview(html: &str, test_scripts: bool) -> String {
    let bridge = include_str!("section_page/preview.js").replace(
        "TEST_INTERACTION",
        if test_scripts { "true" } else { "false" },
    );
    let mut html = html.to_owned();
    let end = html.rfind("</body>").unwrap_or(html.len());
    html.insert_str(
        end,
        &format!("<script data-sakka-preview-script>{bridge}</script>"),
    );
    html
}

#[cfg(test)]
mod tests;
