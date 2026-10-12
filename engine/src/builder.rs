use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use rayon::prelude::*;
use tokio::sync::{watch, Mutex};

use crate::cache::{BuildCache, multi_hash};
use sakka_content::compiler::typst_compiler::{
    compile_typst, load_lib_files, default_spoiler_labels_json,
};
use sakka_content::config::SiteConfig;
use sakka_content::content::graph::{type_prefix, ContentGraph, ContentId, SpaceId};
use sakka_content::render::feed;
use sakka_content::render::og;
use sakka_content::render::pages;
use sakka_content::render::sitemap;
use sakka_content::render::templates::TemplateEngine;

/// Standalone page data passed from the async build layer.
pub struct PageData {
    pub slug: String,
    pub title: String,
    pub mode: String,
    pub body: String,
    pub layout: String,
    pub in_nav: bool,
}

/// One theme (or per-scope theme assignment) that couldn't be used as
/// configured and fell back to the site default — surfaced through the
/// build result so a caller doesn't need to tail server logs to notice.
/// `theme` is the name/slug that couldn't be used; `reason` is a one-line
/// human-readable cause (the underlying Tera error, or which scope's
/// assignment was dangling).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct ThemeExclusion {
    pub theme: String,
    pub reason: String,
}

/// Outcome of a build beyond plain success/failure: right now, just which
/// themes (if any) were silently excluded and fell back to the default.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct BuildReport {
    pub theme_exclusions: Vec<ThemeExclusion>,
}

/// Resolve "the default theme" the one way it's meant everywhere in this
/// module: TOML `default_theme`, overridden by the DB `site.default_theme`
/// setting. This is the value `TemplateEngine::load_lenient` treats as
/// fatal-if-broken and every "excluded theme -> default" fallback in
/// `build()`/`build_async()` anchors on — both used to recompute it via their
/// own separately-typed-out `SiteConfig::load` + `apply_overrides` +
/// `.theme()` sequence, which is exactly the kind of duplication that lets
/// the two silently drift apart if only one call site is ever updated.
fn resolve_default_theme(
    project_dir: &Path,
    overrides: &sakka_db::settings::SiteOverrides,
) -> Result<String> {
    let mut cfg = SiteConfig::load(project_dir)?;
    cfg.apply_overrides(overrides);
    Ok(cfg.theme().to_string())
}

/// Resolve one scope's effective theme from `theme_assignments`, falling
/// back to `default_theme` when the assigned slug has no directory under
/// `themes/` (e.g. the theme was deleted after being assigned) — and, from
/// that EFFECTIVE theme, its default card style (`[components.cards]
/// image_style`, DB override wins over the theme's own manifest).
///
/// Extracted out of `build_async`'s preload loop so both halves of what a
/// dangling assignment breaks are independently testable. The `is_dir()`
/// check is what stops the space's theme from being a bare dangling slug at
/// all — `TemplateEngine::load_lenient` would also catch it one layer later
/// via its own exclusion mechanism, so a regression here doesn't fail the
/// build or even change which template renders. But `theme_card_default` has
/// no such backstop: a regression here silently drops the space's card style
/// with no error, no warning, and no test failure unless something asserts
/// on it directly — which is exactly what this function exists to let a test
/// do without standing up a full `build_async` + rendered-HTML round trip.
///
/// Returns `(effective theme, that theme's default card style, an exclusion
/// notice if the assignment was dangling)`.
async fn resolve_space_theme(
    pool: &sakka_db::Pool,
    themes_dir: &Path,
    scope: &str,
    default_theme: &str,
    card_default_by_theme: &mut std::collections::HashMap<String, Option<String>>,
) -> (Option<String>, Option<String>, Option<ThemeExclusion>) {
    let (space_theme, notice) = match sakka_db::theme_assignments::resolve(pool, scope).await {
        Ok(slug) if themes_dir.join(&slug).is_dir() => (Some(slug), None),
        Ok(slug) => {
            let reason = format!(
                "theme assignment for scope '{scope}' points to missing theme '{slug}'; falling back to default theme '{default_theme}'"
            );
            tracing::warn!("{reason}");
            let notice = ThemeExclusion { theme: slug.clone(), reason };
            (Some(default_theme.to_string()), Some(notice))
        }
        Err(_) => (None, None),
    };

    // The effective theme's default card style — the theme-default card
    // structure: the DB cards config, else the theme's manifest
    // [components.cards] declaration.
    let eff_theme = space_theme.clone().unwrap_or_else(|| "vanilla-base".to_string());
    let theme_card_default = match card_default_by_theme.get(&eff_theme) {
        Some(v) => v.clone(),
        None => {
            let v = sakka_db::theme_configs::get(pool, &eff_theme, "component", "cards")
                .await.ok().flatten()
                .and_then(|cfg| cfg.get("image_style").and_then(|s| s.as_str()).map(String::from))
                .or_else(|| {
                    sakka_content::render::manifest::ThemeManifest::load(&themes_dir.join(&eff_theme))
                        .ok().flatten()
                        .and_then(|m| m.components.get("cards").and_then(|c| c.get("image_style")).cloned())
                });
            card_default_by_theme.insert(eff_theme, v.clone());
            v
        }
    };

    (space_theme, theme_card_default, notice)
}

pub fn build(
    project_dir: &Path,
    output_dir: &Path,
    include_drafts: bool,
    overrides: &sakka_db::settings::SiteOverrides,
    spoiler_labels_json: &str,
    home_sections: &str,
    standalone_pages: &[PageData],
    canary_secret: Option<&str>,
    minify: bool,
    preloaded: Option<&sakka_content::content::graph::PreloadedConfig>,
    // Map of media filename -> whether an AV1 variant exists, for videos baitai
    // has encoded. A normalized H.264 MP4 always exists for any entry. Empty for
    // CLI/watcher builds (no DB); `build_async` fills it from `baitai_jobs`.
    video_variants: &std::collections::HashMap<String, bool>,
) -> Result<BuildReport> {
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
    let lib_sources = load_lib_files(project_dir);
    let per_page = config.per_page();
    let hooks = config.hooks.clone();
    let default_media_base = config.media.base_url();
    let media_config = config.media.clone();

    // Pre-build hooks
    run_hooks(&hooks.pre_build, "pre_build", project_dir)?;

    println!("Loading content...");
    let mut graph = ContentGraph::load(&content_dir, config, include_drafts, preloaded)?;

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
            let hash = multi_hash(&[
                spoiler_labels_json,
                media_base,
                &graph.content(cid).typst_body,
            ]);
            (cid, sid, cache_key, hash)
        })
        .collect();

    // Phase 1: resolve cache hits serially (fast HashMap lookups).
    let mut to_compile = Vec::new();
    let mut cached_hits = 0;

    for (cid, sid, cache_key, hash) in &work {
        if let Some(html) = cache.get(cache_key, *hash) {
            graph.set_compiled_html(*cid, html.to_string());
            cached_hits += 1;
        } else {
            let body = graph.content(*cid).typst_body.clone();
            to_compile.push((*cid, *sid, cache_key.clone(), *hash, body));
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
    let results: Vec<_> = to_compile
        .par_iter()
        .map(|(cid, sid, cache_key, _hash, body)| {
            let media_base = space_media_base.get(sid).unwrap_or(&default_media_base);
            let result = compile_typst(body, &lib_sources, spoiler_labels_json, media_base);
            (*cid, cache_key.clone(), result)
        })
        .collect();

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

    // Wikilink resolution pass: replace `href="__wikilink:SLUG"` placeholders
    // with real URLs now that the full content graph is built. Only posts
    // containing the marker are processed — posts without wikilinks are skipped
    // entirely (avoids cloning their HTML in the parallel pass).
    const WL_MARKER: &str = "__wikilink:";
    let wl_ids: Vec<_> = graph.all_content().into_iter()
        .filter_map(|(cid, _, _)| {
            let html = graph.content(cid).compiled_html.as_ref()?;
            if html.contains(WL_MARKER) { Some(cid) } else { None }
        })
        .collect();
    if !wl_ids.is_empty() {
        println!("Resolving wikilinks in {} post{}...", wl_ids.len(), if wl_ids.len() == 1 { "" } else { "s" });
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
                if html.contains("<video") { Some((cid, sid)) } else { None }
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
    let theme_names = graph.unique_themes();
    let default_theme = resolve_default_theme(project_dir, overrides)?;
    // A non-default theme whose templates fail to parse (or whose directory
    // has gone missing) is excluded rather than failing the whole build; the
    // default theme's own failure stays fatal. Excluded content falls back
    // to the default theme via `clear_unavailable_themes`.
    let (templates, excluded) =
        TemplateEngine::load_lenient(&themes_dir, &theme_names, &default_theme)?;
    let excluded_theme_names: Vec<String> =
        excluded.iter().map(|(name, _)| name.clone()).collect();
    graph.clear_unavailable_themes(&excluded_theme_names);
    let theme_exclusions: Vec<ThemeExclusion> = excluded
        .into_iter()
        .map(|(theme, reason)| ThemeExclusion { theme, reason })
        .collect();

    // Clean and create output directory
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)
            .with_context(|| format!("Failed to clean output dir: {}", output_dir.display()))?;
    }
    std::fs::create_dir_all(output_dir)?;

    println!("Rendering pages...");

    // Page script injection closure — captures config values once
    let base_url = graph.config().base_url.as_str();
    let canary = canary_secret.map(|s| s.to_string());
    let bar = |html: &str, edit: Option<&str>, admin: Option<&str>, page_path: &str| -> String {
        let html = finalize_card_videos(html, video_variants);
        let mut out = crate::page_controls::inject_page_scripts(&html, base_url, edit, admin);
        #[cfg(feature = "serve")]
        {
            out = sakka_security::crawlers::inject_honeypot(&out);
            if let Some(ref secret) = canary {
                out = sakka_security::crawlers::inject_canary(&out, secret, page_path);
            }
        }
        out
    };
    // Extended variant: also injects a sakka-new meta for "Add…" actions.
    let bar_new = |html: &str, edit: Option<&str>, admin: Option<&str>, new: Option<&str>, page_path: &str| -> String {
        let html = finalize_card_videos(html, video_variants);
        let mut out = crate::page_controls::inject_page_scripts_ext(&html, base_url, edit, admin, new);
        #[cfg(feature = "serve")]
        {
            out = sakka_security::crawlers::inject_honeypot(&out);
            if let Some(ref secret) = canary {
                out = sakka_security::crawlers::inject_canary(&out, secret, page_path);
            }
        }
        out
    };

    // Home page
    let home_html = pages::render_home(&templates, &graph, &themes_dir, home_sections)?;
    std::fs::write(output_dir.join("index.html"), bar(&home_html, None, None, "/"))?;

    // 404 page
    let not_found_html = pages::render_404(&templates, &graph)?;
    std::fs::write(output_dir.join("404.html"), bar(&not_found_html, None, None, "/404"))?;

    // Standalone pages
    for p in standalone_pages {
        let slug = p.slug.trim_matches('/');
        if p.layout == "blank" && p.mode == "code" {
            // Code mode + blank layout: write raw HTML directly.
            let dir = output_dir.join(slug);
            std::fs::create_dir_all(&dir)?;
            let page_path = format!("/{slug}");
            std::fs::write(dir.join("index.html"), bar(&p.body, None, None, &page_path))?;
        } else if let Ok(html) = pages::render_page(&templates, &graph, &p.title, &p.mode, &p.body) {
            let dir = output_dir.join(slug);
            std::fs::create_dir_all(&dir)?;
            let page_path = format!("/{slug}");
            std::fs::write(dir.join("index.html"), bar(&html, None, None, &page_path))?;
        }
    }

    // Directory pages (only rendered when spaces of that type exist)
    let directory_renderers: &[(&str, fn(&TemplateEngine, &ContentGraph, &Path) -> Result<String>)] = &[
        ("blogs", pages::render_blogs_directory),
        ("wikis", pages::render_wikis_directory),
        ("notes", pages::render_notes_directory),
    ];
    for (kind, render_fn) in directory_renderers {
        if let Ok(html) = render_fn(&templates, &graph, &themes_dir) {
            let dir = output_dir.join(kind);
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join("index.html"), bar(&html, None, None, &format!("/{kind}")))?;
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
        let index_html = pages::render_space_index(&templates, &graph, &themes_dir, sub_id)?;
        // Notes spaces get a sakka-new meta so reader.js can show an "Add note" link.
        let new_note_path = (space_data.config.space_type == "notes")
            .then(|| format!("write/{}", space_data.slug));
        let index_out = bar_new(&index_html, None, Some(&admin), new_note_path.as_deref(), &space_path);
        std::fs::write(space_dir.join("index.html"), index_out)?;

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
            std::fs::write(cat_dir.join("index.html"), bar(&page1, None, Some(&admin), &cat_path))?;

            // Additional pages
            for page_num in 2..=total_pages {
                let page_dir = cat_dir.join("page").join(page_num.to_string());
                std::fs::create_dir_all(&page_dir)?;
                let paged_path = format!("{}/page/{}", cat_path, page_num);

                let page_html = pages::render_category_index(
                    &templates, &graph, sub_id, cat_id, page_num, per_page,
                )?;
                std::fs::write(page_dir.join("index.html"), bar(&page_html, None, Some(&admin), &paged_path))?;
            }

            // Post pages
            for (content_id, content_data) in graph.contents_of(cat_id) {
                let post_dir = cat_dir.join(&content_data.slug);
                std::fs::create_dir_all(&post_dir)?;

                let edit = format!("{}/{}/{}", space_data.slug, cat_data.slug, content_data.slug);
                let post_path = format!("{}/{}", cat_path, content_data.slug);
                let post_html = pages::render_post_page(&templates, &graph, content_id)?;
                std::fs::write(post_dir.join("index.html"), bar(&post_html, Some(&edit), None, &post_path))?;
            }
        }

        // Tag pages (paginated)
        let tags = graph.tags_for_space(sub_id);
        if !tags.is_empty() {
            let tags_dir = space_dir.join("tags");
            std::fs::create_dir_all(&tags_dir)?;

            for (tag, posts) in &tags {
                let tag_dir = tags_dir.join(tag);
                std::fs::create_dir_all(&tag_dir)?;

                let total_tag_posts = posts.len();
                let total_tag_pages =
                    ((total_tag_posts as f64) / (per_page as f64)).ceil() as usize;
                let total_tag_pages = total_tag_pages.max(1);

                // Page 1 is the main index
                let tag_path = format!("{}/tags/{}", space_path, tag);
                let page1 = pages::render_tag_index(
                    &templates, &graph, sub_id, tag, posts, 1, per_page,
                )?;
                std::fs::write(tag_dir.join("index.html"), bar(&page1, None, Some(&admin), &tag_path))?;

                // Additional pages
                for page_num in 2..=total_tag_pages {
                    let page_dir = tag_dir.join("page").join(page_num.to_string());
                    std::fs::create_dir_all(&page_dir)?;
                    let tag_paged = format!("{}/page/{}", tag_path, page_num);

                    let page_html = pages::render_tag_index(
                        &templates, &graph, sub_id, tag, posts, page_num, per_page,
                    )?;
                    std::fs::write(page_dir.join("index.html"), bar(&page_html, None, Some(&admin), &tag_paged))?;
                }
            }
        }
    }

    // Search index
    let search_json = generate_search_index(&graph);
    std::fs::write(output_dir.join("search-index.json"), search_json)?;

    // Generate og:image social cards
    println!("Generating social cards...");
    generate_og_images(&graph, &themes_dir, project_dir, output_dir, &mut cache)?;

    // Save updated cache (after OG generation so og_hashes are included)
    if let Err(e) = cache.save(project_dir) {
        eprintln!("Warning: failed to save build cache: {}", e);
    }

    // Copy theme static assets — each theme gets its own /static/themes/{name}/
    // directory. The default theme also copies to /static/ for backward compat.
    //
    // Inheritance: if a theme declares `inherits = "base"` in theme.toml, its
    // base's static/ is copied first, then the child's static/ overlays it
    // (child files win). A child without its own static/ still gets the base
    // assets. Token CSS is emitted as base+delta so overridden tokens take
    // effect, and the theme's identity.css structural skin is appended last.
    copy_theme_static_assets(&themes_dir, output_dir, &default_theme)?;

    // Minify JS/CSS in output static directories (skipped for watcher rebuilds)
    if minify {
        minify_static_assets(&output_dir.join("static"));
        precompress_static_assets(output_dir);
    }

    // Copy content assets (non-.typ files)
    copy_content_assets(&content_dir, output_dir)?;

    // Post-build hooks
    run_hooks(&hooks.post_build, "post_build", project_dir)?;

    println!(
        "\nBuild complete: {} compiled, {} cached, {} errors",
        compiled, cached_hits, errors
    );
    println!("Output: {}", output_dir.display());
    if !theme_exclusions.is_empty() {
        println!(
            "{} theme exclusion(s) — content assigned to these fell back to the default theme:",
            theme_exclusions.len()
        );
        for ex in &theme_exclusions {
            println!("  - {}: {}", ex.theme, ex.reason);
        }
    }

    Ok(BuildReport { theme_exclusions })
}

