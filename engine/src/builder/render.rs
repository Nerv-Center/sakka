//! Renders a site and runs its build hooks; preserves the synchronous build contract.

use crate::builder::BuildReport;
use crate::builder::PageData;
use crate::builder::ThemeExclusion;
use crate::builder::assets::copy_theme_static_assets;
use crate::builder::assets::minify_static_assets;
use crate::builder::assets::{CardOverrides, copy_content_assets};
use crate::builder::markup::finalize_card_videos;
use crate::builder::markup::generate_search_index;
use crate::builder::og_images::{CardColors, generate_og_images};
use crate::compiler_process::supervisor;
use anyhow::Context;
use anyhow::Result;
use sakka_content::config::SiteConfig;
use sakka_content::content::graph::type_prefix;
use sakka_content::content::graph::{ContentGraph, SpaceId};
use sakka_content::render::feed;
use sakka_content::render::library_media::{LibraryFacts, MediaAddresses, apply_to_html};
use sakka_content::render::pages;
use sakka_content::render::sitemap;
use sakka_content::render::templates::TemplateEngine;
use std::path::Path;
pub(super) mod compilation;
mod owned_pages;
mod portals;
mod routes;

pub(super) fn render_into(
    project_dir: &Path,
    output_dir: &Path,
    include_drafts: bool,
    overrides: &sakka_content::config::SiteOverrides,
    spoiler_labels_json: &str,
    home: &sakka_content::page_document::PageDocument,
    standalone_pages: &[PageData],
    canary_secret: Option<&str>,
    minify: bool,
    preloaded: Option<&sakka_content::content::graph::PreloadedConfig>,
    // Map of media filename -> whether an AV1 variant exists, for videos baitai
    // has encoded. A normalized H.264 MP4 always exists for any entry. Empty for
    // CLI/watcher builds (no DB); `build_async` fills it from `baitai_jobs`.
    video_variants: &std::collections::HashMap<String, bool>,
    cover_rows: &dyn crate::media_read::LoadMediaRows,
    shared_sidebars: std::sync::Arc<pages::SharedSidebars>,
) -> Result<BuildReport> {
    let mut config = SiteConfig::load(project_dir)?;
    config.apply_overrides(overrides);
    render_with_portals(
        project_dir,
        output_dir,
        include_drafts,
        config,
        spoiler_labels_json,
        home,
        standalone_pages,
        canary_secret,
        minify,
        preloaded,
        video_variants,
        cover_rows,
        shared_sidebars,
        None,
        &[],
        None,
        #[cfg(all(test, feature = "serve"))]
        None,
    )
    .map(|(report, _)| report)
}

pub(super) fn render_with_portals(
    project_dir: &Path,
    output_dir: &Path,
    include_drafts: bool,
    config: SiteConfig,
    spoiler_labels_json: &str,
    home: &sakka_content::page_document::PageDocument,
    standalone_pages: &[PageData],
    _canary_secret: Option<&str>,
    minify: bool,
    preloaded: Option<&sakka_content::content::graph::PreloadedConfig>,
    video_variants: &std::collections::HashMap<String, bool>,
    cover_rows: &dyn crate::media_read::LoadMediaRows,
    shared_sidebars: std::sync::Arc<pages::SharedSidebars>,
    portals: Option<&[sakka_content::space_portal::PortalSnapshot]>,
    portal_snippets: &[sakka_content::page_document::ManagedSnippet],
    owned: Option<sakka_content::navigation::identity::OwnedSnapshots>,
    #[cfg(all(test, feature = "serve"))] runtime: Option<&tokio::runtime::Handle>,
) -> Result<(
    BuildReport,
    sakka_content::navigation::identity::OwnedSnapshots,
)> {
    let loaded = compilation::load(compilation::LoadInputs {
        project_dir,
        output_dir,
        include_drafts,
        config,
        standalone_pages,
        preloaded,
        portals,
        owned,
        #[cfg(all(test, feature = "serve"))]
        runtime,
    })?;
    let compiled = compilation::compile(loaded, spoiler_labels_json, video_variants)?;
    let rendered = render_pages(
        compiled,
        PageInputs {
            project_dir,
            output_dir,
            home,
            standalone_pages,
            canary_secret: _canary_secret,
            minify,
            video_variants,
            cover_rows,
            shared_sidebars,
            portal_snippets,
            page_themes: page_themes(standalone_pages)?,
            synchronous: true,
            #[cfg(all(test, feature = "serve"))]
            runtime,
        },
    )?;
    Ok((rendered.report, rendered.owned_exports))
}

