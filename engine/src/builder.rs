use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use rayon::prelude::*;

use crate::cache::{BuildCache, multi_hash};
use sakka_content::compiler::typst_compiler::{
    compile_typst, load_lib_files, default_spoiler_labels_json,
};
use sakka_content::config::SiteConfig;
use sakka_content::content::graph::{type_prefix, ContentGraph, ContentId};
use sakka_content::render::feed;
use sakka_content::render::og;
use sakka_content::render::pages;
use sakka_content::render::sitemap;
use sakka_content::render::templates::TemplateEngine;

pub fn build(
    project_dir: &Path,
    output_dir: &Path,
    include_drafts: bool,
    overrides: &sakka_db::settings::SiteOverrides,
    spoiler_labels_json: &str,
    home_sections: &str,
    // If `Some(secret)`, canary tokens are injected into every HTML page.
    canary_secret: Option<&str>,
) -> Result<()> {
    let mut config = SiteConfig::load(project_dir)?;
    config.apply_overrides(overrides);
    let content_dir = project_dir.join("content");
    let themes_dir = project_dir.join("themes");
    let lib_sources = load_lib_files(project_dir);
    let per_page = config.per_page();
    let hooks = config.hooks.clone();
    let media_base = config.media.base_url();

    // Pre-build hooks
    run_hooks(&hooks.pre_build, "pre_build", project_dir)?;

    println!("Loading content...");
    let mut graph = ContentGraph::load(&content_dir, config, include_drafts)?;

    // Load build cache for incremental compilation
    let mut cache = BuildCache::load(project_dir);

    // Collect work list first (immutable), then compile (mutable)
    let work: Vec<_> = graph
        .all_content()
        .into_iter()
        .map(|(cid, _, _)| {
            let cache_key = graph.cache_key(cid);
            // Include spoiler_labels_json and media_base in the hash so
            // config changes invalidate cached posts and force recompilation.
            let hash = multi_hash(&[
                spoiler_labels_json,
                &media_base,
                &graph.content(cid).typst_body,
            ]);
            (cid, cache_key, hash)
        })
        .collect();

    // Phase 1: resolve cache hits serially (fast HashMap lookups).
    let mut to_compile = Vec::new();
    let mut cached_hits = 0;

    for (cid, cache_key, hash) in &work {
        if let Some(html) = cache.get(cache_key, *hash) {
            graph.set_compiled_html(*cid, html.to_string());
            cached_hits += 1;
        } else {
            let body = graph.content(*cid).typst_body.clone();
            to_compile.push((*cid, cache_key.clone(), *hash, body));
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
        .map(|(cid, cache_key, _hash, body)| {
            let result = compile_typst(body, &lib_sources, spoiler_labels_json, &media_base);
            (*cid, cache_key.clone(), result)
        })
        .collect();

    // Phase 3: apply results serially (graph + cache mutations).
    let mut compiled = 0;
    let mut errors = 0;

    for (i, (cid, cache_key, result)) in results.into_iter().enumerate() {
        let hash = to_compile[i].2;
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
    // with real URLs now that the full content graph is built. This runs over
    // all compiled HTML (cached and freshly compiled) on every build so that
    // a slug rename or new page is always reflected without invalidating the cache.
    // Also extracts wikilink targets to create References edges in the graph.
    println!("Resolving wikilinks...");
    let wl_ids: Vec<_> = graph.all_content().into_iter().map(|(cid, _, _)| cid).collect();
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

    println!("Loading templates...");
    let theme_names = graph.unique_themes();
    let templates = TemplateEngine::load(&themes_dir, &theme_names)?;

    // Clean and create output directory
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)
            .with_context(|| format!("Failed to clean output dir: {}", output_dir.display()))?;
    }
    std::fs::create_dir_all(output_dir)?;

    println!("Rendering pages...");

    // Admin bar + canary injection closure — captures config values once
    let base_url = graph.config().base_url.as_str();
    let bar_style = graph.config().admin_bar_style.as_deref().unwrap_or("floating");
    let canary = canary_secret.map(|s| s.to_string());
    let bar = |html: &str, edit: Option<&str>, admin: Option<&str>, page_path: &str| -> String {
        let mut out = inject_admin_bar(html, base_url, bar_style, edit, admin);
        #[cfg(feature = "serve")]
        if let Some(ref secret) = canary {
            out = crate::crawlers::inject_canary(&out, secret, page_path);
        }
        out
    };

    // Home page
    let home_html = pages::render_home(&templates, &graph, home_sections)?;
    std::fs::write(output_dir.join("index.html"), bar(&home_html, None, None, "/"))?;

    // 404 page
    let not_found_html = pages::render_404(&templates, &graph)?;
    std::fs::write(output_dir.join("404.html"), bar(&not_found_html, None, None, "/404"))?;

    // Directory pages (only rendered when spaces of that type exist)
    if let Ok(html) = pages::render_blogs_directory(&templates, &graph) {
        let dir = output_dir.join("blogs");
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("index.html"), bar(&html, None, None, "/blogs"))?;
    }
    if let Ok(html) = pages::render_wikis_directory(&templates, &graph) {
        let dir = output_dir.join("wikis");
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("index.html"), bar(&html, None, None, "/wikis"))?;
    }
    if let Ok(html) = pages::render_notes_directory(&templates, &graph) {
        let dir = output_dir.join("notes");
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("index.html"), bar(&html, None, None, "/notes"))?;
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
        let index_html = pages::render_space_index(&templates, &graph, sub_id)?;
        std::fs::write(space_dir.join("index.html"), bar(&index_html, None, Some(&admin), &space_path))?;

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
    let default_theme = graph.config().theme();
    for theme_name in &theme_names {
        let static_dir = themes_dir.join(theme_name).join("static");
        if static_dir.exists() {
            // Per-theme namespaced path
            let out_themed = output_dir
                .join("static")
                .join("themes")
                .join(theme_name);
            copy_dir_recursive(&static_dir, &out_themed)?;

            // Default theme also copies to /static/ root for backward compat
            if *theme_name == default_theme {
                let out_static = output_dir.join("static");
                copy_dir_recursive(&static_dir, &out_static)?;
            }

            // Auto-generate @font-face rules from font files and inject into
            // the output style.css.  This means themes never need hardcoded
            // @font-face blocks — just drop a .woff2 in static/fonts/.
            inject_font_faces(&out_themed);
            if *theme_name == default_theme {
                inject_font_faces(&output_dir.join("static"));
            }
        }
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

    Ok(())
}

