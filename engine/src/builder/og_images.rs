//! Generates social preview images using the existing build cache and themes.
//!
//! The build decides which cards are stale and writes them; the drawing, and
//! with it the decoding of covers and the site icon, happens in the confined
//! compiler worker. A card that cannot be drawn fails the build, naming the
//! card. An icon that cannot be read is left out of every card with one
//! warning, which this module returns rather than logs.

use crate::cache::BuildCache;
use crate::cache::multi_hash;
use crate::compiler_process::raster::{CardOutcome, CardRequest, CardText};
use crate::compiler_process::supervisor::{CancelSignal, CompilerService};
use crate::compiler_process::{CARD_PERMITS, CompileError, MAX_STORED_IMAGE_BYTES};
use anyhow::Result;
use sakka_content::content::graph::ContentGraph;
use sakka_content::content::graph::type_prefix;
use sakka_content::render::og;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

/// The tags a post card shows at most; the rest are not sent to the worker.
const CARD_TAGS: usize = 4;

/// Draws the stale post and space cards and the site card into `output_dir`
/// through `cards`. Returns the site icon warning of this build, if any.
pub(super) fn generate_og_images(
    graph: &ContentGraph,
    themes_dir: &Path,
    project_dir: &Path,
    output_dir: &Path,
    cache: &mut BuildCache,
    cards: &CompilerService,
) -> Result<Option<String>> {
    let config = graph.config();

    // Extract theme colors from the active theme's style.css
    let theme_name = config.theme();
    let colors = theme_colors(themes_dir, theme_name);

    // Load site icon if configured; every card shares the one copy.
    let media_dir = project_dir.join("media");
    let icon = config.icon.as_ref().map_or(CardImage::Missing, |name| {
        read_card_image(&media_dir.join(name), MAX_STORED_IMAGE_BYTES)
    });
    let mut icon_warning: Option<String> = None;

    // Global inputs that affect all OG images
    let colors_hash_input = format!(
        "{}\0{}\0{}\0{}",
        colors.bg,
        colors.fg,
        colors.accent,
        config.icon.as_deref().unwrap_or(""),
    );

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
        cover: CardImage,
        og_hash: u64,
    }

    let site_title = &config.title;
    // Cache cover image reads: multiple posts can share the same cover file
    let mut cover_cache: HashMap<String, CardImage> = HashMap::new();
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

            let cover = data
                .frontmatter
                .cover
                .as_ref()
                .map_or(CardImage::Missing, |name| {
                    cached_card_image(&mut cover_cache, &media_dir, name)
                });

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
                cover,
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

    // At most CARD_PERMITS cards are in flight; a failed card stops the build
    // once the other card of its batch is back.
    for batch in to_generate.chunks(CARD_PERMITS) {
        let drawn = std::thread::scope(|scope| -> Result<Vec<_>> {
            let mut jobs = Vec::with_capacity(batch.len());
            let icon = &icon;
            for post in batch {
                let text = CardText {
                    site_card: false,
                    site_title: site_title.clone(),
                    title: post.title.clone(),
                    summary: post.summary.clone(),
                    space_name: post.space_name.clone(),
                    category_name: post.category_name.clone(),
                    date: post.date.clone(),
                    tags: post.tags.iter().take(CARD_TAGS).cloned().collect(),
                    bg: colors.bg.clone(),
                    fg: colors.fg.clone(),
                    accent: colors.accent.clone(),
                };
                jobs.push(
                    std::thread::Builder::new()
                        .name("build-card".into())
                        .spawn_scoped(scope, move || draw_card(cards, text, icon, &post.cover))?,
                );
            }
            jobs.into_iter()
                .map(|job| {
                    job.join()
                        .map_err(|_| anyhow::anyhow!("Social card supervisor panicked"))
                })
                .collect()
        })?;
        for (post, result) in batch.iter().zip(drawn) {
            let cache_key = format!(
                "{}/{}/{}/{}",
                post.space_type_prefix, post.space_slug, post.category_slug, post.slug,
            );
            let (png, warning) = result.map_err(|reason| {
                anyhow::anyhow!("social card for post '{cache_key}' failed: {reason}")
            })?;
            icon_warning = icon_warning.or(warning);
            let post_dir = output_dir
                .join(&post.space_type_prefix)
                .join(&post.space_slug)
                .join(&post.category_slug)
                .join(&post.slug);
            std::fs::create_dir_all(&post_dir)?;
            std::fs::write(post_dir.join("og-image.png"), png)?;
            cache.og_hashes.insert(cache_key, post.og_hash);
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
        let cover = space
            .config
            .cover
            .as_ref()
            .map_or(CardImage::Missing, |name| {
                cached_card_image(&mut cover_cache, &media_dir, name)
            });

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

        let text = CardText {
            site_card: false,
            site_title: site_title.clone(),
            title: space.config.name.clone(),
            summary: space.config.description.clone().unwrap_or_default(),
            space_name: String::new(),
            category_name: String::new(),
            date: String::new(),
            tags: Vec::new(),
            bg: colors_for_space.bg.clone(),
            fg: colors_for_space.fg.clone(),
            accent: colors_for_space.accent.clone(),
        };
        let (png, warning) = draw_card(cards, text, &icon, &cover).map_err(|reason| {
            anyhow::anyhow!("social card for space '{cache_key}' failed: {reason}")
        })?;
        icon_warning = icon_warning.or(warning);
        std::fs::create_dir_all(&out_dir)?;
        std::fs::write(&out_file, png)?;
        cache.og_hashes.insert(cache_key, og_hash);
        spaces_generated += 1;
    }

    // The site card has no cover and no cache entry, so every build draws it.
    let text = CardText {
        site_card: true,
        site_title: site_title.clone(),
        title: String::new(),
        summary: config.description.clone().unwrap_or_default(),
        space_name: String::new(),
        category_name: String::new(),
        date: String::new(),
        tags: Vec::new(),
        bg: colors.bg.clone(),
        fg: colors.fg.clone(),
        accent: colors.accent.clone(),
    };
    let (png, warning) = draw_card(cards, text, &icon, &CardImage::Missing)
        .map_err(|reason| anyhow::anyhow!("site social card failed: {reason}"))?;
    icon_warning = icon_warning.or(warning);
    std::fs::write(output_dir.join("og-image.png"), png)?;

    let generated = (posts.len() + 1).saturating_sub(skipped) + spaces_generated;
    println!(
        "  Generated {} social card{}",
        generated,
        if generated == 1 { "" } else { "s" }
    );

    Ok(icon_warning)
}