pub(super) struct PageInputs<'a> {
    pub project_dir: &'a Path,
    pub output_dir: &'a Path,
    pub home: &'a sakka_content::page_document::PageDocument,
    pub standalone_pages: &'a [PageData],
    pub canary_secret: Option<&'a str>,
    pub minify: bool,
    pub video_variants: &'a std::collections::HashMap<String, bool>,
    pub cover_rows: &'a dyn crate::media_read::LoadMediaRows,
    pub shared_sidebars: std::sync::Arc<pages::SharedSidebars>,
    pub portal_snippets: &'a [sakka_content::page_document::ManagedSnippet],
    pub page_themes: Vec<String>,
    pub synchronous: bool,
    #[cfg(all(test, feature = "serve"))]
    pub runtime: Option<&'a tokio::runtime::Handle>,
}

pub(super) struct CardInputs {
    graph: ContentGraph,
    overrides: CardOverrides,
    colors: CardColors,
    library: std::collections::HashMap<String, LibraryFacts>,
}

impl CardInputs {
    #[cfg(feature = "serve")]
    pub(super) fn draw(
        self,
        project: &Path,
        output: &Path,
        rows: &dyn crate::media_read::LoadMediaRows,
    ) -> Result<()> {
        self.draw_images(project, output, rows)?;
        self.overrides.apply()
    }

    fn draw_images(
        &self,
        project: &Path,
        output: &Path,
        rows: &dyn crate::media_read::LoadMediaRows,
    ) -> Result<()> {
        println!("Generating social cards...");
        if let Some(warning) = generate_og_images(
            &self.graph,
            &self.colors,
            project,
            output,
            supervisor::card_renderer(),
            rows,
            &self.library,
        )? {
            tracing::warn!("{warning}");
        }
        Ok(())
    }
}

pub(super) struct Rendered {
    #[cfg(feature = "serve")]
    pub cards: CardInputs,
    pub report: BuildReport,
    pub owned_exports: sakka_content::navigation::identity::OwnedSnapshots,
}