// ── Admin bar injection ─────────────────────────────────────────────
// The admin bar is a framework concern, not a theme concern.  We inject
// its markup into every rendered page so custom themes get it for free.

/// Static HTML for both admin bar variants (floating + strip).
/// The JS (`admin-bar.js`) reads meta tags to decide which one to show.
const ADMIN_BAR_HTML: &str = r##"
<!-- Admin bar: floating variant -->
<div id="sakka-bar-floating" class="sakka-bar sakka-bar--floating" hidden>
    <div class="sakka-bar-panel">
        <div class="sakka-bar-section-label">Admin</div>
        <nav class="sakka-bar-nav">
            <a href="/_kanri/editor/" class="primary sakka-bar-edit-link">
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M11 4H4a2 2 0 00-2 2v14a2 2 0 002 2h14a2 2 0 002-2v-7"/><path d="M18.5 2.5a2.121 2.121 0 013 3L12 15l-4 1 1-4 9.5-9.5z"/></svg>
                Edit this page
            </a>
            <a href="/_kanri/" class="sakka-bar-dashboard-link">
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M3 9l9-7 9 7v11a2 2 0 01-2 2H5a2 2 0 01-2-2z"/><polyline points="9 22 9 12 15 12 15 22"/></svg>
                Dashboard
            </a>
        </nav>
        <div class="sakka-bar-divider"></div>
        <div class="sakka-bar-section-label">Reader</div>
        <div class="sakka-bar-reader-row">
            <span class="label">Font</span>
            <div class="sakka-bar-reader-toggle" data-setting="font">
                <button class="active" data-val="sans">Sans</button>
                <button data-val="serif">Serif</button>
            </div>
        </div>
        <div class="sakka-bar-reader-row">
            <span class="label">Size</span>
            <div class="sakka-bar-reader-toggle" data-setting="fontsize">
                <button data-val="small" style="font-size:0.7em">A</button>
                <button class="active" data-val="medium">A</button>
                <button data-val="large" style="font-size:1.1em">A</button>
            </div>
        </div>
        <div class="sakka-bar-reader-row">
            <span class="label">Width</span>
            <div class="sakka-bar-reader-toggle" data-setting="width">
                <button data-val="narrow">Narrow</button>
                <button class="active" data-val="normal">Normal</button>
                <button data-val="wide">Wide</button>
            </div>
        </div>
        <div class="sakka-bar-divider"></div>
        <div class="sakka-bar-section-label">Bar Style</div>
        <div class="sakka-bar-reader-row">
            <span class="label">Style</span>
            <div class="sakka-bar-reader-toggle sakka-bar-style-toggle" data-setting="bar-style">
                <button class="active" data-val="floating">Float</button>
                <button data-val="strip">Strip</button>
            </div>
        </div>
        <div class="sakka-bar-divider"></div>
        <div class="sakka-bar-footer">
            <span class="sakka-bar-user">admin</span>
            <button class="sakka-bar-rebuild" title="Rebuild site">
                <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><polyline points="23 4 23 10 17 10"/><path d="M20.49 15a9 9 0 11-2.12-9.36L23 10"/></svg>
                Rebuild
            </button>
        </div>
    </div>
    <button class="sakka-bar-toggle" aria-label="Admin menu" aria-expanded="false" title="Admin">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M3 9l9-7 9 7v11a2 2 0 01-2 2H5a2 2 0 01-2-2z"/><polyline points="9 22 9 12 15 12 15 22"/></svg>
    </button>
