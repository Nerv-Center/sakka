//! Generates social preview images using the existing build cache and themes.

use crate::cache::BuildCache;
use crate::cache::multi_hash;
use anyhow::Result;
use rayon::prelude::*;
use sakka_content::content::graph::ContentGraph;
use sakka_content::content::graph::type_prefix;
use sakka_content::render::og;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

pub(super) fn generate_og_images(
    graph: &ContentGraph,
    themes_dir: &Path,
    project_dir: &Path,
    output_dir: &Path,
    cache: &mut BuildCache,
) -> Result<()> {
    let config = graph.config();

    // Extract theme colors from the active theme's style.css
    let theme_name = config.theme();
    let colors = theme_colors(themes_dir, theme_name);

    // Load site icon if configured
    let media_dir = project_dir.join("media");
    let icon_data = config
        .icon
        .as_ref()
        .and_then(|name| std::fs::read(media_dir.join(name)).ok());
    let icon_ref = icon_data.as_deref();

    // Global inputs that affect all OG images
    let colors_hash_input = format!(
        "{}\0{}\0{}\0{}",
        colors.bg,
        colors.fg,
        colors.accent,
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

            let cover_bytes = data
                .frontmatter
                .cover
                .as_ref()
                .map(|name| {
                    Arc::clone(cover_cache.entry(name.clone()).or_insert_with(|| {
                        Arc::new(std::fs::read(media_dir.join(name)).unwrap_or_default())
                    }))
                })
                .filter(|b| !b.is_empty());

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
                return Err(e);
            }
        }
    }

    // ── Per-space identity cards ───────────────────────────────────────────
    // One og:card per space — colors come from the space's effective theme
    // (cached per theme slug); cover (if any) composites under the title-card.
    let mut space_theme_colors: HashMap<String, og::ThemeColors> = HashMap::new();
    let mut spaces_generated = 0usize;
    for (_space_id, space) in graph.spaces() {
        let theme_name = space
            .config
            .theme
            .as_deref()
            .unwrap_or_else(|| config.theme());
        // Normalize the "default"/"" sentinels to the built-in theme so we never
        // build a bogus themes/""/style.css path (→ wrong-color fallback).
        let theme_name = if theme_name.is_empty() || theme_name == "default" {
            "vanilla-base"
        } else {
            theme_name
        };
        let colors_for_space = space_theme_colors
            .entry(theme_name.to_string())
            .or_insert_with(|| theme_colors(themes_dir, theme_name));

        let prefix = type_prefix(&space.config.space_type);
        let cover_bytes = space
            .config
            .cover
            .as_ref()
            .map(|name| {
                Arc::clone(cover_cache.entry(name.clone()).or_insert_with(|| {
                    Arc::new(std::fs::read(media_dir.join(name)).unwrap_or_default())
                }))
            })
            .filter(|b| !b.is_empty());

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
            Err(e) => return Err(e),
        }
    }

    // Site-level default card (always regenerated — cheap, no cover image)
    let site_desc = config.description.as_deref().unwrap_or("");
    match og::generate_site_card(site_title, site_desc, &colors, icon_ref) {
        Ok(png) => {
            std::fs::write(output_dir.join("og-image.png"), png)?;
        }
        Err(e) => {
            return Err(e);
        }
    }

    let generated = (posts.len() + 1).saturating_sub(skipped) + spaces_generated;
    println!(
        "  Generated {} social card{}",
        generated,
        if generated == 1 { "" } else { "s" }
    );

    Ok(())
}

/// The OG image colours of `theme`: each from its tokens, as the build emits
/// them, else from the stylesheet it publishes, which for a theme with no
/// `static/style.css` of its own is its nearest ancestor's.
fn theme_colors(themes_dir: &Path, theme: &str) -> og::ThemeColors {
    let css = sakka_content::render::theme_css::read_published_style(themes_dir, theme);
    // A token file that cannot be read aborts publication where the stylesheet
    // is written; a social card alone does not need to fail for it.
    let tokens = super::assets::theme_token_css(themes_dir, theme).unwrap_or_else(|error| {
        tracing::warn!("reading tokens of theme {theme}: {error:#}");
        None
    });
    og::theme_colors_with_tokens(tokens.as_deref(), &css.unwrap_or_default())
}

#[cfg(test)]
mod tests;