/// Copy every theme's static assets into the output tree and append its
/// generated identity layer.
///
/// Each theme gets its own `static/themes/{name}/` directory; the default theme
/// also copies to `static/` for backward compat. Every theme **on disk** is
/// built, not just the ones a space currently uses: the theme editor previews
/// and the cross-theme hub need an unused theme's stylesheet (with its appended
/// identity skin) to exist too.
///
/// Inheritance: a theme that declares `inherits = "base"` in `theme.toml` gets
/// its base's `static/` copied first, then its own `static/` overlaid (child
/// files win); a child without its own `static/` still gets the base assets.
/// Token CSS is emitted as base+delta so overridden tokens take effect, and the
/// theme's `identity.css` structural skin is appended last (both via
/// [`inject_theme_identity`]).
fn copy_theme_static_assets(
    themes_dir: &Path,
    output_dir: &Path,
    default_theme: &str,
) -> Result<()> {
    let all_themes: Vec<String> = std::fs::read_dir(themes_dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    for theme_name in &all_themes {
        let theme_dir = themes_dir.join(theme_name);
        let static_dir = theme_dir.join("static");
        let inherits =
            sakka_content::render::templates::theme_inherits(&theme_dir);
        let base_static = inherits
            .as_deref()
            .map(|b| themes_dir.join(b).join("static"));

        // Enter the body when the theme has its own static/ OR inherits one.
        let has_own_static = static_dir.exists();
        let has_base_static = base_static
            .as_ref()
            .map(|p| p.exists())
            .unwrap_or(false);
        if !has_own_static && !has_base_static {
            continue;
        }

        // Per-theme namespaced output path.
        let out_themed = output_dir
            .join("static")
            .join("themes")
            .join(theme_name);
        // Base first, then child overlay (child files win over base).
        if let Some(ref base_src) = base_static {
            if base_src.exists() {
                copy_dir_recursive(base_src, &out_themed)?;
            }
        }
        if has_own_static {
            copy_dir_recursive(&static_dir, &out_themed)?;
        }

        // Default theme also copies to /static/ root for backward compat.
        if theme_name == default_theme {
            let out_static = output_dir.join("static");
            if let Some(ref base_src) = base_static {
                if base_src.exists() {
                    copy_dir_recursive(base_src, &out_static)?;
                }
            }
            if has_own_static {
                copy_dir_recursive(&static_dir, &out_static)?;
            }
        }

        // Auto-generate @font-face rules from font files and inject into
        // the output style.css.  This means themes never need hardcoded
        // @font-face blocks — just drop a .woff2 in static/fonts/.
        inject_font_faces(&out_themed);
        inject_theme_identity(themes_dir, theme_name, &out_themed);
        if theme_name == default_theme {
            inject_font_faces(&output_dir.join("static"));
            inject_theme_identity(themes_dir, theme_name, &output_dir.join("static"));
        }
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        // Skip symlinks — prevents traversal outside the source directory.
        if ft.is_symlink() {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if ft.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

// ── Static asset minification ─────────────────────────────────────────
// Walks the output static directory and minifies .js and .css files
// in-place. Source files in themes/ remain readable; only output is minified.

fn minify_static_assets(static_dir: &Path) {
    if !static_dir.exists() {
        return;
    }
    minify_static_dir(static_dir);
}

/// Pre-compress static assets with Brotli and Gzip for zero-cost serving.
///
/// tower-http's ServeDir with `.precompressed_br()` / `.precompressed_gzip()`
/// will serve `file.br` or `file.gz` when the client accepts it, avoiding
/// any runtime compression overhead.
fn precompress_static_assets(output_dir: &Path) {
    let extensions = ["html", "css", "js", "json", "svg", "xml", "txt"];
    let min_size = 1024; // skip files under 1KB — compression overhead > savings

    for entry in walkdir::WalkDir::new(output_dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
    {
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !extensions.contains(&ext) {
            continue;
        }
        let Ok(data) = std::fs::read(path) else { continue };
        if data.len() < min_size {
            continue;
        }
        write_precompressed_variants(path, &data);
    }
}

/// Write Brotli + Gzip variants of `data` alongside `path` (`path.ext.br` /
/// `path.ext.gz`). Shared by the full precompression pass and the
/// post-injection refresh so both use identical codec settings.
fn write_precompressed_variants(path: &Path, data: &[u8]) {
    use std::io::Write;

    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");

    // Brotli (quality 6 — good ratio without slow encode)
    let br_path = path.with_extension(format!("{ext}.br"));
    if let Ok(mut file) = std::fs::File::create(&br_path) {
        let mut encoder = brotli::CompressorWriter::new(&mut file, 4096, 6, 22);
        if encoder.write_all(data).is_err() || encoder.flush().is_err() {
            let _ = std::fs::remove_file(&br_path);
        }
    }

    // Gzip (level 6 — default balance)
    let gz_path = path.with_extension(format!("{ext}.gz"));
    if let Ok(file) = std::fs::File::create(&gz_path) {
        let mut encoder = flate2::write::GzEncoder::new(file, flate2::Compression::new(6));
        if encoder.write_all(data).is_err() || encoder.finish().is_err() {
            let _ = std::fs::remove_file(&gz_path);
        }
    }
}

/// Refresh a rewritten file's precompressed variants — but only those that
/// already exist, mirroring whatever `precompress_static_assets` chose to
/// compress. Without this, `ServeDir`'s `.precompressed_br()` /
/// `.precompressed_gzip()` keeps serving the pre-rewrite bytes (e.g. page HTML
/// from before background/decoration script injection) to every client that
/// accepts compression — which is every real browser.
fn refresh_precompressed_variants(path: &Path, data: &[u8]) {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let br = path.with_extension(format!("{ext}.br"));
    let gz = path.with_extension(format!("{ext}.gz"));
    if br.exists() || gz.exists() {
        write_precompressed_variants(path, data);
    }
}

/// Refresh precompressed variants for the shared CSS/JS assets that are appended
/// to *after* the build's precompression pass — `style.css` receives component +
/// custom CSS, `custom.js` receives custom snippets. Only variants that already
/// exist are regenerated, so dev builds (which never precompress) stay untouched
/// while production keeps its compressed copies in sync with the served content.
async fn refresh_appended_static_variants(output_dir: &Path) -> Result<()> {
    let static_dir = output_dir.join("static");
    let mut targets = vec![static_dir.join("style.css"), static_dir.join("custom.js")];
    if let Ok(entries) = std::fs::read_dir(static_dir.join("themes")) {
        for entry in entries.flatten() {
            let theme_style = entry.path().join("style.css");
            if theme_style.is_file() {
                targets.push(theme_style);
            }
        }
    }
    tokio::task::spawn_blocking(move || {
        for path in &targets {
            if let Ok(data) = std::fs::read(path) {
                refresh_precompressed_variants(path, &data);
            }
        }
    })
    .await
    .map_err(|e| anyhow::anyhow!("static variant refresh task failed: {e}"))?;
    Ok(())
}

fn minify_static_dir(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            minify_static_dir(&path);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            match ext {
                "js" => minify_js_file(&path),
                "css" => minify_css_file(&path),
                _ => {}
            }
        }
    }
}

/// Minify a JavaScript file in-place using oxc (parse → minify → codegen).
/// Falls back to comment/whitespace stripping if oxc fails to parse.
fn minify_js_file(path: &Path) {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.ends_with(".min.js") {
        return;
    }
    let Ok(source) = std::fs::read(path) else { return };
    let Ok(source_text) = std::str::from_utf8(&source) else { return };

    // Parse → minify → codegen via oxc
    let allocator = oxc::allocator::Allocator::default();
    let source_type = oxc::span::SourceType::mjs();
    let ret = oxc::parser::Parser::new(&allocator, source_text, source_type).parse();

    if ret.diagnostics.is_empty() {
        let mut program = ret.program;
        let options = oxc::minifier::MinifierOptions {
            mangle: Some(oxc::mangler::MangleOptions::default()),
            compress: Some(oxc::minifier::CompressOptions::smallest()),
        };
        let min_ret = oxc::minifier::Minifier::new(options).minify(&allocator, &mut program);
        let code = oxc::codegen::Codegen::new()
            .with_options(oxc::codegen::CodegenOptions {
                minify: true,
                comments: oxc::codegen::CommentOptions::disabled(),
                ..oxc::codegen::CodegenOptions::default()
            })
            .with_scoping(min_ret.scoping)
            .build(&program)
            .code;

        if !code.is_empty() && code.len() < source.len() {
            let _ = std::fs::write(path, code.as_bytes());
            return;
        }
    }

    // Fallback: strip comments and collapse whitespace
    let stripped = strip_js_comments(source_text);
    if stripped.len() < source.len() {
        let _ = std::fs::write(path, stripped.as_bytes());
    }
}

/// Strip JS comments and collapse whitespace while preserving string literals.
/// Conservative: handles `'...'`, `"..."`, and avoids breaking regex literals
/// by only treating `//` and `/*` as comments when they follow whitespace,
/// line start, or certain operator characters.
fn strip_js_comments(input: &str) -> String {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(len);
    let mut i = 0;

    while i < len {
        // String literals — pass through verbatim
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            out.push(bytes[i]);
            i += 1;
            while i < len && bytes[i] != quote {
                if bytes[i] == b'\\' && i + 1 < len {
                    out.push(bytes[i]);
                    i += 1;
                }
                out.push(bytes[i]);
                i += 1;
            }
            if i < len {
                out.push(bytes[i]);
                i += 1;
            }
            continue;
        }

        // Single-line comment
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            // Skip to end of line
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }

        // Multi-line comment
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
            continue;
        }

        // Collapse runs of whitespace/newlines into a single space or newline.
        // Preserve at least one newline if the run contains one (for ASI safety).
        if bytes[i].is_ascii_whitespace() {
            let mut has_newline = false;
            while i < len && bytes[i].is_ascii_whitespace() {
                if bytes[i] == b'\n' {
                    has_newline = true;
                }
                i += 1;
            }
            out.push(if has_newline { b'\n' } else { b' ' });
            continue;
        }

        out.push(bytes[i]);
        i += 1;
    }

    // Safety: input was valid UTF-8 and we only removed/replaced ASCII chars.
    // The minifier only strips/replaces ASCII bytes, preserving multi-byte sequences.
    #[allow(unsafe_code)]
    unsafe { String::from_utf8_unchecked(out) }
}

/// Minify a CSS file in-place through sakka-css (lightningcss). Files already
/// minified (*.min.css) are skipped. Parse recoveries are surfaced on stderr:
/// each one names a construct browsers silently drop (an early-terminated
/// comment, a selector typo) — a build should be loud about those instead of
/// shipping the mangled bytes.
fn minify_css_file(path: &Path) {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.ends_with(".min.css") {
        return;
    }
    let Ok(source) = std::fs::read_to_string(path) else { return };
    let result = sakka_css::minify(&source);
    for warning in &result.warnings {
        eprintln!("warning: {}: {}", path.display(), warning);
    }
    if result.css.len() < source.len() {
        let _ = std::fs::write(path, result.css.as_bytes());
    }
}

// ── Font-face generation ─────────────────────────────────────────────
// Scans a theme's output `fonts/` directory for font files and generates
// @font-face CSS, then prepends it to the output `style.css` (stripping
// any existing @font-face blocks to avoid duplicates).

/// Strip all `@font-face { ... }` blocks from CSS source.
/// Uses a simple state machine — no regex dependency needed.
fn strip_font_face_blocks(css: &str) -> String {
    let mut result = String::with_capacity(css.len());
    let mut remaining = css;

    while let Some(start) = remaining.find("@font-face") {
        // Append everything before the @font-face
        result.push_str(&remaining[..start]);

        // Find the opening brace
        let after_keyword = &remaining[start..];
        let Some(brace_offset) = after_keyword.find('{') else {
            // Malformed — no opening brace, keep it as-is
            result.push_str(after_keyword);
            remaining = "";
            break;
        };

        // Find the matching closing brace
        let Some(close_offset) = after_keyword[brace_offset..].find('}') else {
            result.push_str(after_keyword);
            remaining = "";
            break;
        };

        // Skip past the block + any trailing whitespace
        let block_end = start + brace_offset + close_offset + 1;
        remaining = &remaining[block_end..];
        remaining = remaining.trim_start_matches(['\n', '\r']);
    }

    result.push_str(remaining);
    result
}

/// Generate @font-face CSS rules from font files in a directory.
fn generate_font_faces(fonts_dir: &Path) -> String {
    use crate::api::themes::font_meta_from_filename;

    if !fonts_dir.exists() {
        return String::new();
    }

    let mut faces = Vec::new();
    if let Ok(entries) = std::fs::read_dir(fonts_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let filename = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) => n.to_string(),
                None => continue,
            };
            let ext = filename.rsplit('.').next().unwrap_or("").to_lowercase();
            if ext != "woff2" {
                continue;
            }

            let meta = font_meta_from_filename(&filename);
            faces.push(format!(
                "@font-face {{\n    font-family: \"{}\";\n    src: url(\"fonts/{}\") format(\"{}\");\n    font-weight: {};\n    font-display: swap;\n}}",
                meta.family, filename, meta.format, meta.weight
            ));
        }
    }

    if faces.is_empty() {
        return String::new();
    }

    faces.sort(); // deterministic output
    faces.join("\n\n") + "\n\n"
}

/// Inject auto-generated @font-face into a theme's output style.css.
fn inject_font_faces(static_out_dir: &Path) {
    let fonts_dir = static_out_dir.join("fonts");
    let font_css = generate_font_faces(&fonts_dir);
    if font_css.is_empty() {
        return;
    }

    let style_path = static_out_dir.join("style.css");
    if !style_path.exists() {
        return;
    }

    let Ok(existing) = std::fs::read_to_string(&style_path) else {
        return;
    };

    // Strip existing @font-face blocks then prepend generated ones
    let stripped = strip_font_face_blocks(&existing);
    let result = format!("{}{}", font_css, stripped);

    if let Err(e) = std::fs::write(&style_path, result) {
        tracing::warn!("Failed to inject @font-face into {}: {}", style_path.display(), e);
    }
}

/// Append a theme's full identity layer to `out_dir/style.css`:
///
/// 1. **Token CSS** — if `themes_dir/<theme_name>/tokens.json` exists, emit
///    CSS custom properties via `emit_css`. When the theme inherits another,
///    the parent tokens are the base and the child tokens are the delta so
///    overriding tokens take precedence.
/// 2. **Structural skin** — if `themes_dir/<theme_name>/identity.css` exists,
///    append it after the token block. This is the theme's component-level CSS
///    that must survive static-file overlay (i.e. it lives in the theme root,
///    not in static/).
///
/// All steps are graceful: a missing file, an unreadable file, or a malformed
/// tokens.json each produce a `tracing::warn!` and skip that step without
/// touching the output.
fn inject_theme_identity(themes_dir: &Path, theme_name: &str, out_dir: &Path) {
    let theme_dir = themes_dir.join(theme_name);
    let mut appended = String::new();

    // ── 1. Token CSS ──────────────────────────────────────────────────────
    let tokens_path = theme_dir.join("tokens.json");
    if let Ok(theme_json) = std::fs::read_to_string(&tokens_path) {
        let inherits = sakka_content::render::templates::theme_inherits(&theme_dir);
        let base_json_opt = inherits.as_deref().and_then(|base_name| {
            let base_tokens = themes_dir.join(base_name).join("tokens.json");
            std::fs::read_to_string(&base_tokens).ok()
        });
        let result = match base_json_opt {
            Some(ref base_json) => {
                sakka_content::render::tokens::emit_css(base_json, Some(&theme_json))
            }
            None => sakka_content::render::tokens::emit_css(&theme_json, None),
        };
        match result {
            Ok(css) => appended.push_str(&css),
            Err(e) => tracing::warn!(
                "token emit failed for {}: {}",
                tokens_path.display(),
                e
            ),
        }
    }

    // ── 2. Structural skin (identity.css in theme root) ───────────────────
    let skin_path = theme_dir.join("identity.css");
    if let Ok(skin_css) = std::fs::read_to_string(&skin_path) {
        appended.push('\n');
        appended.push_str(&skin_css);
    }

    if appended.is_empty() {
        return;
    }

    let style_path = out_dir.join("style.css");
    let Ok(existing) = std::fs::read_to_string(&style_path) else { return };
    if let Err(e) = std::fs::write(
        &style_path,
        format!("{existing}\n/* identity */\n{appended}"),
    ) {
        tracing::warn!(
            "failed to append identity to {}: {}",
            style_path.display(),
            e
        );
    }
}

