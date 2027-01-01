//! Renders a site and runs its build hooks; preserves the synchronous build contract.

use crate::builder::BuildReport;
use crate::builder::PageData;
use crate::builder::ThemeExclusion;
use crate::builder::assets::copy_content_assets;
use crate::builder::assets::copy_theme_static_assets;
use crate::builder::assets::minify_static_assets;
use crate::builder::markup::extract_wikilink_targets;
use crate::builder::markup::finalize_card_videos;
use crate::builder::markup::generate_search_index;
use crate::builder::markup::resolve_wikilinks_in_html;
use crate::builder::markup::rewrite_video_variants;
use crate::builder::og_images::generate_og_images;
use crate::cache::BuildCache;
use crate::cache::multi_hash;
use crate::compiler_process::{
    CompileRequest,
    sources::load_modules,
    supervisor::{self, CancelSignal},
};
use anyhow::Context;
use anyhow::Result;
use rayon::prelude::*;
use sakka_content::config::SiteConfig;
use sakka_content::content::graph::ContentGraph;
use sakka_content::content::graph::ContentId;
use sakka_content::content::graph::SpaceId;
use sakka_content::content::graph::type_prefix;
use sakka_content::render::feed;
use sakka_content::render::library_media::{LibraryFacts, MediaAddresses, apply_to_html};
use sakka_content::render::pages;
use sakka_content::render::sitemap;
use sakka_content::render::templates::TemplateEngine;
use sakka_content::sidebar_document::SidebarTarget;
use std::path::Path;
mod owned_pages;
mod portals;
mod routes;

/// Resolve "the default theme" the one way it's meant everywhere in this
/// module: TOML `default_theme`, overridden by the DB `site.default_theme`
/// setting. This is the value `TemplateEngine::load_lenient` treats as
/// fatal-if-broken and every "excluded theme -> default" fallback in
/// CLI and queued builds anchor on — both used to recompute it via their
/// own separately-typed-out `SiteConfig::load` + `apply_overrides` +
/// `.theme()` sequence, which is exactly the kind of duplication that lets
/// the two silently drift apart if only one call site is ever updated.
pub(super) fn resolve_default_theme(
    project_dir: &Path,
    overrides: &sakka_content::config::SiteOverrides,
) -> Result<String> {
    let mut cfg = SiteConfig::load(project_dir)?;
    cfg.apply_overrides(overrides);
    Ok(cfg.theme().to_string())
}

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
    render_with_portals(
        project_dir,
        output_dir,
        include_drafts,
        overrides,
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
    )
    .map(|(report, _)| report)
}

