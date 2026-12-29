//! Generates social preview images from the themes, keeping drawn cards in
//! the project's card store.
//!
//! The build works out each card's input; a card the store has is copied
//! into the output, and the others are drawn and stored. The drawing, and
//! with it the decoding of covers and the site icon, happens in the confined
//! compiler worker. A card that cannot be drawn fails the build, naming the
//! card. A cover is drawn only when it names a file of the card's own space,
//! of a space the build shows to everyone, by a plain file name, or in the
//! metadata folder, and
//! `/media` would serve that file to an anonymous reader
//! (`crate::media_read`); any other cover is left out, as a missing one is,
//! with a logged warning. An icon that cannot be read is left out of every
//! card with one warning, which this module returns rather than logs.

mod card_cache;

use crate::compiler_process::raster::{CardOutcome, CardRequest, CardText};
use crate::compiler_process::supervisor::{CancelSignal, CompilerService};
use crate::compiler_process::{CARD_PERMITS, CompileError, MAX_STORED_IMAGE_BYTES};
use crate::media_read::{MediaFacts, ResolveError, ResolvedMedia};
use anyhow::Result;
use card_cache::{CardStore, ImageHash, Lookup, card_key};
use sakka_content::content::graph::ContentGraph;
use sakka_content::content::graph::type_prefix;
use sakka_content::content::space_visibility::SpaceVisibility;
use sakka_content::media_scope::{CoverSource, cover_source, scoped_prefix};
use sakka_content::render::library_media::{LibraryFacts, parse_focal_css};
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
    OnDisk(ResolvedMedia),
    Refused,
}

/// Effective card colours after template exclusions. Drawing must never
/// reread a theme that a writer may have replaced since rendering.
pub(super) struct CardColors(HashMap<String, og::ThemeColors>);

impl CardColors {
    pub(super) fn capture(graph: &ContentGraph, themes: &Path) -> Self {
        let default = graph.config().theme();
        let mut palettes = HashMap::from([(default.to_owned(), theme_colors(themes, default))]);
        for (_, space) in graph.spaces() {
            let name = card_theme(space.config.theme.as_deref(), default);
            if !palettes.contains_key(name) {
                palettes.insert(name.to_owned(), theme_colors(themes, name));
            }
        }
        Self(palettes)
    }
}

fn card_theme<'a>(assigned: Option<&'a str>, default: &'a str) -> &'a str {
    // An absent override inherits the site theme. Explicit empty and
    // "default" assignments retain the built-in palette.
    sakka_content::config::effective_default_theme(assigned.or(Some(default)))
}

