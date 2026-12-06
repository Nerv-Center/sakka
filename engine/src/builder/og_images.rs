//! Generates social preview images from the themes, keeping drawn cards in
//! the project's card store.
//!
//! The build works out each card's input; a card the store has is copied
//! into the output, and the others are drawn and stored. The drawing, and
//! with it the decoding of covers and the site icon, happens in the confined
//! compiler worker. A card that cannot be drawn fails the build, naming the
//! card. A cover is drawn only when it names a file of the card's own space,
//! of a space the build shows to everyone, or a plain file name, and
//! `/media` would serve that file to an anonymous reader
//! (`crate::media_read`); any other cover is left out, as a missing one is,
//! with a logged warning. An icon that cannot be read is left out of every
//! card with one warning, which this module returns rather than logs.

mod card_cache;

use crate::compiler_process::raster::{CardOutcome, CardRequest, CardText};
use crate::compiler_process::supervisor::{CancelSignal, CompilerService};
use crate::compiler_process::{CARD_PERMITS, CompileError, MAX_STORED_IMAGE_BYTES};
use anyhow::Result;
use card_cache::{CardStore, ImageHash, Lookup, card_key};
use sakka_content::content::graph::ContentGraph;
use sakka_content::content::graph::type_prefix;
use sakka_content::content::space_visibility::SpaceVisibility;
use sakka_content::media_scope::{CoverSource, cover_source};
use sakka_content::render::og;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The tags a post card shows at most; the rest are not sent to the worker.
const CARD_TAGS: usize = 4;

/// Which card a [`Card`] is, as a failure names it.
enum CardKind {
    /// A post, by its route.
    Post(String),
    /// A space, by its route.
    Space(String),
    Site,
}

impl CardKind {
    fn page(&self) -> &str {
        match self {
            Self::Post(route) | Self::Space(route) => route,
            Self::Site => "site",
        }
    }

    fn failed(&self, reason: String) -> anyhow::Error {
        match self {
            Self::Post(route) => anyhow::anyhow!("social card for post '{route}' failed: {reason}"),
            Self::Space(route) => {
                anyhow::anyhow!("social card for space '{route}' failed: {reason}")
            }
            Self::Site => anyhow::anyhow!("site social card failed: {reason}"),
        }
    }
}

/// One card of the build: what it shows, where it goes and its store key.
struct Card {
    kind: CardKind,
    out_file: PathBuf,
    text: CardText,
    cover: CardImage,
    /// `None` when an image is over the limit: the card is drawn and fails.
    key: Option<String>,
}

enum Spelling {
    Missing,
    OnDisk(String),
    Refused,
}