pub(super) fn render_with_portals(
    project_dir: &Path,
    output_dir: &Path,
    include_drafts: bool,
    overrides: &sakka_content::config::SiteOverrides,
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
) -> Result<(
    BuildReport,
    sakka_content::navigation::identity::OwnedSnapshots,
)> {
    let mut config = SiteConfig::load(project_dir)?;
    config.apply_overrides(overrides);
    // Set standalone pages nav entries on config
    for p in standalone_pages {
        if p.in_nav {
            config.nav_pages.push(sakka_content::config::NavLink {
                label: p.title.clone(),
                url: p.slug.clone(),
                icon: String::new(),
            });
        }
    }
    // Custom nav links are set on config by build_async before calling build()
    let content_dir = project_dir.join("content");
    let themes_dir = project_dir.join("themes");
    let lib_sources = load_modules(project_dir, 0)?;
    let helper_parts: Vec<&str> = lib_sources
        .iter()
        .flat_map(|(name, source)| [name.as_str(), source.as_str()])
        .collect();
    let helper_hash = multi_hash(&helper_parts).to_string();
    let per_page = config.per_page();
    let hooks = config.hooks.clone();
    let default_media_base = config.media.base_url();
    let media_config = config.media.clone();

    // Pre-build hooks
    run_hooks(&hooks.pre_build, "pre_build", project_dir, output_dir)?;

    println!("Loading content...");
    // The graph takes the config; keep what the library media pass needs.
    let media_addresses = MediaAddresses::new(&config.base_url, &config.media);
    let mut graph = ContentGraph::load(&content_dir, config, include_drafts, preloaded)?;
    if let Some(portals) = portals {
        graph.set_portals(portals)?;
    }
    if let Some(owned) = owned {
        graph.set_owned_snapshots(owned)?;
    }

    // The documents above are exported, so their links into private spaces are
    // already taken out. Rendering leaves out those of the others.
    let mut links_to_private_spaces = graph.links_to_private_spaces().to_vec();
    links_to_private_spaces.extend(graph.private_links_in(
        home,
        home.space.as_deref(),
        "home page",
    )?);

    // Resolve per-space media base URLs. Spaces with a configured backend_name
    // use that backend's public_url; others fall back to the site default.
    let space_media_base: std::collections::HashMap<SpaceId, String> = graph
        .spaces()
        .iter()
        .map(|(sid, data)| {
            let base = match &data.config.backend_name {
                Some(name) => media_config.backend_base_url(name),
                None => default_media_base.clone(),
            };
            (*sid, base)
        })
        .collect();

    // Load build cache for incremental compilation
    let mut cache = BuildCache::load(project_dir);

    // Collect work list first (immutable), then compile (mutable)
    let work: Vec<_> = graph
        .all_content()
        .into_iter()
        .map(|(cid, sid, _)| {
            let cache_key = graph.cache_key(cid);
            let media_base = space_media_base.get(&sid).unwrap_or(&default_media_base);
            // Include spoiler_labels_json and media_base in the hash so
            // config changes invalidate cached posts and force recompilation.
            let mut captured_parts: Vec<&str> = Vec::new();
            if let Some(input) = graph.captured_input(cid) {
                captured_parts.push(&input.envelope_hash);
                for (path, hash) in &input.virtual_data_hashes {
                    captured_parts.extend([path.as_str(), hash.as_str()]);
                }
            }
            let hash = crate::cache::compile_hash(
                env!("CARGO_PKG_VERSION"),
                &helper_hash,
                spoiler_labels_json,
                media_base,
                &graph.content(cid).typst_body,
                &captured_parts,
            );
            (cid, sid, cache_key, hash)
        })
        .collect();

    // Retain the complete input graph, including cache hits. Deleted or
    // renamed routes must not accumulate compiled HTML.
    let live_posts: std::collections::HashSet<&str> =
        work.iter().map(|(_, _, key, _)| key.as_str()).collect();
    cache
        .posts
        .retain(|key, _| live_posts.contains(key.as_str()));

    // Phase 1: resolve cache hits serially (fast HashMap lookups).
    let mut to_compile = Vec::new();
    let mut cached_hits = 0;

    for (cid, sid, cache_key, hash) in &work {
        if let Some(html) = cache.get(cache_key, *hash) {
            graph.set_compiled_html(*cid, html.to_string());
            cached_hits += 1;
        } else {
            let (body, data) = if let Some(input) = graph.captured_input(*cid) {
                let request =
                    sakka_content::content::source_envelope::compile_inputs(&input.envelope)?;
                (request.body, request.data)
            } else {
                (graph.content(*cid).typst_body.clone(), vec![])
            };
            to_compile.push((*cid, *sid, cache_key.clone(), *hash, body, data));
        }
    }

    // Phase 2: compile cache misses in parallel.
    if !to_compile.is_empty() {
        println!(
            "Compiling {} post{} ({} cached)...",
            to_compile.len(),
            if to_compile.len() == 1 { "" } else { "s" },
            cached_hits,
        );
    } else {
        println!("All {} posts cached, nothing to compile.", cached_hits);
    }
    let mut results = Vec::with_capacity(to_compile.len());
    // A bounded producer creates at most two jobs, even for a large site.
    // The shared admission budget also covers simultaneous author previews.
    for batch in to_compile.chunks(2) {
        let batch_results = std::thread::scope(|scope| -> Result<Vec<_>> {
            let mut jobs = Vec::new();
            for (cid, sid, cache_key, _hash, body, data) in batch {
                let media_base = space_media_base.get(sid).unwrap_or(&default_media_base);
                let modules = &lib_sources;
                jobs.push(
                    std::thread::Builder::new()
                        .name("build-compiler".into())
                        .spawn_scoped(scope, move || {
                            let request = CompileRequest {
                                data: data.clone(),
                                body: body.clone(),
                                modules: modules.clone(),
                                spoiler_labels_json: spoiler_labels_json.to_owned(),
                                media_base: media_base.to_owned(),
                            };
                            (
                                *cid,
                                cache_key.clone(),
                                supervisor::shared().compile(request, CancelSignal::default()),
                            )
                        })?,
                );
            }
            jobs.into_iter()
                .map(|job| {
                    job.join()
                        .map_err(|_| anyhow::anyhow!("Build compiler supervisor panicked"))
                })
                .collect()
        })?;
        results.extend(batch_results);
    }

    // Phase 3: apply results serially (graph + cache mutations).
    let mut compiled = 0;
    let mut errors = 0;

    for (i, (cid, cache_key, result)) in results.into_iter().enumerate() {
        let hash = to_compile[i].3;
        match result {
            Ok(html) => {
                cache.insert(cache_key.clone(), hash, html.clone());
                graph.set_compiled_html(cid, html);
                compiled += 1;
                println!("  Compiled {cache_key}");
            }
            Err(e) => {
                errors += 1;
                println!("  ERROR {cache_key}: {e}");
            }
        }
    }

    anyhow::ensure!(errors == 0, "Failed to compile {errors} content item(s)");

    // Wikilink resolution pass: replace `href="__wikilink:SLUG"` placeholders
    // with real URLs now that the full content graph is built. Only posts
    // containing the marker are processed — posts without wikilinks are skipped
    // entirely (avoids cloning their HTML in the parallel pass).
    const WL_MARKER: &str = "__wikilink:";
    let wl_ids: Vec<_> = graph
        .all_content()
        .into_iter()
        .filter_map(|(cid, _, _)| {
            let html = graph.content(cid).compiled_html.as_ref()?;
            if html.contains(WL_MARKER) {
                Some(cid)
            } else {
                None
            }
        })
        .collect();
    if !wl_ids.is_empty() {
        println!(
            "Resolving wikilinks in {} post{}...",
            wl_ids.len(),
            if wl_ids.len() == 1 { "" } else { "s" }
        );
    }
    let wl_resolved: Vec<_> = wl_ids
        .par_iter()
        .filter_map(|&cid| {
            let html = graph.content(cid).compiled_html.as_ref()?;
            let resolved = resolve_wikilinks_in_html(html, &graph);
            let targets = extract_wikilink_targets(html, &graph);
            if resolved != *html || !targets.is_empty() {
                Some((cid, resolved, targets))
            } else {
                None
            }
        })
        .collect();
    for (cid, html, targets) in wl_resolved {
        graph.set_compiled_html(cid, html);
        for target_cid in targets {
            graph.add_reference(cid, target_cid);
        }
    }

    // Video variant pass: rewrite `<video src="…">` to AV1/MP4 `<source>` children
    // for videos baitai has encoded. Runs every build (not cached) so a rebuild
    // after an encode finishes picks up new variants; only content with a `<video`
    // is touched, and each page uses its own space's media base.
    if !video_variants.is_empty() {
        let vid_ids: Vec<(ContentId, SpaceId)> = graph
            .all_content()
            .into_iter()
            .filter_map(|(cid, sid, _)| {
                let html = graph.content(cid).compiled_html.as_ref()?;
                if html.contains("<video") {
                    Some((cid, sid))
                } else {
                    None
                }
            })
            .collect();
        let rewritten: Vec<_> = vid_ids
            .par_iter()
            .filter_map(|&(cid, sid)| {
                let html = graph.content(cid).compiled_html.as_ref()?;
                let media_base = space_media_base.get(&sid).unwrap_or(&default_media_base);
                let out = rewrite_video_variants(html, media_base, video_variants);
                (out != *html).then_some((cid, out))
            })
            .collect();
        for (cid, html) in rewritten {
            graph.set_compiled_html(cid, html);
        }
    }

    println!("Loading templates...");
    let mut page_themes = Vec::new();
    let mut pages_of_private_spaces = std::collections::HashMap::new();
    for page in standalone_pages
        .iter()
        .filter(|page| page.mode == "sections")
    {
        let document: sakka_content::page_document::PageDocument =
            serde_json::from_str(&page.body)?;
        document.validate(&page.slug)?;
        links_to_private_spaces.extend(graph.private_links_in(
            &document,
            document.space.as_deref(),
            &format!("page {}", page.slug),
        )?);
        if let Some(space) = document.space
            && graph.published_destinations().private().has_space(&space)
        {
            pages_of_private_spaces.insert(page.slug.as_str(), space);
        }
        if let Some(theme) = document.theme {
            page_themes.push(theme);
        }
    }
    for sidebar in shared_sidebars.snapshots() {
        // "This space" is the space of the page the sidebar is on.
        let space = sidebar
            .draft
            .targets
            .iter()
            .find_map(|target| match target {
                SidebarTarget::Page { slug } => pages_of_private_spaces.get(slug.as_str()),
                SidebarTarget::Space { .. } => None,
            });
        links_to_private_spaces.extend(graph.private_links_in(
            &sidebar.draft.document,
            space.map(String::as_str),
            &format!("sidebar {}", sidebar.slug),
        )?);
    }
    let mut theme_names = graph.unique_themes();
    for theme in &page_themes {
        if !theme_names.contains(&theme.as_str()) {
            theme_names.push(theme);
        }
    }
    let default_theme = resolve_default_theme(project_dir, overrides)?;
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
                let post_html = pages::render_post_page(&templates, &graph, content_id)?;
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

    // Generate og:image social cards
    println!("Generating social cards...");
    let library = cover_rows.library()?;
    if let Some(warning) = generate_og_images(
        &graph,
        &themes_dir,
        project_dir,
        output_dir,
        supervisor::card_renderer(),
        cover_rows,
        &library,
    )? {
        tracing::warn!("{warning}");
    }

    // Save the compiled-post cache
    if let Err(e) = cache.save(project_dir) {
        eprintln!("Warning: failed to save build cache: {}", e);
    }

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
    copy_content_assets(&content_dir, output_dir, &included_spaces)?;
    std::fs::write(
        output_dir.join(crate::publication::PUBLISHED_THEMES_MANIFEST),
        serde_json::to_vec(&published_themes)?,
    )?;

    apply_library_media(output_dir, &media_addresses, &library)?;

    println!(
        "\nRender complete: {} compiled, {} cached, {} errors",
        compiled, cached_hits, errors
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
        links_to_private_spaces,
    };

    Ok((report, graph.public_owned_snapshots()))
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