/// A cover or the site icon as the cards receive it.
#[derive(Clone)]
enum CardImage {
    /// No file, a file that cannot be read, or an empty one: cards are drawn
    /// without it.
    Missing,
    Read(Arc<Vec<u8>>),
    /// Over the card frame limit: a card that needs it fails as an input over
    /// the limit.
    TooLarge,
}

impl CardImage {
    fn bytes(&self) -> std::result::Result<Option<Arc<Vec<u8>>>, CompileError> {
        match self {
            Self::Missing => Ok(None),
            Self::Read(bytes) => Ok(Some(Arc::clone(bytes))),
            Self::TooLarge => Err(CompileError::InputLimit),
        }
    }
}

/// Reads the image at `path`, never more than `limit` bytes of it: a file
/// whose length is over `limit`, or that grows past it while it is read, is
/// [`CardImage::TooLarge`].
fn read_card_image(path: &Path, limit: usize) -> CardImage {
    let Ok(file) = std::fs::File::open(path) else {
        return CardImage::Missing;
    };
    let length = file.metadata().ok().map(|metadata| metadata.len());
    read_card_bytes(file, length, limit)
}

/// Reads a card image of `length` bytes, as its file metadata gives it, from
/// `input`. A length over `limit` is refused without reading.
fn read_card_bytes(input: impl Read, length: Option<u64>, limit: usize) -> CardImage {
    if length.is_some_and(|length| length > limit as u64) {
        return CardImage::TooLarge;
    }
    // At most `limit` here. A file that changed since its length was read is
    // still bounded by `take`; one that grew costs a regrowth.
    let mut bytes = Vec::with_capacity(length.unwrap_or(0) as usize);
    if input
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return CardImage::Missing;
    }
    if bytes.len() > limit {
        CardImage::TooLarge
    } else if bytes.is_empty() {
        CardImage::Missing
    } else {
        CardImage::Read(Arc::new(bytes))
    }
}

/// The cover `name` from `media_dir`, read once per build.
fn cached_card_image(
    cache: &mut HashMap<String, CardImage>,
    media_dir: &Path,
    name: &str,
) -> CardImage {
    cache
        .entry(name.to_owned())
        .or_insert_with(|| read_card_image(&media_dir.join(name), MAX_STORED_IMAGE_BYTES))
        .clone()
}

/// One card from the worker: the PNG and its icon warning, or the reason it
/// was not drawn (an image over the limit, the worker's refusal or the
/// supervisor's error).
fn draw_card(
    cards: &CompilerService,
    text: CardText,
    icon: &CardImage,
    cover: &CardImage,
) -> std::result::Result<(Vec<u8>, Option<String>), String> {
    let request = CardRequest {
        text,
        icon: icon.bytes().map_err(|error| error.to_string())?,
        cover: cover.bytes().map_err(|error| error.to_string())?,
    };
    match cards.render_card(request, CancelSignal::default()) {
        Ok(CardOutcome::Drawn { png, warning }) => Ok((png, warning)),
        Ok(CardOutcome::Refused(reason)) => Err(reason),
        Err(error) => Err(error.to_string()),
    }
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