/// Writes the post and space cards and the site card into `output_dir`,
/// copying those the card store in `project_dir` has and drawing the others
/// through `cards`. Returns the site icon warning of this build, if any.
pub(super) fn generate_og_images(
    graph: &ContentGraph,
    colors: &CardColors,
    project_dir: &Path,
    output_dir: &Path,
    cards: &CompilerService,
    cover_rows: &dyn crate::media_read::LoadMediaRows,
    library: &HashMap<String, LibraryFacts>,
) -> Result<Option<String>> {
    let config = graph.config();

    let site_colors = &colors.0[config.theme()];

    // Load site icon if configured; every card shares the one copy, hashed
    // once.
    let media_dir = project_dir.join("media");
    let icon = config.icon.as_ref().map_or(CardImage::Missing, |name| {
        read_card_image(&media_dir.join(name), MAX_STORED_IMAGE_BYTES)
    });
    let icon_hash = ImageHash::of(&icon);
    let site_title = &config.title;

    let mut cover_names: HashMap<String, HashSet<&str>> = HashMap::new();
    for (cid, _, _) in graph.all_content() {
        if let Some(cover) = graph.content(cid).frontmatter.cover.as_deref()
            && !cover.is_empty()
        {
            let (category, _) = graph.parent_category(cid);
            let (_, space) = graph.parent_space_of_category(category);
            cover_names
                .entry(cover.to_owned())
                .or_default()
                .insert(&space.slug);
        }
    }
    for (_, space) in graph.spaces() {
        if let Some(cover) = space.config.cover.as_deref()
            && !cover.is_empty()
        {
            cover_names
                .entry(cover.to_owned())
                .or_default()
                .insert(&space.slug);
        }
    }

    // Check requested source scopes before resolving any cover paths.
    let mut scope_names: HashSet<String> = cover_names
        .keys()
        .filter_map(|name| scoped_prefix(name).map(str::to_owned))
        .collect();
    let mut requested_scopes: Vec<_> = scope_names.iter().cloned().collect();
    requested_scopes.sort();
    let source_facts = CardFacts::new(graph, cover_rows.load(&[], &requested_scopes)?);

    // The media folder is canonicalized once per build, not once per cover.
    let media_root = if cover_names.is_empty() {
        None
    } else {
        match crate::media_read::canonical_root(&media_dir) {
            Ok(root) => Some(root),
            Err(ResolveError::Io(error)) => {
                tracing::warn!(%error, "could not resolve the media folder");
                None
            }
            Err(_) => None,
        }
    };
    let mut spellings = HashMap::with_capacity(cover_names.len());
    let mut candidate_names = HashSet::new();
    for (name, page_spaces) in cover_names {
        let spelling = resolve_cover(
            &name,
            &page_spaces,
            &source_facts,
            |name| match &media_root {
                Some(root) => crate::media_read::resolve_in(root, name),
                None => Err(ResolveError::NotFound),
            },
        );
        if let Spelling::OnDisk(resolved) = &spelling {
            if let Some(scope) = scoped_prefix(&resolved.name) {
                scope_names.insert(scope.to_owned());
            }
            candidate_names.extend(sakka_content::media_scope::canonical_filename_for_variant(
                &resolved.name,
            ));
        }
        spellings.insert(name, spelling);
    }
    let mut candidate_names: Vec<_> = candidate_names.into_iter().collect();
    candidate_names.sort();
    let mut scope_names: Vec<_> = scope_names.into_iter().collect();
    scope_names.sort();
    let facts = CardFacts::new(graph, cover_rows.load(&candidate_names, &scope_names)?);

    // Each cover is read and hashed once: several cards can share one file.
    let mut cover_cache: HashMap<PathBuf, (CardImage, ImageHash)> = HashMap::new();
    let mut new_card = |kind: CardKind,
                        out_file,
                        mut text: CardText,
                        page_space: &str,
                        cover: Option<&String>,
                        cover_focal: Option<&str>| {
        let (cover, cover_hash, library_focal) = card_cover(
            cover.map(String::as_str),
            page_space,
            kind.page(),
            &spellings,
            &facts,
            &mut cover_cache,
            library,
        );
        text.cover_focal = matches!(&cover, CardImage::Read(_))
            .then(|| cover_focal.and_then(parse_focal_css).or(library_focal))
            .flatten();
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
            bg: site_colors.bg.clone(),
            fg: site_colors.fg.clone(),
            accent: site_colors.accent.clone(),
            cover_focal: None,
        };
        let out_file = output_dir.join(&route).join("og-image.png");
        all_cards.push(new_card(
            CardKind::Post(route),
            out_file,
            text,
            &space.slug,
            data.frontmatter.cover.as_ref(),
            None,
        ));
    }

    // ── Per-space identity cards ───────────────────────────────────────────
    for (_, space) in graph.spaces() {
        let name = card_theme(space.config.theme.as_deref(), config.theme());
        let colors_for_space = &colors.0[name];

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
            cover_focal: None,
        };
        let out_file = output_dir.join(&route).join("og-image.png");
        all_cards.push(new_card(
            CardKind::Space(route),
            out_file,
            text,
            &space.slug,
            space.config.cover.as_ref(),
            space.config.cover_focal.as_deref(),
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
        bg: site_colors.bg.clone(),
        fg: site_colors.fg.clone(),
        accent: site_colors.accent.clone(),
        cover_focal: None,
    };
    all_cards.push(new_card(
        CardKind::Site,
        output_dir.join("og-image.png"),
        text,
        "",
        None,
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

/// Reject unusable cover names without consulting the filesystem.
fn resolve_cover(
    name: &str,
    page_spaces: &HashSet<&str>,
    facts: &CardFacts,
    resolve: impl FnOnce(&str) -> Result<ResolvedMedia, ResolveError>,
) -> Spelling {
    if crate::media_read::validate_name(name).is_err()
        || !page_spaces
            .iter()
            .any(|page_space| source_allowed(name, page_space, facts))
    {
        return Spelling::Refused;
    }
    match resolve(name) {
        Ok(resolved) => Spelling::OnDisk(resolved),
        Err(ResolveError::InvalidName) => Spelling::Refused,
        Err(ResolveError::NotFound) => Spelling::Missing,
        Err(ResolveError::Io(error)) => {
            tracing::warn!(%error, cover = name, "could not resolve cover file");
            Spelling::Missing
        }
    }
}

/// A cover is from a permitted source and names a file that the anonymous
/// card reader can open.
fn cover_allowed(
    name: &str,
    page_space: &str,
    resolved: &ResolvedMedia,
    facts: &CardFacts,
) -> bool {
    source_allowed(name, page_space, facts)
        && crate::media_read::media_read(&resolved.name, facts).is_public()
}

fn source_allowed(name: &str, page_space: &str, facts: &CardFacts) -> bool {
    match cover_source(name, page_space) {
        CoverSource::OwnSpace | CoverSource::PlainName | CoverSource::Meta => true,
        CoverSource::OtherSpace(space) => facts
            .space_visibility(space)
            .is_some_and(|visibility| visibility.is_readable_without_role()),
        CoverSource::Unusable => false,
    }
}

/// Read only the resolved location of a cover the card reader may open.
fn card_cover(
    cover: Option<&str>,
    page_space: &str,
    page: &str,
    spellings: &HashMap<String, Spelling>,
    facts: &CardFacts,
    cache: &mut HashMap<PathBuf, (CardImage, ImageHash)>,
    library: &HashMap<String, LibraryFacts>,
) -> (CardImage, ImageHash, Option<(u16, u16)>) {
    if let Some(name) = cover
        && let Some(spelling) = spellings.get(name)
    {
        if let Spelling::OnDisk(resolved) = spelling
            && cover_allowed(name, page_space, resolved, facts)
        {
            let (image, hash) = cached_card_image(cache, &resolved.path);
            let focal = sakka_content::media_scope::canonical_filename_for_variant(&resolved.name)
                .iter()
                .find_map(|name| library.get(name).and_then(|facts| facts.focal));
            return (image, hash, focal);
        }
        if !matches!(spelling, Spelling::Missing) {
            tracing::warn!(
                page,
                cover = name,
                "cover left out of the social card: anonymous readers cannot open its file"
            );
        }
    }
    (CardImage::Missing, ImageHash::Missing, None)
}

struct CardFacts {
    spaces: HashMap<String, SpaceVisibility>,
    rows: crate::media_read::LoadedRows,
}

impl CardFacts {
    fn new(graph: &ContentGraph, mut rows: crate::media_read::LoadedRows) -> Self {
        // A standalone build has no stored spaces; use its source config.
        // A database-backed build never falls back for an absent space row.
        let spaces = rows.spaces.take().unwrap_or_else(|| {
            graph
                .spaces()
                .into_iter()
                .map(|(_, space)| (space.slug.clone(), space.config.visibility))
                .collect()
        });
        Self { spaces, rows }
    }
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

/// The resolved cover and its hash, read and hashed once per build.
fn cached_card_image(
    cache: &mut HashMap<PathBuf, (CardImage, ImageHash)>,
    path: &Path,
) -> (CardImage, ImageHash) {
    cache
        .entry(path.to_owned())
        .or_insert_with(|| {
            let image = read_card_image(path, MAX_STORED_IMAGE_BYTES);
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