</div>
<!-- Admin bar: strip variant -->
<div id="sakka-bar-strip" class="sakka-bar sakka-bar--strip" hidden>
    <a href="/_kanri/" class="sakka-bar-brand">
        <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><path d="M3 9l9-7 9 7v11a2 2 0 01-2 2H5a2 2 0 01-2-2z"/><polyline points="9 22 9 12 15 12 15 22"/></svg>
        Sakka
    </a>
    <a href="/_kanri/" class="sakka-bar-edit">
        <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><path d="M11 4H4a2 2 0 00-2 2v14a2 2 0 002 2h14a2 2 0 002-2v-7"/><path d="M18.5 2.5a2.121 2.121 0 013 3L12 15l-4 1 1-4 9.5-9.5z"/></svg>
        <span class="sakka-bar-edit-text">Edit</span>
    </a>
    <button class="sakka-bar-rebuild" title="Rebuild site">
        <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><polyline points="23 4 23 10 17 10"/><path d="M20.49 15a9 9 0 11-2.12-9.36L23 10"/></svg>
        Rebuild
    </button>
    <div class="sakka-bar-spacer"></div>
    <div class="sakka-bar-reader-dropdown">
        <button class="sakka-bar-reader-btn">
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7V4h16v3"/><path d="M9 20h6"/><path d="M12 4v16"/></svg>
            Reader
        </button>
        <div class="sakka-bar-reader-panel">
            <div class="sakka-bar-reader-row">
                <span class="label">Font</span>
                <div class="sakka-bar-reader-toggle" data-setting="font">
                    <button class="active" data-val="sans">Sans</button>
                    <button data-val="serif">Serif</button>
                </div>
            </div>
            <div class="sakka-bar-reader-row">
                <span class="label">Size</span>
                <div class="sakka-bar-reader-toggle" data-setting="fontsize">
                    <button data-val="small" style="font-size:0.7em">A</button>
                    <button class="active" data-val="medium">A</button>
                    <button data-val="large" style="font-size:1.1em">A</button>
                </div>
            </div>
            <div class="sakka-bar-reader-row">
                <span class="label">Width</span>
                <div class="sakka-bar-reader-toggle" data-setting="width">
                    <button data-val="narrow">Narrow</button>
                    <button class="active" data-val="normal">Normal</button>
                    <button data-val="wide">Wide</button>
                </div>
            </div>
        </div>
    </div>
    <div class="sakka-bar-sep"></div>
    <span class="sakka-bar-user">admin</span>