fn copy_content_assets(content_dir: &Path, output_dir: &Path) -> Result<()> {
    if !content_dir.exists() {
        return Ok(());
    }
    for entry in walkdir::WalkDir::new(content_dir) {
        let entry = entry?;
        let path = entry.path();

        if !path.is_file() {
            continue;
        }

        // Skip .typ files, TOML configs
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if ext == "typ" || name.starts_with('_') {
            continue;
        }

        let relative = path.strip_prefix(content_dir)?;
        let dest = output_dir.join(relative);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(path, dest)?;
    }
    Ok(())
}

fn generate_og_images(
    graph: &ContentGraph,
    themes_dir: &Path,
    project_dir: &Path,
    output_dir: &Path,
    cache: &mut BuildCache,
) -> Result<()> {
    let config = graph.config();

    // Extract theme colors from the active theme's style.css
    let theme_name = config.default_theme.as_deref().unwrap_or(sakka_db::theme_assignments::BUILTIN_THEME);
    let style_path = themes_dir.join(theme_name).join("static").join("style.css");
    let style_css = std::fs::read_to_string(&style_path).unwrap_or_default();
    let colors = og::extract_theme_colors(&style_css);

    // Load site icon if configured
    let media_dir = project_dir.join("media");
    let icon_data = config.icon.as_ref().and_then(|name| {
        std::fs::read(media_dir.join(name)).ok()
    });
    let icon_ref = icon_data.as_deref();

    // Global inputs that affect all OG images
    let colors_hash_input = format!(
        "{}\0{}\0{}\0{}",
        colors.bg, colors.fg, colors.accent,
        config.icon.as_deref().unwrap_or(""),
    );

    // Collect post data for parallel generation
    struct PostOgData {
        title: String,
        summary: String,
        space_type_prefix: String,
        space_slug: String,
        space_name: String,
        category_slug: String,
        category_name: String,
        slug: String,
        date: String,
        tags: Vec<String>,
        cover_bytes: Option<Arc<Vec<u8>>>,
        og_hash: u64,
    }

    let site_title = &config.title;
    // Cache cover image reads: multiple posts can share the same cover file
    let mut cover_cache: HashMap<String, Arc<Vec<u8>>> = HashMap::new();
    let posts: Vec<PostOgData> = graph
        .all_content()
        .into_iter()
        .map(|(cid, _, _)| {
            let data = graph.content(cid);
            let (cat_id, cat) = graph.parent_category(cid);
            let (_, space) = graph.parent_space_of_category(cat_id);

            // Hash all inputs that affect this post's OG image
            let tags_joined = data.frontmatter.tags.join(",");
            let cover_debug = format!("{:?}", data.frontmatter.cover);
            let og_hash = multi_hash(&[
                &data.frontmatter.title,
                data.frontmatter.summary.as_deref().unwrap_or(""),
                &space.config.name,
                &cat.config.name,
                &data.frontmatter.date,
                &tags_joined,
                &cover_debug,
                &colors_hash_input,
                site_title,
            ]);

            let cover_bytes = data.frontmatter.cover.as_ref().map(|name| Arc::clone(cover_cache.entry(name.clone()).or_insert_with(|| {
                    Arc::new(std::fs::read(media_dir.join(name)).unwrap_or_default())
                }))).filter(|b| !b.is_empty());

            PostOgData {
                title: data.frontmatter.title.clone(),
                summary: data.frontmatter.summary.clone().unwrap_or_default(),
                space_type_prefix: type_prefix(&space.config.space_type).to_string(),
                space_slug: space.slug.clone(),
                space_name: space.config.name.clone(),
                category_slug: cat.slug.clone(),
                category_name: cat.config.name.clone(),
                slug: data.slug.clone(),
                date: data.frontmatter.date.clone(),
                tags: data.frontmatter.tags.clone(),
                cover_bytes,
                og_hash,
            }
        })
        .collect();

    // Partition into cache hits (skip) and misses (generate)
    let mut to_generate: Vec<&PostOgData> = Vec::new();
    let mut skipped = 0usize;

    for post in &posts {
        let cache_key = format!(
            "{}/{}/{}/{}",
            post.space_type_prefix, post.space_slug, post.category_slug, post.slug,
        );
        let out_file = output_dir
            .join(&post.space_type_prefix)
            .join(&post.space_slug)
            .join(&post.category_slug)
            .join(&post.slug)
            .join("og-image.png");

        if cache.og_hashes.get(&cache_key) == Some(&post.og_hash) && out_file.exists() {
            skipped += 1;
        } else {
            to_generate.push(post);
        }
    }

    if !to_generate.is_empty() || skipped > 0 {
        println!(
            "  {} to generate, {} cached",
            to_generate.len() + 1, // +1 for site card
            skipped,
        );
    }

    let results: Vec<_> = to_generate
        .par_iter()
        .map(|post| {
            let params = og::OgParams {
                site_title,
                title: &post.title,
                summary: &post.summary,
                space_name: &post.space_name,
                category_name: &post.category_name,
                date: &post.date,
                tags: &post.tags,
                colors: &colors,
                icon_png: icon_ref,
                cover_bytes: post.cover_bytes.as_ref().map(|b| b.as_slice()),
            };
            let png = og::generate_og_image(&params);
            let cache_key = format!(
                "{}/{}/{}/{}",
                post.space_type_prefix, post.space_slug, post.category_slug, post.slug,
            );
            let out_path = output_dir
                .join(&post.space_type_prefix)
                .join(&post.space_slug)
                .join(&post.category_slug)
                .join(&post.slug);
            (cache_key, post.og_hash, out_path, png)
        })
        .collect();

    for (cache_key, og_hash, post_dir, png_result) in results {
        match png_result {
            Ok(png) => {
                std::fs::create_dir_all(&post_dir)?;
                std::fs::write(post_dir.join("og-image.png"), png)?;
                cache.og_hashes.insert(cache_key, og_hash);
            }
            Err(e) => {
                eprintln!("  Warning: og:image generation failed: {}", e);
            }
        }
    }

    // ── Per-space identity cards ───────────────────────────────────────────
    // One og:card per space — colors come from the space's effective theme
    // (cached per theme slug); cover (if any) composites under the title-card.
    let mut space_theme_colors: HashMap<String, og::ThemeColors> = HashMap::new();
    let mut spaces_generated = 0usize;
    for (_space_id, space) in graph.spaces() {
        let theme_name = space.config.theme.as_deref().unwrap_or_else(|| {
            config.default_theme.as_deref().unwrap_or(sakka_db::theme_assignments::BUILTIN_THEME)
        });
        // Normalize the "default"/"" sentinels to the built-in theme so we never
        // build a bogus themes/""/style.css path (→ wrong-color fallback).
        let theme_name = if theme_name.is_empty() || theme_name == "default" {
            sakka_db::theme_assignments::BUILTIN_THEME
        } else {
            theme_name
        };
        let colors_for_space = space_theme_colors
            .entry(theme_name.to_string())
            .or_insert_with(|| {
                let p = themes_dir.join(theme_name).join("static").join("style.css");
                og::extract_theme_colors(&std::fs::read_to_string(&p).unwrap_or_default())
            });

        let prefix = type_prefix(&space.config.space_type);
        let cover_bytes = space.config.cover.as_ref().map(|name| {
            Arc::clone(cover_cache.entry(name.clone()).or_insert_with(|| {
                Arc::new(std::fs::read(media_dir.join(name)).unwrap_or_default())
            }))
        }).filter(|b| !b.is_empty());

        let cover_debug = format!("{:?}", space.config.cover);
        let og_hash = multi_hash(&[
            space.config.name.as_str(),
            space.config.description.as_deref().unwrap_or(""),
            &cover_debug,
            &colors_for_space.bg,
            &colors_for_space.fg,
            &colors_for_space.accent,
            // The icon is composited into the card, so it must invalidate the
            // hash too — mirrors the per-post loop (which folds it into
            // colors_hash_input). Without this, changing the site icon would
            // serve stale per-space cards.
            config.icon.as_deref().unwrap_or(""),
            site_title,
        ]);
        let cache_key = format!("{}/{}", prefix, space.slug);
        let out_dir = output_dir.join(prefix).join(&space.slug);
        let out_file = out_dir.join("og-image.png");
        if cache.og_hashes.get(&cache_key) == Some(&og_hash) && out_file.exists() {
            continue;
        }

        let params = og::OgParams {
            site_title,
            title: &space.config.name,
            summary: space.config.description.as_deref().unwrap_or(""),
            space_name: "",
            category_name: "",
            date: "",
            tags: &[],
            colors: colors_for_space,
            icon_png: icon_ref,
            cover_bytes: cover_bytes.as_ref().map(|b| b.as_slice()),
        };
        match og::generate_og_image(&params) {
            Ok(png) => {
                std::fs::create_dir_all(&out_dir)?;
                std::fs::write(&out_file, png)?;
                cache.og_hashes.insert(cache_key, og_hash);
                spaces_generated += 1;
            }
            Err(e) => eprintln!("  Warning: space og:image failed for {}: {}", space.slug, e),
        }
    }

    // Site-level default card (always regenerated — cheap, no cover image)
    let site_desc = config.description.as_deref().unwrap_or("");
    match og::generate_site_card(site_title, site_desc, &colors, icon_ref) {
        Ok(png) => {
            std::fs::write(output_dir.join("og-image.png"), png)?;
        }
        Err(e) => {
            eprintln!("  Warning: site og:image generation failed: {}", e);
        }
    }

    let generated = (posts.len() + 1).saturating_sub(skipped) + spaces_generated;
    println!("  Generated {} social card{}", generated, if generated == 1 { "" } else { "s" });

    Ok(())
}

fn run_hooks(hooks: &[String], label: &str, project_dir: &Path) -> Result<()> {
    for cmd in hooks {
        println!("  [{}] {}", label, cmd);
        let status = if cfg!(windows) {
            std::process::Command::new("cmd")
                .args(["/C", cmd])
                .current_dir(project_dir)
                .status()
        } else {
            std::process::Command::new("sh")
                .args(["-c", cmd])
                .current_dir(project_dir)
                .status()
        };
        let status = status
            .with_context(|| format!("{} hook failed to start: {}", label, cmd))?;
        if !status.success() {
            anyhow::bail!("{} hook exited with {}: {}", label, status, cmd);
        }
    }
    Ok(())
}