pub(super) fn page_themes(standalone_pages: &[PageData]) -> Result<Vec<String>> {
    let mut page_themes = Vec::new();
    for page in standalone_pages
        .iter()
        .filter(|page| page.mode == "sections")
    {
        let document: sakka_content::page_document::PageDocument =
            serde_json::from_str(&page.body)?;
        document.validate(&page.slug)?;
        if let Some(theme) = document.theme {
            page_themes.push(theme);
        }
    }
    Ok(page_themes)
}
pub(super) fn render_pages(
    compiled: compilation::Compiled,
    input: PageInputs<'_>,
) -> Result<Rendered> {
    let compilation::Compiled {
        mut graph,
        cache,
        compiled,
        cached_hits,
    } = compiled;
    let PageInputs {
        project_dir,
        output_dir,
        home,
        standalone_pages,
        canary_secret: _canary_secret,
        minify,
        video_variants,
        cover_rows,
        shared_sidebars,
        portal_snippets,
        page_themes,
        synchronous,
        #[cfg(all(test, feature = "serve"))]
        runtime,
    } = input;
    let themes_dir = project_dir.join("themes");
    let content_dir = project_dir.join("content");
    let per_page = graph.config().per_page();
    let media_addresses = MediaAddresses::new(&graph.config().base_url, &graph.config().media);
    #[cfg(all(test, feature = "serve"))]
    if let Some(runtime) = runtime {
        runtime.block_on(crate::api::auth::credential_race_tests::pause(
            "build-pages",
            &project_dir.to_string_lossy(),
        ));
        runtime.block_on(crate::api::auth::credential_race_tests::pause(
            "build-counts",
            &format!("{}:{compiled}:{cached_hits}", project_dir.display()),
        ));
    }
    println!("Loading templates...");

    let mut theme_names = graph.unique_themes();
    for theme in &page_themes {
        if !theme_names.contains(&theme.as_str()) {
            theme_names.push(theme);
        }
    }
    let default_theme = graph.config().theme().to_owned();
    // A non-default theme whose templates fail to parse (or whose directory
    // has gone missing) is excluded rather than failing the whole build; the
    // default theme's own failure stays fatal. Excluded content falls back
    // to the default theme via `clear_unavailable_themes`.
    let (templates, excluded) =
        TemplateEngine::load_lenient(&themes_dir, &theme_names, &default_theme)?;
    let templates = templates.with_sidebars(std::sync::Arc::clone(&shared_sidebars))?;
    let excluded_theme_names: Vec<String> = excluded.iter().map(|(name, _)| name.clone()).collect();
    graph.clear_unavailable_themes(&excluded_theme_names);
    let theme_exclusions: Vec<ThemeExclusion> = excluded
        .into_iter()
        .map(|(theme, reason)| ThemeExclusion { theme, reason })
        .collect();

    routes::check(
        &templates,
        &graph,
        &themes_dir,
        standalone_pages,
        portal_snippets,
    )?;

    // Production callers provide a fresh stage. Keep any files produced by
    // pre-build hooks in that same stage.
    std::fs::create_dir_all(output_dir)?;

    println!("Rendering pages...");

    // Page script injection closure — captures config values once
    let base_url = graph.config().base_url.as_str();
    let bar = |html: &str, edit: Option<&str>, admin: Option<&str>, _page_path: &str| -> String {
        let html = finalize_card_videos(html, video_variants);
        let out = crate::page_controls::inject_page_scripts(&html, base_url, edit, admin);
        #[cfg(feature = "serve")]
        let out = {
            let out = mamori::crawlers::inject_honeypot(&out, crate::CRAWLER_TRAP_PATH);
            match _canary_secret {
                Some(secret) => mamori::crawlers::inject_canary(&out, secret, _page_path),
                None => out,
            }
        };
        out
    };
    // Extended variant: also injects a sakka-new meta for "Add…" actions.
    let bar_new = |html: &str,
                   edit: Option<&str>,
                   admin: Option<&str>,
                   new: Option<&str>,
                   _page_path: &str|
     -> String {
        let html = finalize_card_videos(html, video_variants);
        let out = crate::page_controls::inject_page_scripts_ext(&html, base_url, edit, admin, new);
        #[cfg(feature = "serve")]
        let out = {
            let out = mamori::crawlers::inject_honeypot(&out, crate::CRAWLER_TRAP_PATH);
            match _canary_secret {
                Some(secret) => mamori::crawlers::inject_canary(&out, secret, _page_path),
                None => out,
            }
        };
        out
    };

    // Home page
    let home_renderer = pages::SectionPageRenderer::for_home(
        &templates,
        &graph,
        &themes_dir,
        home,
        portal_snippets,
        graph.config().security.allow_custom_js,
        false,
    )?;
    std::fs::write(
        output_dir.join("index.html"),
        bar(&home_renderer.render(1)?, None, None, "/"),
    )?;
    let home_scripts = home_renderer.scripts()?;
    if !home_scripts.is_empty() {
        let directory = output_dir.join("static");
        std::fs::create_dir_all(&directory)?;
        std::fs::write(directory.join("home-portal.js"), home_scripts)?;
    }

    // 404 page
    let not_found_html = pages::render_404(&templates, &graph)?;
    std::fs::write(
        output_dir.join("404.html"),
        bar(&not_found_html, None, None, "/404"),
    )?;

    // Standalone pages
    for (slug, scripts) in shared_sidebars.scripts()? {
        if !scripts.is_empty() {
            let dir = output_dir.join("static/sidebars");
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join(format!("{slug}.js")), scripts)?;
        }
    }
    for p in standalone_pages {
        let slug = p.slug.trim_matches('/');
        if p.layout == "blank" && p.mode == "code" {
            // Code mode + blank layout: write raw HTML directly.
            let dir = output_dir.join(slug);
            std::fs::create_dir_all(&dir)?;
            let page_path = format!("/{slug}");
            std::fs::write(dir.join("index.html"), bar(&p.body, None, None, &page_path))?;
        } else {
            let html = if p.mode == "sections" {
                let document = serde_json::from_str(&p.body)?;
                if graph.config().security.allow_custom_js {
                    let scripts = pages::section_page_scripts(&document, &p.snippets, slug)?;
                    if !scripts.is_empty() {
                        let scripts_dir = output_dir.join("static/pages");
                        std::fs::create_dir_all(&scripts_dir)?;
                        std::fs::write(scripts_dir.join(format!("{slug}.js")), scripts)?;
                    }
                }
                let renderer = pages::SectionPageRenderer::new(
                    &templates,
                    &graph,
                    &themes_dir,
                    &p.title,
                    slug,
                    &document,
                    &p.snippets,
                    graph.config().security.allow_custom_js,
                    false,
                )?;
                for page_num in 2..=renderer.page_count() {
                    let html = renderer.render(page_num)?;
                    let dir = output_dir
                        .join(slug)
                        .join("page")
                        .join(page_num.to_string());
                    std::fs::create_dir_all(&dir)?;
                    std::fs::write(
                        dir.join("index.html"),
                        bar(&html, None, None, &format!("/{slug}/page/{page_num}")),
                    )?;
                }
                renderer.render(1)?
            } else {
                pages::render_page(&templates, &graph, &p.title, &p.mode, &p.body)?
            };
            let dir = output_dir.join(slug);
            std::fs::create_dir_all(&dir)?;
            let page_path = format!("/{slug}");
            std::fs::write(dir.join("index.html"), bar(&html, None, None, &page_path))?;
        }
    }

    // Directory pages (only rendered when spaces of that type exist)
    let directory_renderers: &[(
        &str,
        fn(&TemplateEngine, &ContentGraph, &Path) -> Result<String>,
    )] = &[
        ("blogs", pages::render_blogs_directory),
        ("wikis", pages::render_wikis_directory),
        ("notes", pages::render_notes_directory),
    ];
    for (kind, render_fn) in directory_renderers {
        let has_spaces = graph
            .public_spaces()
            .iter()
            .any(|(_, space)| type_prefix(&space.config.space_type) == *kind);
        if has_spaces {
            let html = render_fn(&templates, &graph, &themes_dir)?;
            let dir = output_dir.join(kind);
            std::fs::create_dir_all(&dir)?;
            std::fs::write(
                dir.join("index.html"),
                bar(&html, None, None, &format!("/{kind}")),
            )?;
        }
    }

    // Global RSS feed
    let global_feed = feed::render_global_feed(&graph);
    std::fs::write(output_dir.join("feed.xml"), global_feed)?;

    // Sitemap (robots.txt is now served dynamically by the Axum server)
    let sitemap_xml = sitemap::render_sitemap(&graph);
    std::fs::write(output_dir.join("sitemap.xml"), sitemap_xml)?;

    // Space pages
    for (sub_id, space_data) in graph.spaces() {
        let prefix = type_prefix(&space_data.config.space_type);
        let space_dir = output_dir.join(prefix).join(&space_data.slug);
        std::fs::create_dir_all(&space_dir)?;

        let admin = format!("spaces/{}", space_data.slug);
        let space_path = format!("/{}/{}", prefix, space_data.slug);
        if graph.portal(sub_id).is_some() {
            portals::render(
                &templates,
                &graph,
                &themes_dir,
                sub_id,
                portal_snippets,
                output_dir,
                |html, path| bar(html, None, Some(&admin), path),
            )?;
        } else {
            let index_html = pages::render_space_index(&templates, &graph, &themes_dir, sub_id)?;
            // Notes spaces get a sakka-new meta so reader.js can show an "Add note" link.
            let new_note_path = (space_data.config.space_type == "notes")
                .then(|| format!("write/{}", space_data.slug));
            let index_out = bar_new(
                &index_html,
                None,
                Some(&admin),
                new_note_path.as_deref(),
                &space_path,
            );
            std::fs::write(space_dir.join("index.html"), index_out)?;
        }

        // Space RSS feed
        let space_feed = feed::render_space_feed(&graph, sub_id);
        std::fs::write(space_dir.join("feed.xml"), space_feed)?;

        // Category pages (paginated)
        let articles = (!synchronous).then(|| templates.articles_for_space(&graph, sub_id));
        #[cfg(all(test, feature = "serve"))]
        let articles = articles.map(|render| {
            let renders = std::cell::Cell::new(0);
            move |content_id| -> Result<String> {
                let html = render(content_id)?;
                let count = renders.get() + 1;
                renders.set(count);
                if count == 2
                    && let Some(runtime) = runtime
                {
                    runtime.block_on(crate::api::auth::credential_race_tests::pause(
                        "build-article-reuse",
                        &format!("{}:{}", project_dir.display(), space_data.slug),
                    ));
                }
                Ok(html)
            }
        });
        for (cat_id, cat_data) in graph.categories_of(sub_id) {
            let cat_dir = space_dir.join(&cat_data.slug);
            std::fs::create_dir_all(&cat_dir)?;

            let total_posts = graph.post_count_for_category(cat_id);
            let total_pages = ((total_posts as f64) / (per_page as f64)).ceil() as usize;
            let total_pages = total_pages.max(1);

            // Page 1 is the main index
            let cat_path = format!("{}/{}", space_path, cat_data.slug);
            let page1 =
                pages::render_category_index(&templates, &graph, sub_id, cat_id, 1, per_page)?;
            std::fs::write(
                cat_dir.join("index.html"),
                bar(&page1, None, Some(&admin), &cat_path),
            )?;

            // Additional pages
            for page_num in 2..=total_pages {
                let page_dir = cat_dir.join("page").join(page_num.to_string());
                std::fs::create_dir_all(&page_dir)?;
                let paged_path = format!("{}/page/{}", cat_path, page_num);

                let page_html = pages::render_category_index(
                    &templates, &graph, sub_id, cat_id, page_num, per_page,
                )?;
                std::fs::write(
                    page_dir.join("index.html"),
                    bar(&page_html, None, Some(&admin), &paged_path),
                )?;
            }

            // Post pages
            for (content_id, content_data) in graph.contents_of(cat_id) {
                let post_dir = cat_dir.join(&content_data.slug);
                std::fs::create_dir_all(&post_dir)?;

                let edit = format!(
                    "{}/{}/{}",
                    space_data.slug, cat_data.slug, content_data.slug
                );
                let post_path = format!("{}/{}", cat_path, content_data.slug);
                let post_html = match &articles {
                    Some(render) => render(content_id)?,
                    None => pages::render_post_page(&templates, &graph, content_id)?,
                };
                std::fs::write(
                    post_dir.join("index.html"),
                    bar(&post_html, Some(&edit), None, &post_path),
                )?;
            }
        }

        // Tag pages (paginated)
        let tags = graph.tags_for_space(sub_id);
        if !tags.is_empty() {
            let tags_dir = space_dir.join("tags");
            std::fs::create_dir_all(&tags_dir)?;

            for (tag, posts) in &tags {
                let segment = sakka_content::navigation::tags::path_segment(tag);
                let tag_dir = tags_dir.join(&segment);
                std::fs::create_dir_all(&tag_dir)?;

                let total_tag_posts = posts.len();
                let total_tag_pages =
                    ((total_tag_posts as f64) / (per_page as f64)).ceil() as usize;
                let total_tag_pages = total_tag_pages.max(1);

                // Page 1 is the main index
                let tag_path = format!("{}/tags/{}", space_path, segment);
                let page1 =
                    pages::render_tag_index(&templates, &graph, sub_id, tag, posts, 1, per_page)?;
                std::fs::write(
                    tag_dir.join("index.html"),
                    bar(&page1, None, Some(&admin), &tag_path),
                )?;

                // Additional pages
                for page_num in 2..=total_tag_pages {
                    let page_dir = tag_dir.join("page").join(page_num.to_string());
                    std::fs::create_dir_all(&page_dir)?;
                    let tag_paged = format!("{}/page/{}", tag_path, page_num);

                    let page_html = pages::render_tag_index(
                        &templates, &graph, sub_id, tag, posts, page_num, per_page,
                    )?;
                    std::fs::write(
                        page_dir.join("index.html"),
                        bar(&page_html, None, Some(&admin), &tag_paged),
                    )?;
                }
            }
        }
    }

    // Search index
    owned_pages::render(
        &templates,
        &graph,
        &themes_dir,
        portal_snippets,
        output_dir,
        |html, admin, path| bar(html, None, Some(admin), path),
    )?;

    // Search index
    let search_json = generate_search_index(&graph);
    std::fs::write(output_dir.join("search-index.json"), search_json)?;

    let colors = CardColors::capture(&graph, &themes_dir);
    let mut cards = CardInputs {
        graph,
        colors,
        library: cover_rows.library()?,
        overrides: CardOverrides::default(),
    };
    // CLI builds draw before saving the cache and copying authored assets.
    // The server already saved its cache and will draw after enrichment.
    if synchronous {
        cards.draw_images(project_dir, output_dir, cover_rows)?;
        compilation::save(&cache, project_dir);
    }
    let graph = &cards.graph;

    // Copy only themes referenced by rendered pages. Unassigned theme source
    // must not enter the public output generation.
    //
    // Inheritance: if a theme declares `inherits = "base"` in theme.toml, its
    // base's static/ is copied first, then the child's static/ overlays it
    // (child files win). A child without its own static/ still gets the base
    // assets. Token CSS is emitted as base+delta so overridden tokens take
    // effect, and the theme's `identity.css` and `identity/*.css` join the
    // `theme` layer.
    let mut published_themes = graph.unique_themes();
    for theme in &page_themes {
        if !excluded_theme_names.contains(theme) && !published_themes.contains(&theme.as_str()) {
            published_themes.push(theme);
        }
    }
    published_themes.sort_unstable();
    copy_theme_static_assets(&themes_dir, output_dir, &default_theme, &published_themes)?;

    // Minify JS/CSS in output static directories (skipped for watcher rebuilds)
    if minify {
        minify_static_assets(&output_dir.join("static"))?;
    }

    // Keep root assets and use the same included spaces as rendering.
    // Traversing excluded private spaces would publish their assets.
    let included_spaces = graph
        .spaces()
        .into_iter()
        .map(|(_, space)| space.slug.as_str())
        .collect();
    copy_content_assets(
        &content_dir,
        output_dir,
        &included_spaces,
        (!synchronous).then_some(&mut cards.overrides),
    )?;
    std::fs::write(
        output_dir.join(crate::publication::PUBLISHED_THEMES_MANIFEST),
        serde_json::to_vec(&published_themes)?,
    )?;

    apply_library_media(output_dir, &media_addresses, &cards.library)?;

    println!(
        "\nRender complete: {} compiled, {} cached, 0 errors",
        compiled, cached_hits
    );
    if !theme_exclusions.is_empty() {
        println!(
            "{} theme exclusion(s) — content assigned to these fell back to the default theme:",
            theme_exclusions.len()
        );
        for ex in &theme_exclusions {
            println!("  - {}: {}", ex.theme, ex.reason);
        }
    }
    let invalid_publish_times = graph.invalid_publish_times().to_vec();
    if !invalid_publish_times.is_empty() {
        println!(
            "{} post(s) hidden until publish_at is an RFC 3339 time with a timezone:",
            invalid_publish_times.len()
        );
        for post in &invalid_publish_times {
            println!("  - {}: {:?}", post.post, post.publish_at);
        }
    }
    let report = BuildReport {
        theme_exclusions,
        invalid_publish_times,
        invalid_addresses: graph.invalid_addresses().to_vec(),
        // Read after rendering: pages record the links they dropped.
        links_to_left_out: graph.links_to_left_out(),
    };

    Ok(Rendered {
        report,
        owned_exports: graph.public_owned_snapshots(),
        #[cfg(feature = "serve")]
        cards,
    })
}