/// Writes the post and space cards and the site card into `output_dir`,
/// copying those the card store in `project_dir` has and drawing the others
/// through `cards`. Returns the site icon warning of this build, if any.
pub(super) fn generate_og_images(
    graph: &ContentGraph,
    themes_dir: &Path,
    project_dir: &Path,
    output_dir: &Path,
    cards: &CompilerService,
    cover_rows: &dyn crate::media_read::LoadMediaRows,
) -> Result<Option<String>> {
    let config = graph.config();

    // Extract theme colors from the active theme's style.css
    let theme_name = config.theme();
    let colors = theme_colors(themes_dir, theme_name);

    // Load site icon if configured; every card shares the one copy, hashed
    // once.
    let media_dir = project_dir.join("media");
    let icon = config.icon.as_ref().map_or(CardImage::Missing, |name| {
        read_card_image(&media_dir.join(name), MAX_STORED_IMAGE_BYTES)
    });
    let icon_hash = ImageHash::of(&icon);
    let site_title = &config.title;

    let readable_spaces: HashSet<&str> = graph
        .spaces()
        .into_iter()
        .filter(|(_, space)| space.config.visibility.is_readable_without_role())
        .map(|(_, space)| space.slug.as_str())
        .collect();

    let mut cover_names = HashSet::new();
    for (cid, _, _) in graph.all_content() {
        if let Some(cover) = graph.content(cid).frontmatter.cover.as_deref()
            && !cover.is_empty()
        {
            cover_names.insert(cover.to_owned());
        }
    }
    for (_, space) in graph.spaces() {
        if let Some(cover) = space.config.cover.as_deref()
            && !cover.is_empty()
        {
            cover_names.insert(cover.to_owned());
        }
    }

    let media_root = std::fs::canonicalize(&media_dir).ok();
    let mut spellings = HashMap::with_capacity(cover_names.len());
    let mut candidate_names = HashSet::new();
    for name in cover_names {
        let spelling = match std::fs::canonicalize(media_dir.join(&name)) {
            Err(_) => Spelling::Missing,
            Ok(file) => match media_root.as_deref() {
                Some(root) => match crate::media_read::name_on_disk(root, &file) {
                    Ok(name) => {
                        candidate_names.extend(
                            sakka_content::media_scope::canonical_filename_for_variant(&name),
                        );
                        Spelling::OnDisk(name)
                    }
                    Err(_) => Spelling::Refused,
                },
                None => Spelling::Refused,
            },
        };
        spellings.insert(name, spelling);
    }
    let mut candidate_names: Vec<_> = candidate_names.into_iter().collect();
    candidate_names.sort();
    let loaded_rows = cover_rows.load(&candidate_names)?;
    let facts = CardFacts {
        spaces: graph
            .spaces()
            .into_iter()
            .map(|(_, space)| (space.slug.clone(), space.config.visibility))
            .collect(),
        rows: loaded_rows,
    };

    // Each cover is read and hashed once: several cards can share one file.
    let mut cover_cache: HashMap<String, (CardImage, ImageHash)> = HashMap::new();
    let mut new_card =
        |kind: CardKind, out_file, text, page_space: &str, cover: Option<&String>| {
            let cover = cover.filter(|name| {
                let spelling = spellings.get(*name).unwrap_or(&Spelling::Missing);
                let allowed = cover_allowed(name, page_space, &readable_spaces, spelling, &facts);
                if !allowed && !matches!(spelling, Spelling::Missing) {
                    tracing::warn!(
                        page = kind.page(),
                        cover = name.as_str(),
                        "cover left out of the social card: anonymous readers cannot open its file"
                    );
                }
                allowed
            });
            let (cover, cover_hash) = cover
                .map_or((CardImage::Missing, ImageHash::Missing), |name| {
                    cached_card_image(&mut cover_cache, &media_dir, name)
                });
            let key = card_key(&text, &icon_hash, &cover_hash);
            Card {
                kind,
                out_file,
                text,
                cover,
                key,
            }
        };

    let mut all_cards = Vec::new();
    for (cid, _, _) in graph.all_content() {
        let data = graph.content(cid);
        let (cat_id, cat) = graph.parent_category(cid);
        let (_, space) = graph.parent_space_of_category(cat_id);
        let route = format!(
            "{}/{}/{}/{}",
            type_prefix(&space.config.space_type),
            space.slug,
            cat.slug,
            data.slug,
        );
        let text = CardText {
            site_card: false,
            site_title: site_title.clone(),
            title: data.frontmatter.title.clone(),
            summary: data.frontmatter.summary.clone().unwrap_or_default(),
            space_name: space.config.name.clone(),
            category_name: cat.config.name.clone(),
            date: data.frontmatter.date.clone(),
            tags: data
                .frontmatter
                .tags
                .iter()
                .take(CARD_TAGS)
                .cloned()
                .collect(),
            bg: colors.bg.clone(),
            fg: colors.fg.clone(),
            accent: colors.accent.clone(),
        };
        let out_file = output_dir.join(&route).join("og-image.png");
        all_cards.push(new_card(
            CardKind::Post(route),
            out_file,
            text,
            &space.slug,
            data.frontmatter.cover.as_ref(),
        ));
    }

    // ── Per-space identity cards ───────────────────────────────────────────
    // One og:card per space — colors come from the space's effective theme
    // (cached per theme slug); cover (if any) composites under the title-card.
    let mut space_theme_colors: HashMap<String, og::ThemeColors> = HashMap::new();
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

        let route = format!("{}/{}", type_prefix(&space.config.space_type), space.slug);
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
        let out_file = output_dir.join(&route).join("og-image.png");
        all_cards.push(new_card(
            CardKind::Space(route),
            out_file,
            text,
            &space.slug,
            space.config.cover.as_ref(),
        ));
    }

    // The site card has no cover.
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
    all_cards.push(new_card(
        CardKind::Site,
        output_dir.join("og-image.png"),
        text,
        "",
        None,
    ));

    // Held from the first lookup until pruning; without it every card is
    // drawn.
    let mut store = CardStore::open(project_dir);
    let mut icon_warning: Option<String> = None;
    let mut to_draw: Vec<&Card> = Vec::new();
    let mut copied = 0usize;
    for card in &all_cards {
        let hit = match (&mut store, &card.key) {
            (Some(store), Some(key)) => store.copy(key, &card.out_file),
            _ => Lookup::Miss,
        };
        match hit {
            Lookup::Hit { warning } => {
                icon_warning = icon_warning.or(warning);
                copied += 1;
            }
            Lookup::Miss => to_draw.push(card),
        }
    }

    // At most CARD_PERMITS cards are in flight; a failed card stops the build
    // once the other card of its batch is back.
    for batch in to_draw.chunks(CARD_PERMITS) {
        let drawn = std::thread::scope(|scope| -> Result<Vec<_>> {
            let mut jobs = Vec::with_capacity(batch.len());
            let icon = &icon;
            for card in batch {
                jobs.push(
                    std::thread::Builder::new()
                        .name("build-card".into())
                        .spawn_scoped(scope, move || {
                            draw_card(cards, card.text.clone(), icon, &card.cover)
                        })?,
                );
            }
            jobs.into_iter()
                .map(|job| {
                    job.join()
                        .map_err(|_| anyhow::anyhow!("Social card supervisor panicked"))
                })
                .collect()
        })?;
        for (card, result) in batch.iter().zip(drawn) {
            let (png, warning) = result.map_err(|reason| card.kind.failed(reason))?;
            if let Some(dir) = card.out_file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&card.out_file, &png)?;
            if let (Some(store), Some(key)) = (&mut store, &card.key) {
                store.store(key, &png, warning.as_deref());
            }
            icon_warning = icon_warning.or(warning);
        }
    }
    if let Some(store) = store {
        store.prune();
    }

    let generated = to_draw.len();
    println!(
        "  Generated {} social card{}, {} from the cache",
        generated,
        if generated == 1 { "" } else { "s" },
        copied,
    );

    Ok(icon_warning)
}