/// Build the reader-facing search index as a JSON array.
///
/// Only public posts are included (visibility == "public", not draft).
/// The index is written to `output/search-index.json` and fetched
/// lazily by `search.js` when the visitor first opens the search modal.
fn generate_search_index(graph: &ContentGraph) -> String {
    let base_url = &graph.config().base_url;
    let mut entries: Vec<serde_json::Value> = Vec::new();

    for (space_id, space_data) in graph.spaces() {
        if !space_data.config.is_public() {
            continue;
        }
        let space_type = &space_data.config.space_type;
        for (cat_id, cat_data) in graph.categories_of(space_id) {
            for (content_id, content_data) in graph.contents_of(cat_id) {
                let fm = &content_data.frontmatter;
                if fm.visibility != "public" {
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
fn resolve_wikilinks_in_html(html: &str, graph: &ContentGraph) -> String {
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
            && let Some(tag_close) = rest.find('>') {
                let remaining_attrs = &rest[..tag_close]; // attrs between `"` and `>`
                let after_gt = &rest[tag_close + 1..];
                let slug_end_tag = format!("{}</a>", slug);
                if after_gt.starts_with(slug_end_tag.as_str()) {
                    // Emit any remaining attrs, then replace slug text with title
                    out.push_str(remaining_attrs);
                    out.push('>');
                    out.push_str(title);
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
fn extract_wikilink_targets(html: &str, graph: &ContentGraph) -> Vec<ContentId> {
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
fn attr_span(attrs: &str, name: &str) -> Option<(usize, usize, String)> {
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
/// already encoded. `manifest` maps a media filename to whether an AV1 variant
/// exists; a normalized MP4 always exists for any entry (a *done* video job
/// guarantees every listed variant was produced and uploaded). Videos with no
/// completed job — and external/absolute URLs — are left untouched, so they keep
/// serving the original upload until an encode lands.
fn rewrite_video_variants(
    html: &str,
    media_base: &str,
    manifest: &std::collections::HashMap<String, bool>,
) -> String {
    use sakka_media::convert::video::video_variant_path;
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

        let replacement = match attr_span(attrs, "src") {
            Some((s, e, src))
                if src.starts_with(&prefix) && manifest.contains_key(&src[prefix.len()..]) =>
            {
                let file = &src[prefix.len()..];
                let av1 = manifest[file];
                // Drop the src attribute (and one leading space) from the tag.
                let lead = if s > 0 && attrs.as_bytes()[s - 1] == b' ' { s - 1 } else { s };
                let kept = format!("{}{}", &attrs[..lead], &attrs[e..]);
                let mut sources = String::new();
                if av1 {
                    sources.push_str(&format!(
                        "<source src=\"{prefix}{}\" type='video/mp4; codecs=\"av01.0.08M.08\"'>",
                        video_variant_path(file, "av1"),
                    ));
                }
                sources.push_str(&format!(
                    "<source src=\"{prefix}{}\" type=\"video/mp4\">",
                    video_variant_path(file, "mp4"),
                ));
                format!("<video{kept}>{sources}</video>")
            }
            _ => original.to_string(),
        };
        out.push_str(&replacement);
        rest = &tag_region[elem_end..];
    }
    out.push_str(rest);
    out
}

/// Rewrite space-card cover videos (`card.html` emits `<video src="/media/…">`)
/// to prefer the AV1 / normalized-MP4 variants baitai produced — the page-level
/// counterpart of the content-body pass. Cards always use `/media/` (not a
/// per-space CDN), and already-rewritten content videos (no `src` on `<video>`)
/// are skipped, so this is safe to run over the whole finalized page. A no-op
/// (borrow, no alloc) when the manifest is empty (CLI/watcher builds).
fn finalize_card_videos<'a>(
    html: &'a str,
    manifest: &std::collections::HashMap<String, bool>,
) -> std::borrow::Cow<'a, str> {
    if manifest.is_empty() {
        std::borrow::Cow::Borrowed(html)
    } else {
        std::borrow::Cow::Owned(rewrite_video_variants(html, "/media", manifest))
    }
}

/// Async version: loads DB overrides, runs the full build on the blocking
/// thread pool, then appends component CSS vars to the output style.css.
pub async fn build_async(
    project_dir: PathBuf,
    output_dir: PathBuf,
    include_drafts: bool,
    pool: sakka_db::Pool,
) -> Result<BuildReport> {
    let minify = true;
    let mut overrides = sakka_db::settings::get_site_overrides(&pool).await?;
    let active_theme = sakka_db::theme_assignments::get_default(&pool)
        .await
        .unwrap_or_else(|_| "vanilla-base".to_string());
    let spoiler_labels_json = build_spoiler_labels_json(&pool, &active_theme).await;
    // Home sections are instance data (settings), not theme data.
    let home_sections = sakka_db::settings::home_sections(&pool).await;
    // Read canary secret + policy to decide whether to inject canary tokens
    let policy_str = sakka_db::settings::crawler_policy(&pool).await;
    let policy = sakka_security::crawlers::CrawlerPolicy::from_str_lossy(&policy_str);
    let flags = if policy == sakka_security::crawlers::CrawlerPolicy::Custom {
        let settings = sakka_db::settings::crawler_custom_flags(&pool).await;
        sakka_security::crawlers::CrawlerFlags::from_db_settings(&settings)
    } else {
        sakka_security::crawlers::CrawlerFlags::from_policy(policy)
    };
    let canary = if sakka_security::crawlers::canary_active(&flags) {
        Some(sakka_db::settings::canary_secret(&pool).await)
    } else {
        None
    };
    // Custom nav links — instance data (settings), not theme data.
    if let Ok(Some(json)) = sakka_db::settings::get(&pool, sakka_db::settings::NAV_LINKS).await {
        if !json.is_empty() && json != "[]" {
            if let Ok(links) = serde_json::from_str::<Vec<sakka_content::config::NavLink>>(&json) {
                overrides.nav_links = Some(links);
            }
        }
    }

    // Standalone pages
    let standalone_pages: Vec<PageData> = {
        let rows = sakka_db::pages::list_full(&pool).await.unwrap_or_default();
        rows.into_iter().map(|r| PageData {
            slug: r.slug,
            title: r.title,
            mode: r.mode,
            body: r.body,
            layout: r.layout,
            in_nav: r.in_nav,
        }).collect()
    };

    // Resolve each on-disk theme's structural-variant values (manifest defaults
    // ⊕ its `"structure"` default-scope override) so per-scope structure
    // overrides reach the rendered site as `<body data-<key>="<value>">`.
    let structure_by_theme = resolve_structure_by_theme(&project_dir, &pool).await;

    let themes_dir = project_dir.join("themes");
    // Computed once here so a dangling space assignment (below) falls back
    // onto the exact theme the build will actually use as its anchor.
    let default_theme = resolve_default_theme(&project_dir, &overrides)?;

    // Theme assignments that turned out to be dangling (a scope's assigned
    // slug has no directory under themes/) — collected during preload below,
    // merged into the returned BuildReport alongside any theme
    // `TemplateEngine::load_lenient` itself excludes during `build()`.
    let mut dangling_notices: Vec<ThemeExclusion> = Vec::new();

    // Pre-load space/category metadata from DB for the content graph
    let preloaded = {
        use sakka_content::content::graph::PreloadedConfig;
        use sakka_content::content::space::SpaceConfig;
        use sakka_content::content::category::CategoryConfig;

        let space_rows = sakka_db::spaces::list(&pool).await.unwrap_or_default();
        let mut spaces = std::collections::HashMap::new();
        let mut categories = std::collections::HashMap::new();
        // theme -> its cards `image_style` (the theme-default card style),
        // cached so N spaces on one theme cost one config lookup.
        let mut card_default_by_theme: std::collections::HashMap<String, Option<String>> =
            std::collections::HashMap::new();

        for sr in &space_rows {
            let sections = sr.sections_json.as_deref()
                .and_then(|json| serde_json::from_str(json).ok());
            // Resolve cover focal point from linked remix.
            let cover_focal = if let Some(rid) = sr.cover_remix_id {
                sakka_db::media_remixes::get(&pool, rid).await.ok().flatten()
                    .and_then(|r| {
                        let t: serde_json::Value = serde_json::from_str(&r.transforms).ok()?;
                        t.get("focal")?.as_str().map(|s| s.to_string())
                    })
            } else {
                None
            };

            // Resolve theme from theme_assignments (single source of truth),
            // falling back to the site default when the assignment is
            // dangling — see `resolve_space_theme`'s own doc comment.
            let scope = format!("space.{}", sr.slug);
            let (space_theme, theme_card_default, notice) =
                resolve_space_theme(&pool, &themes_dir, &scope, &default_theme, &mut card_default_by_theme).await;
            if let Some(notice) = notice {
                dangling_notices.push(notice);
            }

            spaces.insert(sr.slug.clone(), SpaceConfig {
                name: sr.name.clone(),
                description: sr.description.clone(),
                theme: space_theme,
                space_type: sr.space_type.clone(),
                layout: sr.layout.clone(),
                sections,
                cover: sr.cover.clone(),
                cover_focal,
                cover_video: sr.cover_video.clone(),
                theme_card_default,
                card_label: sr.card_label.clone(),
                accent_color: sr.accent_color.clone(),
                card_source: sr.card_source.clone(),
                card_animation: sr.card_animation.clone(),
                visibility: sr.visibility.clone(),
                default_visibility: sr.default_visibility.clone(),
                default_license: sr.default_license.clone(),
                backend_name: sr.backend_name.clone(),
            });

            let cat_rows = sakka_db::categories::list(&pool, &sr.slug).await.unwrap_or_default();
            for cr in cat_rows {
                categories.insert((sr.slug.clone(), cr.slug.clone()), CategoryConfig {
                    name: cr.name,
                    description: cr.description,
                    icon: cr.icon,
                    color: cr.color,
                });
            }
        }

        PreloadedConfig { spaces, categories, structure_by_theme }
    };

    // Which videos have baitai-encoded variants (filename -> av1 exists). Read
    // from completed video jobs so the build can prefer AV1 / normalized MP4.
    let video_variants = sakka_db::baitai_jobs::video_variant_manifest(&pool)
        .await
        .unwrap_or_default();

    // Run the build on a dedicated thread (not tokio's blocking pool) so
    // preview compilations and other spawn_blocking tasks aren't starved.
    let proj_for_build = project_dir.clone();
    let out = output_dir.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("sakka-build".into())
        .spawn(move || {
            let result = build(&proj_for_build, &out, include_drafts, &overrides, &spoiler_labels_json, &home_sections, &standalone_pages, canary.as_deref(), minify, Some(&preloaded), &video_variants);
            let _ = tx.send(result);
        })
        .map_err(|e| anyhow::anyhow!("Failed to spawn build thread: {e}"))?;
    let mut report = rx.await.map_err(|_| anyhow::anyhow!("Build thread panicked"))??;
    // Dangling-assignment notices, discovered during preload above, come
    // first — chronologically earlier than any exclusion `build()`'s own
    // `load_lenient` pass finds while actually loading templates.
    report.theme_exclusions.splice(0..0, dangling_notices);

    // Append component CSS vars to output/static/style.css so they override
    // any hardcoded vars without requiring a template change.
    append_component_vars(&output_dir, &themes_dir, &pool).await?;

    // Resolve custom code snippets (CSS + JS) from DB.
    let config = sakka_content::config::SiteConfig::load(&project_dir)?;
    let (css_block, js_block) = resolve_custom_snippets(&pool, config.security.allow_custom_js).await?;
    if !css_block.is_empty() {
        append_custom_css(&output_dir, &css_block).await?;
    }
    write_custom_js(&output_dir, &js_block).await?;
    // Component + custom CSS/JS are appended after the build's precompression
    // pass, so their precompressed variants would otherwise be served stale.
    refresh_appended_static_variants(&output_dir).await?;

    // Inject per-scope background effect config into all HTML pages
    inject_bg_effect(&output_dir, &pool, &themes_dir).await?;

    // Inject per-scope decoration layer config into all HTML pages
    inject_deco_layers(&output_dir, &pool, &themes_dir).await?;

    // Inject analytics script into all HTML pages (only if feature enabled)
    #[cfg(feature = "analytics")]
    inject_analytics(&project_dir, &output_dir)?;

    Ok(report)
}

/// Serializes site rebuilds so concurrent API mutations don't race.
///
/// Multiple callers can request a rebuild simultaneously. Only one rebuild
/// runs at a time. If requests arrive while a rebuild is in progress, they
/// are coalesced — a single follow-up rebuild satisfies all waiters.
///
/// Two calling patterns:
/// - `build()` — enqueue and wait for result (used by `/api/build`)
/// - `build_background()` — enqueue without waiting (used by post mutations)
pub struct BuildQueue {
    project_dir: PathBuf,
    output_dir: PathBuf,
    pool: sakka_db::Pool,
    /// Mutex ensures only one rebuild runs at a time.
    lock: Mutex<()>,
    /// Monotonic counter: incremented each time a rebuild completes.
    /// Callers snapshot the value before requesting, then wait until
    /// it advances — meaning a rebuild ran after their request.
    generation: watch::Sender<u64>,
    /// The most recent successful build's report (theme exclusions, etc.).
    /// A caller whose request gets coalesced into a concurrent build (see
    /// `build()` below) never runs `build_async` itself, so it has no report
    /// of its own — it's handed this one, which reflects the build that
    /// actually just ran and incorporated its request.
    last_report: Mutex<BuildReport>,
}

impl BuildQueue {
    pub fn new(project_dir: PathBuf, output_dir: PathBuf, pool: sakka_db::Pool) -> Arc<Self> {
        let (generation, _) = watch::channel(0u64);
        Arc::new(Self {
            project_dir,
            output_dir,
            pool,
            lock: Mutex::new(()),
            generation,
            last_report: Mutex::new(BuildReport::default()),
        })
    }

    /// Request a rebuild and wait for it to complete. Returns the build
    /// result. If a rebuild is already running, waits for it to finish, then
    /// runs one more (the state may have changed while the previous build ran).
    pub async fn build(&self) -> Result<BuildReport> {
        // Snapshot current generation before acquiring the lock.
        let before = *self.generation.borrow();

        // Acquire the lock — only one rebuild at a time.
        let _guard = self.lock.lock().await;

        // If generation advanced while we waited, a rebuild already ran
        // that incorporated our changes (it started after our request) —
        // hand back that build's own report rather than a synthesized one.
        if *self.generation.borrow() > before {
            return Ok(self.last_report.lock().await.clone());
        }

        let result = build_async(
            self.project_dir.clone(),
            self.output_dir.clone(),
            false,
            self.pool.clone(),
        ).await;

        if let Ok(report) = &result {
            *self.last_report.lock().await = report.clone();
        }

        // Advance generation to unblock other waiters — even on failure, so
        // waiters don't retry the same broken state forever.
        let next = *self.generation.borrow() + 1;
        let _ = self.generation.send(next);

        result
    }

    /// Request a rebuild without waiting for it to complete.
    /// Errors are logged, not propagated — the caller's data operation
    /// already succeeded.
    pub fn build_background(self: &Arc<Self>) {
        let this = Arc::clone(self);
        tokio::spawn(async move {
            if let Err(e) = this.build().await {
                tracing::error!("Background rebuild failed: {e}");
            }
        });
    }
}

/// Read `[analytics]` from sakka.toml and inject the script into all HTML files.
#[cfg(feature = "analytics")]
fn inject_analytics(project_dir: &Path, output_dir: &Path) -> Result<()> {
    // Read the raw TOML to extract the [analytics] section
    let toml_path = project_dir.join("sakka.toml");
    let toml_str = std::fs::read_to_string(&toml_path)?;

    #[derive(serde::Deserialize)]
    struct Partial {
        analytics: Option<sakka_analytics::AnalyticsConfig>,
    }
    let parsed: Partial = toml::from_str(&toml_str)
        .unwrap_or(Partial { analytics: None });

    let Some(config) = parsed.analytics else { return Ok(()) };
    let snippet = config.snippet();
    if snippet.is_empty() { return Ok(()) }

    // Walk all .html files in output and inject
    for entry in walkdir::WalkDir::new(output_dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "html"))
    {
        let path = entry.path();
        let html = std::fs::read_to_string(path)?;
        if html.contains("</head>") {
            let injected = html.replacen("</head>", &format!("{snippet}\n</head>"), 1);
            std::fs::write(path, injected)?;
        }
    }

    Ok(())
}

/// Resolve per-scope background configs (theme-aware) and inject into all HTML
/// pages. Each scope resolves against the theme assigned to it. The client JS
/// dispatches off `<body data-scope>` at runtime.
async fn inject_bg_effect(
    output_dir: &Path,
    pool: &sakka_db::Pool,
    themes_dir: &Path,
) -> Result<()> {
    use crate::api::themes::appearance::{resolve_scope_map, BACKGROUND_KEY};

    let map: serde_json::Map<String, serde_json::Value> =
        resolve_scope_map(pool, themes_dir, BACKGROUND_KEY).await?;
    if map.is_empty() {
        return Ok(());
    }

    let js_content = format!(
        "window.__sakka_bg_scopes={};",
        serde_json::to_string(&serde_json::Value::Object(map)).unwrap_or_default(),
    );

    // Write one combined config file (CSP-safe external script)
    let static_dir = output_dir.join("static");
    tokio::fs::create_dir_all(&static_dir).await?;
    tokio::fs::write(static_dir.join("bg-config.js"), &js_content).await?;

    // Inject into every HTML file in the output tree
    let script_tag = r#"<script src="/static/bg-config.js"></script>"#;
    inject_script_into_all_html(output_dir, script_tag, "bg-config.js").await
}

/// Recursively inject a `<script>` tag before `</body>` in every `.html` file
/// under `dir` (skipping `static/` and dotdirs). Idempotent per `marker`: a
/// page already containing `marker` is left untouched, so repeated builds and
/// the back-to-back background/decoration passes never duplicate a tag. After
/// rewriting a page, its stale precompressed variants are refreshed so
/// `ServeDir` does not keep serving the pre-injection HTML to compressed clients.
async fn inject_script_into_all_html(dir: &Path, script_tag: &str, marker: &str) -> Result<()> {
    let mut rewritten: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let mut entries = tokio::fs::read_dir(&current).await?;
        while let Some(entry) = entries.next_entry().await? {
            let path = entry.path();
            if path.is_dir() {
                // Skip dotfiles and static directory
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if !name.starts_with('.') && name != "static" {
                    stack.push(path);
                }
            } else if path.extension().and_then(|e| e.to_str()) == Some("html") {
                let html = tokio::fs::read_to_string(&path).await?;
                if html.contains("</body>") && !html.contains(marker) {
                    let injected = html.replace("</body>", &format!("{script_tag}\n</body>"));
                    tokio::fs::write(&path, &injected).await?;
                    rewritten.push((path, injected.into_bytes()));
                }
            }
        }
    }

    // Regenerate stale precompressed variants off the async executor
    // (Brotli/Gzip encoding is CPU-bound).
    if !rewritten.is_empty() {
        tokio::task::spawn_blocking(move || {
            for (path, bytes) in &rewritten {
                refresh_precompressed_variants(path, bytes);
            }
        })
        .await
        .map_err(|e| anyhow::anyhow!("precompress refresh task failed: {e}"))?;
    }

    Ok(())
}

/// Resolve per-scope decoration layer configs (theme-aware) and inject into all
/// HTML pages. The client JS dispatches off `<body data-scope>` at runtime.
/// `window.__sakka_deco_layers` is now a scope-keyed object (`{ scope: [layers…] }`)
/// rather than a flat array.
async fn inject_deco_layers(
    output_dir: &Path,
    pool: &sakka_db::Pool,
    themes_dir: &Path,
) -> Result<()> {
    use crate::api::themes::appearance::{resolve_scope_map, DECORATION_KEY};

    let map: serde_json::Map<String, serde_json::Value> =
        resolve_scope_map(pool, themes_dir, DECORATION_KEY).await?;
    if map.is_empty() {
        return Ok(());
    }

    let js_content = format!(
        "window.__sakka_deco_layers={};",
        serde_json::to_string(&serde_json::Value::Object(map)).unwrap_or_default(),
    );

    // Write to external JS file (avoids CSP inline-script violations)
    let static_dir = output_dir.join("static");
    tokio::fs::create_dir_all(&static_dir).await?;
    tokio::fs::write(static_dir.join("deco-config.js"), &js_content).await?;

    let script_tag = r#"<script src="/static/deco-config.js"></script>"#;
    inject_script_into_all_html(output_dir, script_tag, "deco-config.js").await
}

/// Build the spoiler labels JSON from DB settings.
///
/// Priority: custom translations (reveal_translations) > single reveal_label
/// wrapped in {"en": label} > default translations.
async fn build_spoiler_labels_json(pool: &sakka_db::Pool, theme: &str) -> String {
    let spoiler = sakka_db::theme_configs::get(pool, theme, "component", "spoiler")
        .await
        .ok()
        .flatten()
        .unwrap_or_default();

    if let Some(json) = spoiler.get("reveal_translations").and_then(|v| v.as_str())
        && !json.is_empty() && json != "{}" {
            return json.to_string();
        }

    if let Some(label) = spoiler.get("reveal_label").and_then(|v| v.as_str())
        && !label.is_empty() {
            return serde_json::json!({"en": label}).to_string();
        }

    default_spoiler_labels_json()
}

/// Resolve every on-disk theme's structural-variant values for the build.
///
/// For each theme directory under `<project_dir>/themes`, the resolved values
/// are the manifest's [`structure_defaults`](sakka_content::render::manifest::ThemeManifest::structure_defaults)
/// (each variant's default, absent → `"on"`) overlaid with that theme's
/// `"structure"` override stored at the `"default"` scope in `theme_configs`.
/// This mirrors the per-scope resolution the structure endpoint serves to the
/// editor, baked here so the rendered site reflects the same overrides.
///
/// A theme with no declared structure and no override contributes nothing (an
/// empty map → no `<body>` attributes); a missing or malformed manifest /
/// override degrades to the defaults rather than aborting the build.
pub(crate) async fn resolve_structure_by_theme(
    project_dir: &Path,
    pool: &sakka_db::Pool,
) -> HashMap<String, std::collections::BTreeMap<String, String>> {
    use sakka_content::render::manifest::ThemeManifest;

    let themes_dir = project_dir.join("themes");
    let theme_names: Vec<String> = std::fs::read_dir(&themes_dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();

    let mut out = HashMap::new();
    for theme in theme_names {
        // A missing / malformed manifest → no editable surface → no structure.
        let manifest = match ThemeManifest::load(&themes_dir.join(&theme)) {
            Ok(Some(m)) => m,
            _ => continue,
        };
        let mut values = manifest.structure_defaults();

        // Overlay the site-wide ("default" scope) override; absent / malformed
        // → keep the manifest defaults.
        if let Ok(Some(v)) =
            sakka_db::theme_configs::get(pool, &theme, "default", "structure").await
            && let Ok(delta) =
                serde_json::from_value::<std::collections::BTreeMap<String, String>>(v)
        {
            for (k, val) in delta {
                values.insert(k, val);
            }
        }

        if !values.is_empty() {
            out.insert(theme, values);
        }
    }
    out
}

/// Layer a theme's manifest component defaults UNDER its DB config: DB keys
/// win; manifest fills the gaps. The hardcoded defaults inside
/// `generate_component_css` remain the final fallback. (Manifest values are
/// not validated here — a bogus enum value falls into the CSS generator's
/// `_ =>` arms and only affects the authoring theme itself.)
fn merge_component_cfg(
    db: &serde_json::Value,
    manifest: Option<&std::collections::BTreeMap<String, String>>,
) -> serde_json::Value {
    let mut obj = serde_json::Map::new();
    if let Some(m) = manifest {
        for (k, v) in m {
            obj.insert(k.clone(), serde_json::Value::String(v.clone()));
        }
    }
    if let serde_json::Value::Object(dbm) = db {
        for (k, v) in dbm {
            obj.insert(k.clone(), v.clone());
        }
    }
    serde_json::Value::Object(obj)
}

/// Read component config from DB and append CSS custom properties to the
/// built static/style.css. Idempotent — safe to call on every build.
/// `themes_dir` is the project themes directory (manifests provide each
/// theme's layout posture defaults).
pub async fn append_component_vars_pub(output_dir: &Path, themes_dir: &Path, pool: &sakka_db::Pool) -> Result<()> {
    append_component_vars(output_dir, themes_dir, pool).await
}

async fn append_component_vars(output_dir: &Path, themes_dir: &Path, pool: &sakka_db::Pool) -> Result<()> {
    use sakka_db::settings as s;
    use crate::api::components::pattern_to_css;

    // Helper: extract string field from JSON blob or use code default
    let v = |cfg: &serde_json::Value, key: &str, default: &str| -> String {
        cfg.get(key)
            .and_then(|v| v.as_str())
            .unwrap_or(default)
            .to_string()
    };

    // ── Layout cascade ────────────────────────────────────────────────
    // One shared instance-override snapshot; each theme below resolves its
    // own posture (instance override → its manifest [layout] → builtin), so
    // no theme inherits another theme's look by accident.
    let layout_ov = s::layout_overrides(pool).await;

    // ── Per-theme component vars ─────────────────────────────────────
    // Collect all themes from assignments + the default.
    let default_theme = sakka_db::theme_assignments::get_default(pool).await
        .unwrap_or_else(|_| "vanilla-base".to_string());
    let all_assignments = sakka_db::theme_assignments::get_all(pool).await
        .unwrap_or_default();
    let mut themes: std::collections::BTreeSet<String> = all_assignments.into_iter()
        .map(|(_, t)| t).collect();
    themes.insert(default_theme.clone());

    // Generate CSS for each theme from its own component configs.
    let generate_component_css = |spoiler_cfg: &serde_json::Value,
                                   carousel_cfg: &serde_json::Value,
                                   compare_cfg: &serde_json::Value,
                                   cards_cfg: &serde_json::Value,
                                   shape_cfg: &serde_json::Value,
                                   buttons_cfg: &serde_json::Value| -> String {
        let blur    = v(spoiler_cfg, "blur_amount", "10");
        let bg      = v(spoiler_cfg, "placeholder_bg", "#111111");
        let fg      = v(spoiler_cfg, "placeholder_fg", "#ffffff");
        let pattern = v(spoiler_cfg, "placeholder_pattern", "none");
        let image   = v(spoiler_cfg, "placeholder_image", "");
        let placeholder_image = pattern_to_css(&pattern, &image);

        let cr_speed  = v(carousel_cfg, "transition_speed", "300");
        let cr_height = v(carousel_cfg, "max_height", "500");
        let cr_fit    = v(carousel_cfg, "object_fit", "contain");
        let cr_arrows = v(carousel_cfg, "show_arrows", "true");
        let cr_dots   = v(carousel_cfg, "show_dots", "true");

        let cm_color  = v(compare_cfg, "handle_color", "#ffffff");
        let cm_width  = v(compare_cfg, "handle_width", "3");
        let cm_labels = v(compare_cfg, "show_labels", "true");

        // Global shape (was cards.shape, now its own component)
        let shape_preset = v(shape_cfg, "preset", "soft");
        // Fall back: if shape component not configured, check old cards.shape for compat
        let shape_preset = if shape_preset == "soft" {
            let legacy = v(cards_cfg, "shape", "");
            if legacy.is_empty() { shape_preset } else { legacy }
        } else {
            shape_preset
        };

        let cd_depth   = v(cards_cfg, "depth", "subtle");
        let cd_borders = v(cards_cfg, "borders", "hairline");
        let cd_image   = v(cards_cfg, "image_style", "dominant");

        let btn_depth   = v(buttons_cfg, "depth", "subtle");
        let btn_borders = v(buttons_cfg, "borders", "hairline");

        let (card_radius, card_radius_sm, card_radius_lg) = match shape_preset.as_str() {
            "sharp"   => ("0", "0", "0"),
            "rounded" => ("0.75rem", "0.375rem", "1rem"),
            _         => ("0.5rem", "0.25rem", "0.75rem"),
        };
        let (card_shadow, card_shadow_lg) = match cd_depth.as_str() {
            "flat"     => ("none", "none"),
            "elevated" => ("0 2px 8px rgb(0 0 0 / 12%)", "0 8px 24px rgb(0 0 0 / 18%)"),
            _          => ("0 1px 3px rgb(0 0 0 / 8%)", "0 4px 12px rgb(0 0 0 / 12%)"),
        };
        let card_border = match cd_borders.as_str() {
            "none"    => "none",
            "visible" => "1px solid var(--border)",
            _         => "1px solid color-mix(in srgb, var(--border) 50%, transparent)",
        };

        let btn_shadow = match btn_depth.as_str() {
            "flat"   => "none",
            "raised" => "0 2px 4px rgb(0 0 0 / 12%)",
            _        => "0 1px 2px rgb(0 0 0 / 8%)", // subtle
        };
        let btn_border = match btn_borders.as_str() {
            "none"    => "none",
            "visible" => "1px solid var(--border)",
            _         => "1px solid color-mix(in srgb, var(--border) 50%, transparent)",
        };

        let mut css = format!(
            "\n/* component vars — auto-generated */\n\
             :root {{\n\
             \t--spoiler-blur: {blur}px;\n\
             \t--spoiler-placeholder-bg: {bg};\n\
             \t--spoiler-placeholder-fg: {fg};\n\
             \t--spoiler-placeholder-image: {placeholder_image};\n\
             \t--carousel-transition: {cr_speed}ms;\n\
             \t--carousel-max-height: {cr_height}px;\n\
             \t--carousel-object-fit: {cr_fit};\n\
             \t--compare-handle-color: {cm_color};\n\
             \t--compare-handle-width: {cm_width}px;\n\
             \t--radius: {card_radius};\n\
             \t--radius-sm: {card_radius_sm};\n\
             \t--radius-lg: {card_radius_lg};\n\
             \t--shadow: {card_shadow};\n\
             \t--shadow-lg: {card_shadow_lg};\n\
             \t--card-border: {card_border};\n\
             \t--card-image-style: {cd_image};\n\
             \t--btn-shadow: {btn_shadow};\n\
             \t--btn-border: {btn_border};\n\
             }}\n"
        );
        if cr_arrows == "false" {
            css.push_str(".carousel-prev, .carousel-next { display: none !important; }\n");
        }
        if cr_dots == "false" {
            css.push_str(".carousel-dots { display: none !important; }\n");
        }
        if cm_labels == "false" {
            css.push_str(".compare-label { display: none !important; }\n");
        }
        css
    };

    use tokio::io::AsyncWriteExt;

    for theme in &themes {
        // The theme's manifest provides both its layout posture and its
        // component-chrome defaults (the middle leg of each cascade).
        let manifest = sakka_content::render::manifest::ThemeManifest::load(&themes_dir.join(theme))
            .ok().flatten();
        let mc = manifest.as_ref().map(|m| m.components.clone()).unwrap_or_default();

        let spoiler_cfg = merge_component_cfg(
            &sakka_db::theme_configs::get(pool, theme, "component", "spoiler").await?.unwrap_or_default(),
            mc.get("spoiler"));
        let carousel_cfg = merge_component_cfg(
            &sakka_db::theme_configs::get(pool, theme, "component", "carousel").await?.unwrap_or_default(),
            mc.get("carousel"));
        let compare_cfg = merge_component_cfg(
            &sakka_db::theme_configs::get(pool, theme, "component", "compare").await?.unwrap_or_default(),
            mc.get("compare"));
        let cards_cfg = merge_component_cfg(
            &sakka_db::theme_configs::get(pool, theme, "component", "cards").await?.unwrap_or_default(),
            mc.get("cards"));
        let shape_cfg = merge_component_cfg(
            &sakka_db::theme_configs::get(pool, theme, "component", "shape").await?.unwrap_or_default(),
            mc.get("shape"));
        let buttons_cfg = merge_component_cfg(
            &sakka_db::theme_configs::get(pool, theme, "component", "buttons").await?.unwrap_or_default(),
            mc.get("buttons"));

        let component_css = generate_component_css(&spoiler_cfg, &carousel_cfg, &compare_cfg, &cards_cfg, &shape_cfg, &buttons_cfg);

        // This theme's resolved layout posture.
        let manifest_layout = manifest.and_then(|m| m.layout);
        let (effective, _) = crate::layout_cascade::resolve_layout(&layout_ov, manifest_layout.as_ref());
        let theme_layout_css = crate::layout_cascade::layout_css(&effective);
        let full_css = format!("{theme_layout_css}{component_css}");

        if *theme == default_theme {
            // Default theme → /static/style.css
            let style_path = output_dir.join("static").join("style.css");
            if style_path.exists() {
                let mut file = tokio::fs::OpenOptions::new()
                    .append(true).open(&style_path).await?;
                file.write_all(full_css.as_bytes()).await?;
            }
        }
        // All themes (including default) → /static/themes/{name}/style.css
        let theme_style = output_dir.join("static").join("themes").join(theme).join("style.css");
        if theme_style.exists() {
            let mut file = tokio::fs::OpenOptions::new()
                .append(true).open(&theme_style).await?;
            file.write_all(full_css.as_bytes()).await?;
        }
    }

    Ok(())
}

/// Append user-supplied custom CSS to all output style.css files.
/// Called after component vars so custom CSS has highest specificity.
async fn append_custom_css(output_dir: &Path, custom_css: &str) -> Result<()> {
    use tokio::io::AsyncWriteExt;

    let block = format!("\n/* custom css */\n{}\n", custom_css);

    let style_path = output_dir.join("static").join("style.css");
    if style_path.exists() {
        let mut file = tokio::fs::OpenOptions::new()
            .append(true)
            .open(&style_path)
            .await?;
        file.write_all(block.as_bytes()).await?;
    }

    let themes_static = output_dir.join("static").join("themes");
    if themes_static.exists()
        && let Ok(entries) = std::fs::read_dir(&themes_static) {
            for entry in entries.flatten() {
                let theme_style = entry.path().join("style.css");
                if theme_style.exists() {
                    let mut file = tokio::fs::OpenOptions::new()
                        .append(true)
                        .open(&theme_style)
                        .await?;
                    file.write_all(block.as_bytes()).await?;
                }
            }
        }
    Ok(())
}

/// Parse the snippets JSON, filter enabled ones, sort, and separate CSS from JS.
/// Returns `(css_block, js_block)`. JS block is empty if `allow_js` is false.
async fn resolve_custom_snippets(pool: &sakka_db::Pool, allow_js: bool) -> Result<(String, String)> {
    let json = sakka_db::settings::custom_snippets_migrated(pool).await;
    let snippets: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap_or_default();

    let mut css_parts = Vec::new();
    let mut js_parts = Vec::new();

    // Sort by sort_order
    let mut sorted: Vec<&serde_json::Value> = snippets.iter().collect();
    sorted.sort_by_key(|s| s["sort_order"].as_i64().unwrap_or(0));

    for s in sorted {
        if s["enabled"].as_bool() != Some(true) { continue; }
        let code = s["code"].as_str().unwrap_or("");
        if code.is_empty() { continue; }
        let name = s["name"].as_str().unwrap_or("untitled");
        match s["type"].as_str() {
            Some("css") => css_parts.push(format!("/* snippet: {} */\n{}", name, code)),
            Some("js") if allow_js => js_parts.push(format!("// snippet: {}\n{}", name, code)),
            _ => {}
        }
    }

    Ok((css_parts.join("\n\n"), js_parts.join("\n\n")))
}

/// Write custom JS to output/static/custom.js.
async fn write_custom_js(output_dir: &Path, custom_js: &str) -> Result<()> {
    let js_path = output_dir.join("static").join("custom.js");
    tokio::fs::write(&js_path, custom_js).await?;
    Ok(())
}

/// Public entry point for watcher: resolve snippets and write CSS + JS.
pub async fn write_custom_snippets_pub(output_dir: &Path, pool: &sakka_db::Pool, project_dir: &Path) -> Result<()> {
    let config = sakka_content::config::SiteConfig::load(project_dir)?;
    let (css_block, js_block) = resolve_custom_snippets(pool, config.security.allow_custom_js).await?;
    if !css_block.is_empty() {
        append_custom_css(output_dir, &css_block).await?;
    }
    write_custom_js(output_dir, &js_block).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sakka_content::config::SiteConfig;
    use std::fs;

    /// Compile `#media(src)` to the real `<video>`/`<img>` HTML the builder sees.
    fn media_html(src: &str) -> String {
        let source = format!("#import \"sakka.typ\": media\n#media(\"{src}\")\n");
        compile_typst(&source, &[], "", "/media").unwrap()
    }

    #[test]
    fn video_variant_rewrite_prefers_av1_then_mp4() {
        let html = media_html("clip.mp4");
        let mut manifest = std::collections::HashMap::new();
        manifest.insert("clip.mp4".to_string(), true); // av1 was produced
        let out = rewrite_video_variants(&html, "/media", &manifest);
        assert!(
            out.contains("<source src=\"/media/.variants/clip.mp4.av1.mp4\" type='video/mp4; codecs=\"av01.0.08M.08\"'>"),
            "av1 source missing: {out}"
        );
        assert!(
            out.contains("<source src=\"/media/.variants/clip.mp4.mp4\" type=\"video/mp4\">"),
            "normalized mp4 source missing: {out}"
        );
        assert!(!out.contains("src=\"/media/clip.mp4\""), "original single src must be gone: {out}");
        assert!(out.contains("controls"), "other <video> attrs must be preserved: {out}");
        // AV1 must precede MP4 so the browser picks AV1 when it can.
        let av1_at = out.find("clip.mp4.av1.mp4").unwrap();
        let mp4_at = out.find(".variants/clip.mp4.mp4\"").unwrap();
        assert!(av1_at < mp4_at, "av1 <source> must come first: {out}");
    }

    #[test]
    fn video_variant_rewrite_mp4_only_when_no_av1() {
        let html = media_html("clip.mp4");
        let mut manifest = std::collections::HashMap::new();
        manifest.insert("clip.mp4".to_string(), false); // only the normalized MP4
        let out = rewrite_video_variants(&html, "/media", &manifest);
        assert!(!out.contains("av01"), "no av1 source expected: {out}");
        assert!(
            out.contains("<source src=\"/media/.variants/clip.mp4.mp4\" type=\"video/mp4\">"),
            "normalized mp4 source missing: {out}"
        );
        assert!(!out.contains("src=\"/media/clip.mp4\""), "original single src must be gone: {out}");
    }

    #[test]
    fn video_variant_rewrite_leaves_unencoded_video_untouched() {
        let html = media_html("clip.mp4");
        let out = rewrite_video_variants(&html, "/media", &std::collections::HashMap::new());
        assert!(out.contains("src=\"/media/clip.mp4\""), "original src must be kept: {out}");
        assert!(!out.contains("<source"), "no <source> for an unencoded video: {out}");
    }

    #[test]
    fn video_variant_rewrite_ignores_external_urls_and_images() {
        let ext = rewrite_video_variants(
            &media_html("https://cdn.example.com/clip.mp4"),
            "/media",
            &std::collections::HashMap::from([("clip.mp4".to_string(), true)]),
        );
        assert!(ext.contains("src=\"https://cdn.example.com/clip.mp4\""), "external URL untouched: {ext}");
        assert!(!ext.contains("<source"), "no rewrite for external URL: {ext}");
        // An image is never a <video> and must be left alone.
        let img = rewrite_video_variants(
            &media_html("photo.jpg"),
            "/media",
            &std::collections::HashMap::from([("photo.jpg".to_string(), true)]),
        );
        assert!(img.contains("<img"), "image stays an <img>: {img}");
        assert!(!img.contains("<source"), "no <source> for an image: {img}");
    }

    #[test]
    fn video_variant_rewrite_handles_card_cover_video() {
        // The space-card cover video from card.html — class/poster/loop/muted must
        // survive; only the single src becomes <source> children.
        let html = r#"<span class="card-body" data-face="video"><video class="card-media" src="/media/cover.mp4" poster="/media/c.jpg" loop muted playsinline preload="metadata"></video></span>"#;
        let mut manifest = std::collections::HashMap::new();
        manifest.insert("cover.mp4".to_string(), true);
        let out = rewrite_video_variants(html, "/media", &manifest);
        assert!(out.contains(r#"<source src="/media/.variants/cover.mp4.av1.mp4" type='video/mp4; codecs="av01.0.08M.08"'>"#), "av1 source: {out}");
        assert!(out.contains(r#"<source src="/media/.variants/cover.mp4.mp4" type="video/mp4">"#), "mp4 source: {out}");
        assert!(!out.contains(r#"src="/media/cover.mp4""#), "original src replaced: {out}");
        assert!(out.contains(r#"class="card-media""#), "class preserved: {out}");
        assert!(out.contains(r#"poster="/media/c.jpg""#), "poster preserved: {out}");
        assert!(out.contains(r#"loop muted playsinline preload="metadata""#), "playback attrs preserved: {out}");
        assert!(out.contains(r#"<span class="card-body" data-face="video">"#), "surrounding markup intact: {out}");
    }

    #[test]
    fn merge_component_cfg_db_wins_manifest_fills() {
        let db = serde_json::json!({ "depth": "elevated" });
        let mut m = std::collections::BTreeMap::new();
        m.insert("depth".to_string(), "flat".to_string());
        m.insert("borders".to_string(), "none".to_string());
        let merged = merge_component_cfg(&db, Some(&m));
        assert_eq!(merged["depth"], "elevated", "db wins");
        assert_eq!(merged["borders"], "none", "manifest fills the gap");
        // nothing set + no manifest → empty object (generator defaults apply)
        let empty = merge_component_cfg(&serde_json::json!({}), None);
        assert_eq!(empty, serde_json::json!({}));
    }
    use tempfile::TempDir;

    /// Regression: `ServeDir` is configured with `.precompressed_br()` /
    /// `.precompressed_gzip()`, so a page rewritten *after* its `.br`/`.gz` were
    /// generated must have those variants refreshed. Otherwise every
    /// compression-capable browser (i.e. all of them) is served the
    /// pre-injection HTML and the injected background/decoration script silently
    /// never loads — the bug that made per-scope backgrounds fail to render.
    #[tokio::test]
    async fn inject_refreshes_stale_precompressed_variants() {
        use std::io::Read;

        let tmp = TempDir::new().unwrap();
        let page = tmp.path().join("index.html");
        // Large enough to clear the 1 KB precompression threshold.
        let pre = format!("<html><body>{}</body></html>", "padding ".repeat(300));
        fs::write(&page, &pre).unwrap();

        // Simulate a prior `precompress_static_assets` pass: variants compress
        // the PRE-injection HTML (no script tag).
        write_precompressed_variants(&page, pre.as_bytes());
        assert!(page.with_extension("html.gz").exists());
        assert!(page.with_extension("html.br").exists());

        // Inject the background config script (as `inject_bg_effect` does).
        inject_script_into_all_html(
            tmp.path(),
            r#"<script src="/static/bg-config.js"></script>"#,
            "bg-config.js",
        )
        .await
        .unwrap();

        // Plain HTML now references the script.
        assert!(
            fs::read_to_string(&page).unwrap().contains("bg-config.js"),
            "plain HTML was not injected",
        );

        // The gzip variant must decompress to the INJECTED HTML, not stale bytes.
        let gz = fs::read(page.with_extension("html.gz")).unwrap();
        let mut gz_out = String::new();
        flate2::read::GzDecoder::new(&gz[..])
            .read_to_string(&mut gz_out)
            .unwrap();
        assert!(
            gz_out.contains("bg-config.js"),
            "stale .gz variant would serve pre-injection HTML",
        );

        // Same for the Brotli variant.
        let br = fs::read(page.with_extension("html.br")).unwrap();
        let mut br_out = String::new();
        brotli::Decompressor::new(&br[..], 4096)
            .read_to_string(&mut br_out)
            .unwrap();
        assert!(
            br_out.contains("bg-config.js"),
            "stale .br variant would serve pre-injection HTML",
        );
    }

    /// The refresh mirrors what precompression chose: a page with no
    /// precompressed variants must not gain them on injection, so ServeDir keeps
    /// falling back to the plain (uncompressed) file.
    #[tokio::test]
    async fn inject_does_not_create_variants_when_none_exist() {
        let tmp = TempDir::new().unwrap();
        let page = tmp.path().join("index.html");
        fs::write(&page, "<html><body>x</body></html>").unwrap();

        inject_script_into_all_html(
            tmp.path(),
            r#"<script src="/static/bg-config.js"></script>"#,
            "bg-config.js",
        )
        .await
        .unwrap();

        assert!(fs::read_to_string(&page).unwrap().contains("bg-config.js"));
        assert!(!page.with_extension("html.gz").exists(), "must not create .gz");
        assert!(!page.with_extension("html.br").exists(), "must not create .br");
    }

    /// Component + custom CSS is appended to `style.css` *after* the
    /// precompression pass, so its variants must be refreshed too — otherwise a
    /// custom-CSS change is served stale to compressed clients (same root cause
    /// as the HTML staleness, for the shared stylesheet).
    #[tokio::test]
    async fn refresh_appended_static_variants_updates_style_css() {
        use std::io::Read;

        let tmp = TempDir::new().unwrap();
        let static_dir = tmp.path().join("static");
        fs::create_dir_all(&static_dir).unwrap();
        let style = static_dir.join("style.css");

        // Precompressed at "build time", before custom CSS is appended.
        let before = format!("body{{color:#000}}{}", "/* pad */".repeat(200));
        fs::write(&style, &before).unwrap();
        write_precompressed_variants(&style, before.as_bytes());

        // Custom CSS appended after precompression.
        let after = format!("{before}\n/* custom */\n.x{{color:red}}");
        fs::write(&style, &after).unwrap();

        refresh_appended_static_variants(tmp.path()).await.unwrap();

        let gz = fs::read(style.with_extension("css.gz")).unwrap();
        let mut out = String::new();
        flate2::read::GzDecoder::new(&gz[..]).read_to_string(&mut out).unwrap();
        assert!(out.contains("/* custom */"), "style.css.gz was not refreshed after append");
    }

    // ── Full build pipeline: a broken theme must not kill the whole build ──

    /// Writes a minimal but real project: a working `vanilla-base` (restored
    /// from the embedded scaffold, exactly as a real project has it), plus a
    /// second theme whose one template is unparseable Tera syntax, and one
    /// space assigned to that broken theme.
    fn broken_theme_project(tmp: &TempDir) {
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"https://example.com\"\n",
        )
        .unwrap();

        // A real, working default theme — the same file set a production
        // site has, restored from the binary's embedded scaffold.
        crate::commands::restore_default_theme(tmp.path()).unwrap();

        // An extra theme whose template fails to parse: a filter Tera doesn't
        // know, rejected while adding the raw template — the class of
        // failure a Tera version bump can trigger in a pre-existing theme
        // clone (e.g. a filter removed between majors, same as the removed
        // `slice` filter this workspace's own Tera 1 -> 2 bump hit).
        let broken = tmp.path().join("themes").join("broken");
        fs::create_dir_all(&broken).unwrap();
        fs::write(broken.join("page.html"), "<p>{{ 1 | no_such_filter }}</p>").unwrap();

        // A space assigned to the broken theme.
        let space_dir = tmp.path().join("content").join("kernel").join("notes");
        fs::create_dir_all(&space_dir).unwrap();
        fs::write(
            tmp.path().join("content").join("kernel").join("_space.toml"),
            "name = \"Kernel\"\ntheme = \"broken\"\n",
        )
        .unwrap();
        fs::write(
            space_dir.join("hello.typ"),
            "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\n---\n= Hello",
        )
        .unwrap();
    }

    /// The real-world bug: a theme that fails to parse (here, a broken extra
    /// theme a space is assigned to) must not take down the entire build.
    /// The broken theme is excluded with an error logged, the build
    /// completes, and the affected space renders on the default theme
    /// instead of 500ing the whole site.
    #[test]
    fn build_survives_a_broken_non_default_theme() {
        let tmp = TempDir::new().unwrap();
        broken_theme_project(&tmp);
        let out_dir = tmp.path().join("public");

        let result = build(
            tmp.path(),
            &out_dir,
            false,
            &sakka_db::settings::SiteOverrides::default(),
            "",
            "[]",
            &[],
            None,
            false,
            None,
            &std::collections::HashMap::new(),
        );
        assert!(result.is_ok(), "a broken non-default theme must not fail the build: {result:?}");

        let index_html = fs::read_to_string(out_dir.join("blogs").join("kernel").join("index.html"))
            .expect("the space assigned to the broken theme must still render");
        assert!(
            !index_html.contains("/static/themes/broken"),
            "the space must fall back to the default theme's static assets, not the excluded theme's:\n{index_html}"
        );
        assert!(index_html.contains("Kernel"), "the space's own content must still render:\n{index_html}");

        let post_html = fs::read_to_string(
            out_dir.join("blogs").join("kernel").join("notes").join("hello").join("index.html"),
        )
        .expect("a post in the affected space must still render on the default theme");
        assert!(post_html.contains("Hello"), "the post content must still render:\n{post_html}");
    }

    /// The other real-world bug: a `theme_assignments` row whose slug has no
    /// directory under `themes/` at all (the theme was deleted after being
    /// assigned) must not fail the build either — it warns and falls back to
    /// the default theme, same as a broken theme's exclusion.
    #[tokio::test]
    async fn build_async_survives_a_dangling_theme_assignment() {
        let tmp = TempDir::new().unwrap();
        fs::write(
            tmp.path().join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"https://example.com\"\n",
        )
        .unwrap();
        crate::commands::restore_default_theme(tmp.path()).unwrap();

        let space_dir = tmp.path().join("content").join("kernel").join("notes");
        fs::create_dir_all(&space_dir).unwrap();
        fs::write(
            space_dir.join("hello.typ"),
            "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\n---\n= Hello",
        )
        .unwrap();

        let pool = sakka_db::init_in_memory().await.unwrap();
        sakka_db::spaces::insert(&pool, &sakka_db::spaces::SpaceRow {
            slug: "kernel".into(), name: "Kernel".into(), description: None,
            theme: None, space_type: "blog".into(),
            layout: None, sections_json: None, cover: None,
            cover_remix_id: None,
            visibility: "public".into(), default_visibility: None,
            default_license: None, sort_order: 0, backend_name: None, git_remote: None,
            cover_video: None, card_label: None, accent_color: None,
            card_source: None, card_animation: None,
        }).await.unwrap();

        // Dangling: "ghost" has no directory under themes/ at all — e.g. the
        // theme was deleted after this space was assigned to it.
        sakka_db::theme_assignments::set(&pool, "space.kernel", "ghost").await.unwrap();

        let out_dir = tmp.path().join("public");
        let result = build_async(tmp.path().to_path_buf(), out_dir.clone(), false, pool).await;
        assert!(result.is_ok(), "a dangling theme_assignments row must not fail the build: {result:?}");

        let index_html = fs::read_to_string(out_dir.join("blogs").join("kernel").join("index.html"))
            .expect("the space with a dangling assignment must still render");
        assert!(
            !index_html.contains("/static/themes/ghost"),
            "the space must fall back to the default theme's (vanilla-base) static assets:\n{index_html}"
        );
        assert!(index_html.contains("Kernel"), "the space's own content must still render:\n{index_html}");
    }

    // ── resolve_space_theme: the dangling-assignment fallback in isolation ─
    //
    // `build_async_survives_a_dangling_theme_assignment` above proves the
    // build doesn't crash — but that's actually commit 1's `load_lenient`
    // exclusion mechanism doing the work one layer later; it still passes
    // even with the `is_dir()` check below reverted to a bare `.ok()`. The
    // tests below exercise `resolve_space_theme` directly so they fail on
    // exactly that revert, by asserting the one thing nothing else
    // backstops: the card-style fallback.

    /// A dangling assignment falls back to the default theme AND that
    /// theme's card style — not just a theme name that happens to render.
    /// Reverting the `is_dir()` check (back to a bare `.ok()`) would let
    /// "ghost" through as the effective theme; `theme_card_default` would
    /// then resolve against a theme with no directory, no DB config, and no
    /// manifest to read — silently `None` — so this assertion is what
    /// catches that regression, not just "the build still succeeds".
    #[tokio::test]
    async fn resolve_space_theme_dangling_assignment_falls_back_card_default_too() {
        let tmp = TempDir::new().unwrap();
        crate::commands::restore_default_theme(tmp.path()).unwrap();
        let themes_dir = tmp.path().join("themes");
        let pool = sakka_db::init_in_memory().await.unwrap();
        sakka_db::theme_assignments::set(&pool, "space.kernel", "ghost").await.unwrap();

        let mut cache = std::collections::HashMap::new();
        let (theme, card_default, notice) =
            resolve_space_theme(&pool, &themes_dir, "space.kernel", "vanilla-base", &mut cache).await;

        assert_eq!(
            theme.as_deref(), Some("vanilla-base"),
            "a dangling assignment must fall back to the default theme"
        );
        // vanilla-base's theme.toml declares [components.cards] image_style = "dominant".
        assert_eq!(
            card_default.as_deref(), Some("dominant"),
            "the card-default fallback must resolve against the DEFAULT theme's manifest, \
             not silently disappear because the dangling slug has no manifest of its own"
        );
        let notice = notice.expect("a dangling assignment must produce an exclusion notice");
        assert_eq!(notice.theme, "ghost");
        assert!(notice.reason.contains("space.kernel"), "the reason must name the scope: {}", notice.reason);
    }

    /// The healthy case: a live assignment is used as-is, its own card
    /// default resolves, and no exclusion notice is produced.
    #[tokio::test]
    async fn resolve_space_theme_live_assignment_is_used_as_is() {
        let tmp = TempDir::new().unwrap();
        crate::commands::restore_default_theme(tmp.path()).unwrap();
        let themes_dir = tmp.path().join("themes");
        let pool = sakka_db::init_in_memory().await.unwrap();
        sakka_db::theme_assignments::set(&pool, "space.kernel", "vanilla-base").await.unwrap();

        let mut cache = std::collections::HashMap::new();
        let (theme, card_default, notice) =
            resolve_space_theme(&pool, &themes_dir, "space.kernel", "vanilla-base", &mut cache).await;

        assert_eq!(theme.as_deref(), Some("vanilla-base"));
        assert_eq!(card_default.as_deref(), Some("dominant"));
        assert!(notice.is_none(), "a live assignment must not produce an exclusion notice");
    }

    fn minimal_config() -> SiteConfig {
        SiteConfig {
            title: "Test".into(),
            base_url: "https://example.com".into(),
            description: None,
            default_theme: None,
            homepage_theme: None,
            api_token_hash: None,
            setup_token_hash: None,
            instance_host: None,
            trusted_proxies: Vec::new(),
            posts_per_page: None,
            locale: None,
            date_format: None,
            headers: Default::default(),
            git: Default::default(),
            media: Default::default(),
            hooks: Default::default(),
            editor: Default::default(),
            default_license: None,
            default_visibility: None,
            icon: None,
            oidc: vec![],
            footer_text: None,
            admin_bar_style: None,
            show_license_footer: true,
            show_license_badge: true,
            nav_links: vec![],
            nav_pages: vec![],
            logo_url: String::new(),
            logo_position: String::new(),
            logo_size: String::new(),
            show_title: true,
            snippets: vec![],
            security: Default::default(),
            monitoring: Default::default(),
            server: Default::default(),
        }
    }

    /// Build a ContentGraph from a temp directory with the given posts.
    /// Each post is (space_slug, category_slug, file_stem, title, body).
    fn graph_with_posts(
        posts: &[(&str, &str, &str, &str, &str)],
    ) -> (TempDir, ContentGraph) {
        let tmp = TempDir::new().unwrap();
        for (space, cat, stem, title, body) in posts {
            let dir = tmp.path().join(space).join(cat);
            fs::create_dir_all(&dir).unwrap();
            let content = format!(
                "---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\n---\n{body}"
            );
            fs::write(dir.join(format!("{stem}.typ")), content).unwrap();
        }
        let graph = ContentGraph::load(tmp.path(), minimal_config(), false, None).unwrap();
        (tmp, graph)
    }

    #[test]
    fn wikilinks_no_markers_returns_unchanged() {
        let (_tmp, graph) = graph_with_posts(&[
            ("blog", "misc", "hello", "Hello", "= Hello"),
        ]);
        let html = "<p>No wikilinks here</p>";
        assert_eq!(resolve_wikilinks_in_html(html, &graph), html);
    }

    #[test]
    fn wikilinks_resolves_known_slug() {
        let (_tmp, graph) = graph_with_posts(&[
            ("blog", "misc", "hello", "Hello World", "= Hello"),
            ("blog", "misc", "other", "Other Post", "= Other"),
        ]);
        let html = r#"<a href="__wikilink:hello">hello</a>"#;
        let resolved = resolve_wikilinks_in_html(html, &graph);
        assert!(resolved.contains("href=\"https://example.com/blogs/blog/misc/hello/\""));
        // Slug text should be replaced with the page title
        assert!(resolved.contains("Hello World</a>"));
    }

    #[test]
    fn wikilinks_preserves_custom_label() {
        let (_tmp, graph) = graph_with_posts(&[
            ("blog", "misc", "hello", "Hello World", "= Hello"),
        ]);
        let html = r#"<a href="__wikilink:hello">Custom Label</a>"#;
        let resolved = resolve_wikilinks_in_html(html, &graph);
        assert!(resolved.contains("href=\"https://example.com/blogs/blog/misc/hello/\""));
        assert!(resolved.contains("Custom Label</a>"));
    }

    #[test]
    fn wikilinks_broken_link_gets_hash_url() {
        let (_tmp, graph) = graph_with_posts(&[
            ("blog", "misc", "hello", "Hello", "= Hello"),
        ]);
        let html = r#"<a href="__wikilink:nonexistent">nonexistent</a>"#;
        let resolved = resolve_wikilinks_in_html(html, &graph);
        assert!(resolved.contains("#broken-wikilink-nonexistent"));
    }

    #[test]
    fn wikilinks_multiple_in_one_html() {
        let (_tmp, graph) = graph_with_posts(&[
            ("blog", "misc", "alpha", "Alpha Page", "= A"),
            ("blog", "misc", "beta", "Beta Page", "= B"),
        ]);
        let html = r#"<a href="__wikilink:alpha">alpha</a> and <a href="__wikilink:beta">beta</a>"#;
        let resolved = resolve_wikilinks_in_html(html, &graph);
        assert!(resolved.contains("Alpha Page</a>"));
        assert!(resolved.contains("Beta Page</a>"));
        assert!(resolved.contains(" and "));
    }

    #[test]
    fn parallel_compile_matches_sequential() {
        use rayon::prelude::*;
        use sakka_content::compiler::typst_compiler::compile_typst;

        let bodies = vec![
            "= Hello\nParagraph one.".to_string(),
            "= World\nParagraph two.".to_string(),
            "= Third\n- item a\n- item b".to_string(),
        ];
        let lib_sources = vec![];
        let label = "Reveal";
        let media = "/media/".to_string();

        let sequential: Vec<_> = bodies
            .iter()
            .map(|b| compile_typst(b, &lib_sources, label, &media))
            .collect();

        let parallel: Vec<_> = bodies
            .par_iter()
            .map(|b| compile_typst(b, &lib_sources, label, &media))
            .collect();

        assert_eq!(sequential.len(), parallel.len());
        for (s, p) in sequential.iter().zip(parallel.iter()) {
            assert!(s.is_ok(), "sequential compile failed");
            assert!(p.is_ok(), "parallel compile failed");
            assert_eq!(s.as_ref().unwrap(), p.as_ref().unwrap());
        }
    }

    /// Build a ContentGraph with posts that have distinct dates.
    /// Each post is (space, category, stem, title, date "YYYY-MM-DD").
    fn graph_with_dated_posts(
        posts: &[(&str, &str, &str, &str, &str)],
    ) -> (TempDir, ContentGraph) {
        let tmp = TempDir::new().unwrap();
        for (space, cat, stem, title, date) in posts {
            let dir = tmp.path().join(space).join(cat);
            fs::create_dir_all(&dir).unwrap();
            let content = format!(
                "---\ntitle = \"{title}\"\ndate = \"{date}\"\n---\n= {title}"
            );
            fs::write(dir.join(format!("{stem}.typ")), content).unwrap();
        }
        let graph = ContentGraph::load(tmp.path(), minimal_config(), false, None).unwrap();
        (tmp, graph)
    }

    #[test]
    fn post_nav_category_siblings() {
        // 3 posts in the same category — middle post should have both prev and next
        let (_tmp, graph) = graph_with_dated_posts(&[
            ("blog", "cat", "old", "Old Post", "2026-01-01"),
            ("blog", "cat", "mid", "Mid Post", "2026-01-15"),
            ("blog", "cat", "new", "New Post", "2026-02-01"),
        ]);
        let cats = graph.categories_of(graph.spaces()[0].0);
        let cat_id = cats[0].0;
        let siblings = graph.contents_of(cat_id);
        // date-descending: new, mid, old
        assert_eq!(siblings[0].1.frontmatter.title, "New Post");
        assert_eq!(siblings[1].1.frontmatter.title, "Mid Post");
        assert_eq!(siblings[2].1.frontmatter.title, "Old Post");

        // Mid is at position 1: prev=Old (pos+1), next=New (pos-1)
        let mid_id = siblings[1].0;
        let pos = siblings.iter().position(|(cid, _)| *cid == mid_id).unwrap();
        assert_eq!(pos, 1);
        assert!(pos + 1 < siblings.len()); // has prev (older)
        assert!(pos > 0); // has next (newer)
    }

    #[test]
    fn post_nav_space_crosses_categories() {
        // Posts in two categories — space-level nav should cross between them
        let (_tmp, graph) = graph_with_dated_posts(&[
            ("blog", "tutorials", "tut1", "Tutorial 1", "2026-01-01"),
            ("blog", "news", "news1", "News 1", "2026-01-15"),
            ("blog", "tutorials", "tut2", "Tutorial 2", "2026-02-01"),
        ]);
        let space_id = graph.spaces()[0].0;
        let cats = graph.categories_of(space_id);

        // Collect all posts in the space, sorted by date descending
        let mut space_posts: Vec<_> = cats
            .iter()
            .flat_map(|(cid, _)| graph.contents_of(*cid))
            .filter(|(_, d)| !d.frontmatter.draft)
            .collect();
        space_posts.sort_by(|(_, a), (_, b)| b.frontmatter.date.cmp(&a.frontmatter.date));

        // Order: tut2 (Feb), news1 (Jan 15), tut1 (Jan 1)
        assert_eq!(space_posts[0].1.frontmatter.title, "Tutorial 2");
        assert_eq!(space_posts[1].1.frontmatter.title, "News 1");
        assert_eq!(space_posts[2].1.frontmatter.title, "Tutorial 1");

        // news1 is alone in its category — no category siblings
        // but at space level, prev=tut1, next=tut2
        let news1_id = space_posts[1].0;
        let pos = space_posts.iter().position(|(cid, _)| *cid == news1_id).unwrap();
        assert_eq!(pos, 1);
        // Space prev (older) = tut1
        assert_eq!(space_posts[pos + 1].1.frontmatter.title, "Tutorial 1");
        // Space next (newer) = tut2
        assert_eq!(space_posts[pos - 1].1.frontmatter.title, "Tutorial 2");
    }

    #[test]
    fn post_nav_space_not_needed_when_category_covers() {
        // Two posts in the same category — category nav covers both directions
        // Space-level nav would be redundant
        let (_tmp, graph) = graph_with_dated_posts(&[
            ("blog", "cat", "first", "First", "2026-01-01"),
            ("blog", "cat", "second", "Second", "2026-02-01"),
        ]);
        let space_id = graph.spaces()[0].0;
        let cats = graph.categories_of(space_id);
        let cat_id = cats[0].0;
        let siblings = graph.contents_of(cat_id);

        // second (newer) at pos 0, first (older) at pos 1
        // For "second": has_cat_prev=true (first), no cat_next (boundary)
        // For "first": no cat_prev (boundary), has_cat_next=true (second)
        // Space-level only kicks in for directions without category nav
        let first_pos = siblings.iter().position(|(_, d)| d.frontmatter.title == "First").unwrap();
        let second_pos = siblings.iter().position(|(_, d)| d.frontmatter.title == "Second").unwrap();
        // "Second" is newest → pos 0, "First" is oldest → pos 1
        assert_eq!(second_pos, 0);
        assert_eq!(first_pos, 1);
        // "Second" has prev (First) but no next in category
        assert!(second_pos + 1 < siblings.len()); // has_cat_prev
        assert_eq!(second_pos, 0); // !has_cat_next (no pos-1)
    }

    // ── copy_dir_recursive: symlink skipping ──────────────────────────

    #[cfg(unix)]
    #[test]
    fn copy_dir_recursive_skips_symlinks() {
        let src = TempDir::new().unwrap();
        let dst = TempDir::new().unwrap();

        // Create a regular file and a symlink
        fs::write(src.path().join("real.txt"), "hello").unwrap();
        std::os::unix::fs::symlink("/etc/passwd", src.path().join("evil_link")).unwrap();

        copy_dir_recursive(src.path(), &dst.path().join("out")).unwrap();

        assert!(dst.path().join("out/real.txt").exists());
        assert!(!dst.path().join("out/evil_link").exists(), "symlink must be skipped");
    }

    #[test]
    fn copy_dir_recursive_copies_nested_dirs() {
        let src = TempDir::new().unwrap();
        let dst = TempDir::new().unwrap();

        let sub = src.path().join("a").join("b");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("deep.txt"), "nested").unwrap();

        copy_dir_recursive(src.path(), &dst.path().join("out")).unwrap();

        assert_eq!(
            fs::read_to_string(dst.path().join("out/a/b/deep.txt")).unwrap(),
            "nested"
        );
    }

    // ── CSS minifier ─────────────────────────────────────────────────
    // Behavioural minify contracts (comments, strings, the early-terminated-
    // comment warning) live with the implementation in sakka-css. Here: the
    // pipeline seam and the shipped-scaffold guard.

    #[test]
    fn scaffold_theme_css_parses_clean() {
        // Every shipped theme stylesheet must minify with ZERO parse
        // recoveries: a warning means a browser silently drops rules — the
        // .space-card[data-archetype] container-query rule shipped exactly
        // that way (a comment whose text contained `*/`).
        let scaffold = Path::new(env!("CARGO_MANIFEST_DIR")).join("scaffold").join("themes");
        let mut checked = 0;
        for entry in walkdir::WalkDir::new(&scaffold).into_iter().filter_map(|e| e.ok()) {
            let path = entry.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if path.extension().and_then(|e| e.to_str()) != Some("css") || name.ends_with(".min.css") {
                continue;
            }
            let source = fs::read_to_string(path).unwrap();
            let result = sakka_css::minify(&source);
            assert!(
                result.warnings.is_empty(),
                "{} has CSS a browser would silently drop:\n  {}",
                path.display(),
                result.warnings.join("\n  "),
            );
            checked += 1;
        }
        assert!(checked >= 3, "expected scaffold theme css files, found {checked}");
    }

    // ── JS comment stripper ──────────────────────────────────────────

    #[test]
    fn strip_js_comments_single_line() {
        let input = "var x = 1; // comment\nvar y = 2;";
        let out = strip_js_comments(input);
        assert!(!out.contains("// comment"));
        assert!(out.contains("var x = 1;"));
        assert!(out.contains("var y = 2;"));
    }

    #[test]
    fn strip_js_comments_multi_line() {
        let input = "/* block\n   comment */\nvar x = 1;";
        let out = strip_js_comments(input);
        assert!(!out.contains("block"));
        assert!(out.contains("var x = 1;"));
    }

    #[test]
    fn strip_js_comments_preserves_strings() {
        let input = r#"var s = "hello // world"; var t = '/* test */';"#;
        let out = strip_js_comments(input);
        assert!(out.contains("hello // world"));
        assert!(out.contains("/* test */"));
    }

    #[test]
    fn strip_js_comments_collapses_whitespace() {
        let input = "var  x  =  1;\n\n\nvar  y  =  2;";
        let out = strip_js_comments(input);
        assert!(!out.contains("  "));
        assert!(!out.contains("\n\n"));
    }

    #[test]
    fn strip_js_comments_preserves_newlines_for_asi() {
        // Newlines matter for automatic semicolon insertion
        let input = "return\n42";
        let out = strip_js_comments(input);
        assert!(out.contains('\n'));
    }

    #[test]
    fn minify_static_skips_min_files() {
        let tmp = TempDir::new().unwrap();
        let js = tmp.path().join("lib.min.js");
        let content = "var x  =  1; // should not change";
        fs::write(&js, content).unwrap();

        minify_js_file(&js);

        assert_eq!(fs::read_to_string(&js).unwrap(), content);
    }

    #[test]
    fn minify_css_file_works_on_real_file() {
        let tmp = TempDir::new().unwrap();
        let css = tmp.path().join("test.css");
        fs::write(&css, "/* comment */\nbody { margin: 0; }\n").unwrap();

        minify_css_file(&css);

        let result = fs::read_to_string(&css).unwrap();
        assert!(!result.contains("comment"));
        assert!(result.contains("body{margin:0"), "got: {result}");
    }

    // ── Property-based tests ─────────────────────────────────────────

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            // No `output_no_larger` property: a real printer may re-serialize a
            // degenerate tiny input longer; the pipeline invariant (never grow
            // a FILE) lives in minify_css_file's `result.css.len() < source.len()`
            // write gate.
            #[test]
            fn minify_css_never_panics(s in "\\PC*") {
                let _ = sakka_css::minify(&s);
            }

            #[test]
            fn minify_css_idempotent(s in "\\PC{0,200}") {
                // Idempotence only holds for input that parses CLEANLY. The
                // minifier RECOVERS from malformed CSS (error_recovery), and
                // recovery is not idempotent — garbage like ":x\{{" recovers to
                // "…{{}" then to "…{}" on the second pass. Production only ever
                // minifies real, valid theme CSS once (scaffold_theme_css_parses_
                // clean asserts zero warnings), so scope the property to the
                // clean domain rather than assert it over arbitrary bytes.
                let first = sakka_css::minify(&s);
                if first.warnings.is_empty() {
                    prop_assert_eq!(sakka_css::minify(&first.css).css, first.css);
                }
            }

            #[test]
            fn minify_css_preserves_strings(content in "[a-zA-Z0-9 ]{1,30}") {
                let input = format!(r#"a {{ content: "{}"; }}"#, content);
                let out = sakka_css::minify(&input).css;
                prop_assert!(out.contains(&content), "string content lost: {}", out);
            }

            #[test]
            fn strip_js_comments_never_panics(s in "\\PC*") {
                let _ = strip_js_comments(&s);
            }

            #[test]
            fn strip_js_comments_output_no_larger(s in "\\PC{0,500}") {
                let out = strip_js_comments(&s);
                prop_assert!(out.len() <= s.len(), "output {} > input {}", out.len(), s.len());
            }

            #[test]
            fn strip_js_comments_preserves_strings(content in "[a-zA-Z0-9 ]{1,30}") {
                let input = format!(r#"var s = "{}"; var x = 1;"#, content);
                let out = strip_js_comments(&input);
                prop_assert!(out.contains(&content), "string content lost: {}", out);
            }
        }
    }

    // ── Search index proptests ─────────────────────────────────────

    mod search_proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn search_index_output_is_valid_json(
                title in "[a-zA-Z0-9 ]{1,30}",
                slug in "[a-z0-9-]{1,20}",
            ) {
                let (_tmp, graph) = graph_with_posts(&[
                    ("blog", "misc", &slug, &title, "= Hello"),
                ]);
                let json = generate_search_index(&graph);
                let parsed: Vec<serde_json::Value> = serde_json::from_str(&json)
                    .expect("search index must be valid JSON");
                for entry in &parsed {
                    prop_assert!(entry.get("title").is_some(), "missing title");
                    prop_assert!(entry.get("url").is_some(), "missing url");
                    prop_assert!(entry.get("type").is_some(), "missing type");
                    prop_assert!(entry.get("category").is_some(), "missing category");
                    prop_assert!(entry.get("space").is_some(), "missing space");
                    prop_assert!(entry.get("tags").is_some(), "missing tags");
                }
            }

            #[test]
            fn search_index_type_is_valid(
                space_type in "(blog|wiki|notes)",
            ) {
                let tmp = tempfile::TempDir::new().unwrap();
                let space_dir = tmp.path().join("myspace");
                let cat_dir = space_dir.join("general");
                std::fs::create_dir_all(&cat_dir).unwrap();
                std::fs::write(
                    space_dir.join("_space.toml"),
                    format!("name = \"My Space\"\nspace_type = \"{space_type}\"\n"),
                ).unwrap();
                std::fs::write(
                    cat_dir.join("_category.toml"),
                    "name = \"general\"\n",
                ).unwrap();
                std::fs::write(
                    cat_dir.join("post.typ"),
                    "---\ntitle = \"Post\"\ndate = \"2026-01-01\"\n---\n= Post",
                ).unwrap();
                let graph = ContentGraph::load(
                    tmp.path(), minimal_config(), false, None,
                ).unwrap();
                let json = generate_search_index(&graph);
                let entries: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
                for entry in &entries {
                    let t = entry["type"].as_str().unwrap();
                    prop_assert!(
                        t == "blog" || t == "wiki" || t == "notes",
                        "invalid type: {}", t
                    );
                    prop_assert_eq!(t, space_type.as_str());
                }
            }
        }
    }

    // ── Search index ────────────────────────────────────────────────

    /// Build a ContentGraph with spaces of specific types.
    /// Each entry is (space_slug, space_type, category_slug, file_stem, title).
    fn graph_with_typed_spaces(
        entries: &[(&str, &str, &str, &str, &str)],
    ) -> (TempDir, ContentGraph) {
        let tmp = TempDir::new().unwrap();
        for (space, space_type, cat, stem, title) in entries {
            let space_dir = tmp.path().join(space);
            let cat_dir = space_dir.join(cat);
            fs::create_dir_all(&cat_dir).unwrap();
            // Write _space.toml with space_type
            let space_toml = format!(
                "name = \"{space}\"\nspace_type = \"{space_type}\"\n"
            );
            fs::write(space_dir.join("_space.toml"), &space_toml).unwrap();
            // Write _category.toml
            fs::write(
                cat_dir.join("_category.toml"),
                format!("name = \"{cat}\"\n"),
            ).unwrap();
            // Write content file
            let content = format!(
                "---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\n---\n= {title}"
            );
            fs::write(cat_dir.join(format!("{stem}.typ")), content).unwrap();
        }
        let graph = ContentGraph::load(tmp.path(), minimal_config(), false, None).unwrap();
        (tmp, graph)
    }

    #[test]
    fn search_index_includes_type_and_category() {
        let (_tmp, graph) = graph_with_typed_spaces(&[
            ("myblog", "blog", "tutorials", "hello", "Hello World"),
            ("mywiki", "wiki", "guides", "install", "Install Guide"),
            ("mynotes", "notes", "general", "idea", "Random Idea"),
        ]);
        let json = generate_search_index(&graph);
        let entries: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();

        assert_eq!(entries.len(), 3);

        // Find each entry and verify type + category
        let blog_entry = entries.iter().find(|e| e["title"] == "Hello World").unwrap();
        assert_eq!(blog_entry["type"], "blog");
        assert_eq!(blog_entry["category"], "tutorials");

        let wiki_entry = entries.iter().find(|e| e["title"] == "Install Guide").unwrap();
        assert_eq!(wiki_entry["type"], "wiki");
        assert_eq!(wiki_entry["category"], "guides");

        let notes_entry = entries.iter().find(|e| e["title"] == "Random Idea").unwrap();
        assert_eq!(notes_entry["type"], "notes");
        assert_eq!(notes_entry["category"], "general");
    }

    #[test]
    fn search_index_excludes_private_content() {
        let tmp = TempDir::new().unwrap();
        let space_dir = tmp.path().join("secret");
        let cat_dir = space_dir.join("stuff");
        fs::create_dir_all(&cat_dir).unwrap();
        fs::write(
            space_dir.join("_space.toml"),
            "name = \"Secret\"\nspace_type = \"blog\"\nvisibility = \"private\"\n",
        ).unwrap();
        fs::write(
            cat_dir.join("_category.toml"),
            "name = \"stuff\"\n",
        ).unwrap();
        fs::write(
            cat_dir.join("hidden.typ"),
            "---\ntitle = \"Hidden\"\ndate = \"2026-01-01\"\n---\n= Hidden",
        ).unwrap();
        let graph = ContentGraph::load(tmp.path(), minimal_config(), false, None).unwrap();
        let json = generate_search_index(&graph);
        let entries: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
        assert!(entries.is_empty(), "private space content must not appear in search index");
    }

    // ── inject_theme_identity ────────────────────────────────────────────
    //
    // Helper: build a minimal themes/ dir with a single non-inheriting theme
    // containing a tokens.json, write a stub style.css, call inject_theme_identity.
    fn setup_base_only_theme(tmp: &TempDir, tokens_json: &str, initial_css: &str) -> (PathBuf, PathBuf) {
        let themes_dir = tmp.path().join("themes");
        let theme_dir = themes_dir.join("mybase");
        fs::create_dir_all(&theme_dir).unwrap();
        fs::write(theme_dir.join("tokens.json"), tokens_json).unwrap();

        let out_dir = tmp.path().join("out");
        fs::create_dir_all(&out_dir).unwrap();
        fs::write(out_dir.join("style.css"), initial_css).unwrap();

        (themes_dir, out_dir)
    }

    #[test]
    fn inject_theme_tokens_appends_identity_vars() {
        let tmp = TempDir::new().unwrap();
        let tokens_json = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scaffold/themes/vanilla-base/tokens.json"
        ));
        let original_css = ":root{--bg:#fff;}";
        let (themes_dir, out_dir) =
            setup_base_only_theme(&tmp, tokens_json, original_css);

        inject_theme_identity(&themes_dir, "mybase", &out_dir);

        let result = fs::read_to_string(out_dir.join("style.css")).unwrap();

        // Original content is preserved (we append, not replace)
        assert!(result.contains("--bg:#fff;"), "original css must be preserved: {result}");

        // Light identity token appended
        assert!(result.contains("--bg: #fafafa;"), "light --bg must be appended: {result}");

        // Dark identity token appended
        assert!(result.contains("--bg: #141414;"), "dark --bg must be appended: {result}");

        // Separator comment is present
        assert!(result.contains("/* identity */"), "sentinel comment must be present: {result}");
    }

    #[test]
    fn inject_theme_tokens_noop_when_no_tokens_json() {
        let tmp = TempDir::new().unwrap();
        let themes_dir = tmp.path().join("themes");
        let theme_dir = themes_dir.join("bare");
        fs::create_dir_all(&theme_dir).unwrap();
        // No tokens.json, no identity.css — must be a no-op.
        let out_dir = tmp.path().join("out");
        fs::create_dir_all(&out_dir).unwrap();
        let original_css = ":root{--fg:#000;}";
        fs::write(out_dir.join("style.css"), original_css).unwrap();

        inject_theme_identity(&themes_dir, "bare", &out_dir);

        let result = fs::read_to_string(out_dir.join("style.css")).unwrap();
        assert_eq!(result, original_css, "style.css must be unchanged when no tokens.json");
    }

    #[test]
    fn inject_theme_tokens_emitted_block_comes_after_existing() {
        // The emitted identity-token `:root` block is appended, so it acts as
        // a cascade override over the static declarations that precede it.
        let tmp = TempDir::new().unwrap();
        let tokens_json = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scaffold/themes/vanilla-base/tokens.json"
        ));
        let original_css = ":root{--bg:#fff;}";
        let (themes_dir, out_dir) =
            setup_base_only_theme(&tmp, tokens_json, original_css);

        inject_theme_identity(&themes_dir, "mybase", &out_dir);

        let result = fs::read_to_string(out_dir.join("style.css")).unwrap();

        // Both declarations must be present
        let orig_pos = result
            .find("--bg:#fff;")
            .expect("original declaration must be present");
        // The emitted token has a space after colon: `--bg: #fafafa;`
        let emitted_pos = result
            .find("--bg: #fafafa;")
            .expect("emitted --bg declaration must be present");

        assert!(
            orig_pos < emitted_pos,
            "original declaration (at byte {orig_pos}) must come BEFORE \
             the emitted token override (at byte {emitted_pos})"
        );
    }

    #[test]
    fn inject_theme_tokens_output_survives_minify() {
        // After inject_theme_identity, the output style.css must be valid CSS
        // that the minifier can process without panicking, and the minified
        // result must still carry the identity token values.
        let tmp = TempDir::new().unwrap();
        let tokens_json = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scaffold/themes/vanilla-base/tokens.json"
        ));
        let (themes_dir, out_dir) =
            setup_base_only_theme(&tmp, tokens_json, ":root{--bg:#fff;}");

        inject_theme_identity(&themes_dir, "mybase", &out_dir);

        let css = fs::read_to_string(out_dir.join("style.css")).unwrap();
        let result = sakka_css::minify(&css);
        assert!(result.warnings.is_empty(), "injected css parses clean: {:?}", result.warnings);
        let minified = result.css;

        assert!(!minified.is_empty(), "minified output must be non-empty");
        // Minifier strips spaces around colon: `--bg: #fafafa` → `--bg:#fafafa`
        assert!(
            minified.contains("--bg:#fafafa"),
            "minified output must contain the emitted --bg token value; got:\n{minified}"
        );
    }

    #[test]
    fn inject_theme_tokens_graceful_on_malformed_tokens() {
        // When tokens.json is malformed the function must not panic and must
        // leave style.css completely unchanged.
        let tmp = TempDir::new().unwrap();
        let themes_dir = tmp.path().join("themes");
        let theme_dir = themes_dir.join("broken");
        fs::create_dir_all(&theme_dir).unwrap();
        fs::write(theme_dir.join("tokens.json"), "{ broken").unwrap();

        let out_dir = tmp.path().join("out");
        fs::create_dir_all(&out_dir).unwrap();
        let original_css = ":root{--bg:#fff;}";
        fs::write(out_dir.join("style.css"), original_css).unwrap();

        // Must not panic
        inject_theme_identity(&themes_dir, "broken", &out_dir);

        let result = fs::read_to_string(out_dir.join("style.css")).unwrap();
        assert_eq!(
            result, original_css,
            "style.css must be unchanged when tokens.json is malformed; got:\n{result}"
        );
    }

    #[test]
    fn inject_theme_identity_emits_base_plus_delta() {
        // A child theme's delta tokens override the base values; base-only
        // tokens are inherited unchanged.
        let tmp = TempDir::new().unwrap();
        let themes_dir = tmp.path().join("themes");

        // Base theme: vanilla-base tokens.json (has --bg: #fafafa, --max-width: 48rem)
        let base_dir = themes_dir.join("base");
        fs::create_dir_all(&base_dir).unwrap();
        let base_tokens = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scaffold/themes/vanilla-base/tokens.json"
        ));
        fs::write(base_dir.join("tokens.json"), base_tokens).unwrap();

        // Child theme: inherits "base", overrides color.paper → #0d100e.
        let child_dir = themes_dir.join("child");
        fs::create_dir_all(&child_dir).unwrap();
        fs::write(child_dir.join("theme.toml"), "inherits = \"base\"\n").unwrap();
        // Minimal delta: only override the paper token.
        let delta_tokens = r##"{
  "color": {
    "paper": { "$type": "color", "$value": "#0d100e", "$extensions": { "sakka": { "cssVar": "--bg", "dark": "#0d100e" } } }
  }
}"##;
        fs::write(child_dir.join("tokens.json"), delta_tokens).unwrap();

        let out_dir = tmp.path().join("out");
        fs::create_dir_all(&out_dir).unwrap();
        fs::write(out_dir.join("style.css"), ":root{}").unwrap();

        inject_theme_identity(&themes_dir, "child", &out_dir);

        let result = fs::read_to_string(out_dir.join("style.css")).unwrap();

        // Delta override: child's --bg replaces base's #fafafa.
        assert!(
            result.contains("--bg: #0d100e;"),
            "child delta must override --bg to #0d100e; got:\n{result}"
        );
        // Inherited token: --max-width comes from the base unchanged.
        assert!(
            result.contains("--max-width: 48rem;"),
            "inherited --max-width from base must be present; got:\n{result}"
        );
        // Base value (#fafafa) must NOT appear — delta completely replaces it.
        assert!(
            !result.contains("--bg: #fafafa;"),
            "base --bg (#fafafa) must be absent when child overrides it; got:\n{result}"
        );
    }

    #[test]
    fn inject_theme_identity_appends_skin() {
        // A theme with an identity.css in its root gets that CSS appended to
        // style.css after the token block (or as the sole appended content).
        let tmp = TempDir::new().unwrap();
        let themes_dir = tmp.path().join("themes");
        let theme_dir = themes_dir.join("skinned");
        fs::create_dir_all(&theme_dir).unwrap();
        // No tokens.json — skin only.
        fs::write(theme_dir.join("identity.css"), ".post{color:red}").unwrap();

        let out_dir = tmp.path().join("out");
        fs::create_dir_all(&out_dir).unwrap();
        fs::write(out_dir.join("style.css"), ":root{}").unwrap();

        inject_theme_identity(&themes_dir, "skinned", &out_dir);

        let result = fs::read_to_string(out_dir.join("style.css")).unwrap();
        assert!(
            result.contains(".post{color:red}"),
            "identity.css skin must be appended to style.css; got:\n{result}"
        );
    }

    // ── copy_theme_static_assets ─────────────────────────────────────────

    /// Write a theme with a `static/style.css` carrying `marker` so the test can
    /// assert the copied output came from this theme.
    fn write_theme_with_static(themes_dir: &Path, name: &str, marker: &str) {
        let static_dir = themes_dir.join(name).join("static");
        fs::create_dir_all(&static_dir).unwrap();
        fs::write(static_dir.join("style.css"), marker).unwrap();
    }

    #[test]
    fn static_build_emits_stylesheet_for_unused_theme() {
        // Every theme on disk must get a built stylesheet — even one no space
        // references — because the theme editor preview and the cross-theme hub
        // load `/static/themes/{name}/style.css` for themes that aren't active.
        let tmp = TempDir::new().unwrap();
        let themes_dir = tmp.path().join("themes");
        let out_dir = tmp.path().join("out");

        write_theme_with_static(&themes_dir, "vanilla-base", ":root{--used:1}");
        write_theme_with_static(&themes_dir, "terminal", ":root{--unused:1}");

        // "vanilla-base" is the default (used) theme; "terminal" is unreferenced.
        copy_theme_static_assets(&themes_dir, &out_dir, "vanilla-base").unwrap();

        // The unused theme still has a namespaced stylesheet built from its source.
        let unused = out_dir
            .join("static").join("themes").join("terminal").join("style.css");
        let unused_css = fs::read_to_string(&unused).unwrap_or_else(|_| {
            panic!("unused theme must get a stylesheet at {}", unused.display())
        });
        assert!(unused_css.contains("--unused:1"), "got:\n{unused_css}");

        // The default theme is built both namespaced and at the /static root.
        let used = out_dir
            .join("static").join("themes").join("vanilla-base").join("style.css");
        assert!(fs::read_to_string(&used).unwrap().contains("--used:1"));
        let root = out_dir.join("static").join("style.css");
        assert!(fs::read_to_string(&root).unwrap().contains("--used:1"));
    }

    // ── resolve_structure_by_theme ───────────────────────────────────────

    /// Write a theme whose `[structure]` declares a default-on `chrome` toggle
    /// and a default-on `scanlines` toggle, with the given `name`.
    #[cfg(feature = "serve")]
    fn write_theme_with_structure(themes_dir: &Path, name: &str) {
        let dir = themes_dir.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("theme.toml"),
            r##"name = "Structured"

[structure]
"chrome" = { control = "toggle", default = "on" }
"scanlines" = { control = "toggle", default = "on" }
"##,
        )
        .unwrap();
    }

    #[tokio::test]
    #[cfg(feature = "serve")]
    async fn structure_resolution_overlays_default_scope_override() {
        // The build resolves manifest defaults ⊕ the theme's "structure"
        // default-scope override, so a stored override reaches the rendered site.
        let tmp = TempDir::new().unwrap();
        let project_dir = tmp.path();
        let themes_dir = project_dir.join("themes");
        write_theme_with_structure(&themes_dir, "termo");
        // A second theme with no manifest contributes nothing to the map.
        fs::create_dir_all(themes_dir.join("plain")).unwrap();

        let pool = sakka_db::init_in_memory().await.unwrap();

        // No override yet → manifest defaults surface (chrome=on, scanlines=on).
        let resolved = resolve_structure_by_theme(project_dir, &pool).await;
        let termo = resolved.get("termo").expect("structured theme present");
        assert_eq!(termo.get("chrome").map(String::as_str), Some("on"));
        assert_eq!(termo.get("scanlines").map(String::as_str), Some("on"));
        assert!(!resolved.contains_key("plain"), "theme without structure is absent");

        // Persist a site-wide override flipping chrome off; the resolved map
        // must reflect it while leaving the un-overridden variant at its default.
        let delta: std::collections::BTreeMap<String, String> =
            [("chrome".to_string(), "off".to_string())].into();
        sakka_db::theme_configs::set(
            &pool, "termo", "default", "structure",
            &serde_json::to_value(&delta).unwrap(),
        )
        .await
        .unwrap();

        let resolved = resolve_structure_by_theme(project_dir, &pool).await;
        let termo = resolved.get("termo").unwrap();
        assert_eq!(
            termo.get("chrome").map(String::as_str), Some("off"),
            "default-scope override must win over the manifest default"
        );
        assert_eq!(
            termo.get("scanlines").map(String::as_str), Some("on"),
            "un-overridden variant keeps its manifest default"
        );
    }

    #[test]
    fn search_index_has_correct_fields() {
        let (_tmp, graph) = graph_with_posts(&[
            ("blog", "misc", "hello", "Hello World", "= Hello"),
        ]);
        let json = generate_search_index(&graph);
        let entries: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
        assert_eq!(entries.len(), 1);

        let entry = &entries[0];
        assert_eq!(entry["title"], "Hello World");
        assert!(entry["url"].as_str().unwrap().contains("hello"));
        assert!(entry.get("space").is_some());
        assert!(entry.get("type").is_some());
        assert!(entry.get("category").is_some());
        assert!(entry.get("tags").is_some());
    }

}