</div>
"##;

/// Inject admin bar meta tags (before `</head>`) and HTML + script (before
/// `</body>`) into rendered page HTML.  This runs at the engine level so
/// every theme gets the admin bar automatically.
fn inject_admin_bar(
    html: &str,
    base_url: &str,
    admin_bar_style: &str,
    edit_path: Option<&str>,
    admin_path: Option<&str>,
) -> String {
    // Build <head> injection: meta tags + CSS
    let mut head_inject = format!(
        r#"    <meta name="sakka-bar-style" content="{}">
"#,
        admin_bar_style,
    );
    if let Some(ep) = edit_path {
        head_inject.push_str(&format!(
            r#"    <meta name="sakka-edit" content="{}">
"#,
            ep,
        ));
    }
    if let Some(ap) = admin_path {
        head_inject.push_str(&format!(
            r#"    <meta name="sakka-admin" content="{}">
"#,
            ap,
        ));
    }
    head_inject.push_str(&format!(
        r#"    <link rel="stylesheet" href="{}/static/admin-bar.css">
"#,
        base_url,
    ));

    // Build </body> injection: bar HTML + JS
    let body_inject = format!(
        r#"{}    <script src="{}/static/admin-bar.js" defer></script>
"#,
        ADMIN_BAR_HTML,
        base_url,
    );

    // Inject before </head> and </body>
    let result = html.replacen("</head>", &format!("{}</head>", head_inject), 1);
    result.replacen("</body>", &format!("{}</body>", body_inject), 1)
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
        remaining = remaining.trim_start_matches(|c: char| c == '\n' || c == '\r');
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
    let theme_name = config.default_theme.as_deref().unwrap_or("default");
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

            let cover_bytes = data.frontmatter.cover.as_ref().and_then(|name| {
                Some(Arc::clone(cover_cache.entry(name.clone()).or_insert_with(|| {
                    Arc::new(std::fs::read(media_dir.join(name)).unwrap_or_default())
                })))
            }).filter(|b| !b.is_empty());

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

    let total = posts.len() + 1;
    println!("  Generated {} social card{}", total - skipped, if total - skipped == 1 { "" } else { "s" });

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
        for (cat_id, _) in graph.categories_of(space_id) {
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
        if let Some(ref title) = opt_title {
            if let Some(tag_close) = rest.find('>') {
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

#[cfg(test)]
mod tests {
    use super::*;
    use sakka_content::config::SiteConfig;
    use std::fs;
    use tempfile::TempDir;

    fn minimal_config() -> SiteConfig {
        SiteConfig {
            title: "Test".into(),
            base_url: "https://example.com".into(),
            description: None,
            default_theme: None,
            api_token_hash: None,
            posts_per_page: None,
            locale: None,
            date_format: None,
            headers: Default::default(),
            git: Default::default(),
            media: Default::default(),
            hooks: Default::default(),
            editor: Default::default(),
            default_license: None,
            icon: None,
            oidc: vec![],
            footer_text: None,
            admin_bar_style: None,
            snippets: vec![],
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
        let graph = ContentGraph::load(tmp.path(), minimal_config(), false).unwrap();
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
        let graph = ContentGraph::load(tmp.path(), minimal_config(), false).unwrap();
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

    // ── inject_admin_bar ──────────────────────────────────────────────

    #[test]
    fn admin_bar_injects_meta_and_scripts() {
        let html = "<html><head><title>Test</title></head><body><p>hi</p></body></html>";
        let result = inject_admin_bar(html, "https://example.com", "floating", None, None);

        assert!(result.contains(r#"name="sakka-bar-style" content="floating""#));
        assert!(result.contains("admin-bar.css"));
        assert!(result.contains("admin-bar.js"));
    }

    #[test]
    fn admin_bar_includes_edit_path_when_present() {
        let html = "<html><head></head><body></body></html>";
        let result = inject_admin_bar(html, "", "floating", Some("/edit/post"), None);

        assert!(result.contains(r#"name="sakka-edit" content="/edit/post""#));
    }

    #[test]
    fn admin_bar_omits_edit_path_when_none() {
        let html = "<html><head></head><body></body></html>";
        let result = inject_admin_bar(html, "", "floating", None, None);

        assert!(!result.contains("sakka-edit"));
    }

    #[test]
    fn admin_bar_handles_missing_head_body_tags() {
        let html = "<p>No head or body tags</p>";
        let result = inject_admin_bar(html, "", "floating", None, None);

        // Should not panic, just return with injection attempted
        assert!(result.contains("<p>No head or body tags</p>"));
    }
}

/// Async version: loads DB overrides, runs the full build on the blocking
/// thread pool, then appends component CSS vars to the output style.css.
pub async fn build_async(
    project_dir: PathBuf,
    output_dir: PathBuf,
    include_drafts: bool,
    pool: sqlx::SqlitePool,
) -> Result<()> {
    let overrides = sakka_db::settings::get_site_overrides(&pool).await?;
    let spoiler_labels_json = build_spoiler_labels_json(&pool).await;
    let home_sections = sakka_db::settings::home_sections(&pool).await;
    // Read canary secret + policy to decide whether to inject canary tokens
    let policy_str = sakka_db::settings::crawler_policy(&pool).await;
    let policy = crate::crawlers::CrawlerPolicy::from_str_lossy(&policy_str);
    let canary = if crate::crawlers::canary_active(policy) {
        Some(sakka_db::settings::canary_secret(&pool).await)
    } else {
        None
    };
    let out = output_dir.clone();
    tokio::task::spawn_blocking(move || {
        build(&project_dir, &out, include_drafts, &overrides, &spoiler_labels_json, &home_sections, canary.as_deref())
    })
        .await
        .map_err(|e| anyhow::anyhow!("Build task panicked: {}", e))??;

    // Append component CSS vars to output/static/style.css so they override
    // any hardcoded vars without requiring a template change.
    append_component_vars(&output_dir, &pool).await?;
    Ok(())
}

/// Build the spoiler labels JSON from DB settings.
///
/// Priority: custom translations (reveal_translations) > single reveal_label
/// wrapped in {"en": label} > default translations.
async fn build_spoiler_labels_json(pool: &sqlx::SqlitePool) -> String {
    use sakka_db::settings as s;

    // First check for full translations JSON
    if let Ok(Some(json)) = s::get(pool, s::SP_REVEAL_TRANSLATIONS).await {
        if !json.is_empty() && json != "{}" {
            return json;
        }
    }

    // Fall back to single reveal_label wrapped as {"en": label}
    if let Ok(Some(label)) = s::get(pool, s::SP_REVEAL_LABEL).await {
        if !label.is_empty() {
            return serde_json::json!({"en": label}).to_string();
        }
    }

    // Default translations
    default_spoiler_labels_json()
}

/// Read component config from DB and append CSS custom properties to the
/// built static/style.css. Idempotent — safe to call on every build.
pub async fn append_component_vars_pub(output_dir: &Path, pool: &sqlx::SqlitePool) -> Result<()> {
    append_component_vars(output_dir, pool).await
}

async fn append_component_vars(output_dir: &Path, pool: &sqlx::SqlitePool) -> Result<()> {
    use sakka_db::settings as s;
    use crate::api::components::pattern_to_css;

    let blur    = s::get(pool, s::SP_BLUR_AMOUNT).await?
        .unwrap_or_else(|| "10".to_string());
    let bg      = s::get(pool, s::SP_PLACEHOLDER_BG).await?
        .unwrap_or_else(|| "#111111".to_string());
    let fg      = s::get(pool, s::SP_PLACEHOLDER_FG).await?
        .unwrap_or_else(|| "#ffffff".to_string());
    let pattern = s::get(pool, s::SP_PLACEHOLDER_PATTERN).await?
        .unwrap_or_else(|| "none".to_string());
    let image   = s::get(pool, s::SP_PLACEHOLDER_IMAGE).await?
        .unwrap_or_default();
    let placeholder_image = pattern_to_css(&pattern, &image);

    // Carousel vars
    let cr_speed  = s::get(pool, s::CR_TRANSITION_SPEED).await?
        .unwrap_or_else(|| "300".to_string());
    let cr_height = s::get(pool, s::CR_MAX_HEIGHT).await?
        .unwrap_or_else(|| "500".to_string());
    let cr_fit    = s::get(pool, s::CR_OBJECT_FIT).await?
        .unwrap_or_else(|| "contain".to_string());
    let cr_arrows = s::get(pool, s::CR_SHOW_ARROWS).await?
        .unwrap_or_else(|| "true".to_string());
    let cr_dots   = s::get(pool, s::CR_SHOW_DOTS).await?
        .unwrap_or_else(|| "true".to_string());

    // Compare vars
    let cm_color  = s::get(pool, s::CM_HANDLE_COLOR).await?
        .unwrap_or_else(|| "#ffffff".to_string());
    let cm_width  = s::get(pool, s::CM_HANDLE_WIDTH).await?
        .unwrap_or_else(|| "3".to_string());
    let cm_labels = s::get(pool, s::CM_SHOW_LABELS).await?
        .unwrap_or_else(|| "true".to_string());

    // Layout vars
    let max_width = s::layout_max_width(pool).await;
    let sticky_nav = s::layout_sticky_nav(pool).await;
    let grid_min_width = s::layout_grid_min_width(pool).await;

    let mut css = format!(
        "\n/* component + layout vars — auto-generated, do not edit manually */\n\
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
         \t--max-width: {max_width}rem;\n\
         \t--grid-min-width: {grid_min_width}rem;\n\
         }}\n"
    );
    if cr_arrows == "false" {
        css.push_str(".carousel-prev, .carousel-next { display: none !important; }\n");
    }
    if cr_dots == "false" {
        css.push_str(".carousel-dots { display: none !important; }\n");
    }
    if sticky_nav {
        css.push_str(".site-nav { position: sticky; top: 0; z-index: 100; background: var(--bg); }\n");
    }
    if cm_labels == "false" {
        css.push_str(".compare-label { display: none !important; }\n");
    }

    use tokio::io::AsyncWriteExt;

    // Append to the default /static/style.css (backward compat)
    let style_path = output_dir.join("static").join("style.css");
    if style_path.exists() {
        let mut file = tokio::fs::OpenOptions::new()
            .append(true)
            .open(&style_path)
            .await?;
        file.write_all(css.as_bytes()).await?;
    }

    // Also append to each per-theme CSS copy at /static/themes/{name}/style.css
    let themes_static = output_dir.join("static").join("themes");
    if themes_static.exists() {
        if let Ok(entries) = std::fs::read_dir(&themes_static) {
            for entry in entries.flatten() {
                let theme_style = entry.path().join("style.css");
                if theme_style.exists() {
                    let mut file = tokio::fs::OpenOptions::new()
                        .append(true)
                        .open(&theme_style)
                        .await?;
                    file.write_all(css.as_bytes()).await?;
                }
            }
        }
    }
    Ok(())
}