/// A cover is from a permitted source and names a file that the anonymous
/// card reader can open. A missing file is left out without a warning.
fn cover_allowed(
    name: &str,
    page_space: &str,
    readable_spaces: &HashSet<&str>,
    spelling: &Spelling,
    facts: &CardFacts,
) -> bool {
    let source_allowed = match cover_source(name, page_space) {
        CoverSource::OwnSpace | CoverSource::PlainName => true,
        CoverSource::OtherSpace(space) => readable_spaces.contains(space),
        CoverSource::Unusable => false,
    };
    if !source_allowed {
        return false;
    }
    match spelling {
        Spelling::Missing => false,
        Spelling::OnDisk(spelling) => crate::media_read::media_read(spelling, facts).is_public(),
        Spelling::Refused => false,
    }
}

struct CardFacts {
    spaces: HashMap<String, SpaceVisibility>,
    rows: crate::media_read::LoadedRows,
}

impl crate::media_read::MediaFacts for CardFacts {
    fn space_visibility(&self, slug: &str) -> Option<SpaceVisibility> {
        self.spaces.get(slug).copied()
    }

    fn read_blocked(&self, name: &str) -> bool {
        self.rows.blocked.contains(name)
    }

    fn row(&self, name: &str) -> Option<crate::media_read::RowFacts> {
        self.rows.rows.get(name).copied()
    }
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

/// The cover `name` from `media_dir` and its hash, read and hashed once per
/// build.
fn cached_card_image(
    cache: &mut HashMap<String, (CardImage, ImageHash)>,
    media_dir: &Path,
    name: &str,
) -> (CardImage, ImageHash) {
    cache
        .entry(name.to_owned())
        .or_insert_with(|| {
            let image = read_card_image(&media_dir.join(name), MAX_STORED_IMAGE_BYTES);
            let hash = ImageHash::of(&image);
            (image, hash)
        })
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