/// Apply library media metadata and storage addresses to every rendered HTML
/// file.
fn apply_library_media(
    output_dir: &Path,
    addresses: &MediaAddresses,
    facts: &std::collections::HashMap<String, LibraryFacts>,
) -> Result<()> {
    for entry in walkdir::WalkDir::new(output_dir) {
        let entry = entry?;
        if !entry.file_type().is_file()
            || entry
                .path()
                .extension()
                .is_none_or(|extension| extension != "html")
        {
            continue;
        }
        let original = std::fs::read_to_string(entry.path())?;
        let html = apply_to_html(&original, addresses, facts);
        if html != original {
            std::fs::write(entry.path(), html)?;
        }
    }
    Ok(())
}

pub(super) fn run_hooks(
    hooks: &[String],
    label: &str,
    project_dir: &Path,
    output_dir: &Path,
) -> Result<()> {
    if hooks.is_empty() {
        return Ok(());
    }
    let output_dir = crate::builder::pipeline::tool_path(output_dir)?;
    for cmd in hooks {
        println!("  [{}] {}", label, cmd);
        #[cfg(windows)]
        let status = {
            use std::os::windows::process::CommandExt;
            // cmd.exe parses a shell command, not a normal Windows argv item.
            // Ordinary argument escaping changes embedded quotes into literals.
            std::process::Command::new("cmd")
                .raw_arg(format!("/D /S /C \"{cmd}\""))
                .current_dir(project_dir)
                .env("SAKKA_OUTPUT_DIR", &output_dir)
                .status()
        };
        #[cfg(not(windows))]
        let status = std::process::Command::new("sh")
            .args(["-c", cmd])
            .current_dir(project_dir)
            .env("SAKKA_OUTPUT_DIR", &output_dir)
            .status();
        let status = status.with_context(|| format!("{} hook failed to start: {}", label, cmd))?;
        if !status.success() {
            anyhow::bail!("{} hook exited with {}: {}", label, status, cmd);
        }
    }
    Ok(())
}
