//! Theme manifest (`theme.toml`) — a theme's identity, inheritance, and the
//! surface the editor is allowed to adapt.
//!
//! A theme is **base + delta + manifest**: the manifest names the parent it
//! inherits from, points at the DTCG token file holding its values, and
//! declares *which* of those tokens the editor exposes (and how) plus any
//! curated presets. The values live in `tokens.json` (see [`super::tokens`]);
//! this file is the thin "what's editable" contract on top of them.
//!
//! Two entry points with deliberately different strictness:
//! - [`ThemeManifest::load`] is **strict** — a present-but-malformed
//!   `theme.toml` is an error. Use it where validation matters (build-time
//!   identity resolution, untrusted import).
//! - [`super::templates::theme_inherits`] is **lenient** — it only needs the
//!   `inherits` key and treats any failure as "no parent", so a broken
//!   manifest degrades to no-inheritance rather than aborting a lookup.
//!
//! `#[serde(deny_unknown_fields)]` throughout: an imported manifest carrying
//! keys this engine doesn't model is rejected, not silently accepted — the
//! default-deny posture the theme system needs once imports are untrusted.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The default DTCG token filename, relative to the theme directory.
pub const DEFAULT_TOKENS_FILE: &str = "tokens.json";

/// A theme's `theme.toml` — its identity, inheritance, and editable surface.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThemeManifest {
    /// Human-readable theme name. Falls back to the directory name when absent.
    #[serde(default)]
    pub name: Option<String>,

    /// Parent theme this one inherits from (the base in the base + delta
    /// model). Absent for a root theme like `vanilla-base`.
    #[serde(default)]
    pub inherits: Option<String>,

    /// Path to the DTCG token file, relative to the theme directory. Defaults
    /// to `tokens.json` (see [`ThemeManifest::tokens_file`]).
    #[serde(default)]
    pub tokens: Option<String>,

    /// Which tokens the editor exposes and how to render each control. Keys are
    /// dotted token paths (e.g. `color.accent`) matching the token file's
    /// flattened paths. An empty map means "nothing editable".
    #[serde(default)]
    pub editable: BTreeMap<String, EditableToken>,

    /// Curated token bundles the editor offers as one-click presets (e.g. a
    /// theme's three sanctioned palettes).
    #[serde(default)]
    pub presets: Vec<Preset>,

    /// Structural variants the theme exposes as editor toggles — named switches
    /// the theme's own CSS keys off `body[data-<key>="<value>"]`. The editor
    /// flips them (it never authors structure); the theme owns the CSS. Keys are
    /// short variant names (e.g. `chrome`, `prompts`). Empty means the theme has
    /// no toggleable structure.
    #[serde(default)]
    pub structure: BTreeMap<String, StructureVariant>,

    /// The hub-card representation this theme ships.
    #[serde(default)]
    pub card: Option<CardSpec>,

    /// Authoring metadata (author, license, preview image, ...).
    #[serde(default)]
    pub meta: Option<ThemeMeta>,

    /// The theme's default animated background (effect + params), or None.
    #[serde(default)]
    pub background: Option<serde_json::Value>,

    /// The theme's default decoration layers (ordered list), or None.
    #[serde(default)]
    pub decoration: Option<serde_json::Value>,

    /// CSS-extension slot exposure: maps a standard catalog slot id (e.g.
    /// `"card"`) to the CSS selector of this theme's matching container. A theme
    /// exposes a catalog slot for addons by mapping it here; scoped addon CSS is
    /// then bound under that selector (the catalog default is used for slots a
    /// theme doesn't remap). An empty map means the theme exposes no slots.
    #[serde(default)]
    pub slots: BTreeMap<String, String>,

    /// Named CardSpec catalog for the home grid's uniform card styles (`standard`,
    /// `gallery`, `chapter`, `minimal`). Read from `[cards.<name>]` TOML tables;
    /// the generic home partial picks a spec by the section's `card_style` key.
    /// Distinct from the identity `[card]` block — those are per-theme identity
    /// cards that override per-space; these are the home-section-level styles
    /// available to every space that has no per-theme card.
    #[serde(default)]
    pub cards: BTreeMap<String, CardSpec>,

    /// Named SectionSpec catalog for post-section styles (`editorial`, `grid`,
    /// `masonry`, …). Read from `[sections.<name>]` TOML tables; a `posts`
    /// section picks a style by its `section_style` key, and the generic section
    /// partial renders the container + per-post items from the spec's slots. The
    /// arrangement itself lives in the matching `.section--<name>` CSS.
    #[serde(default)]
    pub sections: BTreeMap<String, SectionSpec>,

    /// Named hero styles (`focus`, `carousel`, …). Read from `[heroes.<name>]`; a
    /// `hero` section picks one by `hero_style`, the generic `partials/hero.html`
    /// renders it. The inner layer of the hero (see `hero_decorators`).
    #[serde(default)]
    pub heroes: BTreeMap<String, HeroSpec>,

    /// Named hero decorators (`rune`, …). Read from `[hero_decorators.<name>]`; the
    /// outer chrome layer that frames any hero, picked by a section's `decorator`.
    #[serde(default)]
    pub hero_decorators: BTreeMap<String, HeroDecoratorSpec>,

    /// The theme's layout posture defaults (widths, sticky nav, post meta).
    /// Instance overrides win; absent fields fall to engine builtins.
    #[serde(default)]
    pub layout: Option<LayoutDefaults>,

    /// Theme-shipped component-chrome defaults: component name → key → value
    /// (e.g. `[components.cards] depth = "flat"`). The middle leg of the
    /// chrome cascade: DB per-theme override → these → engine builtins. Open
    /// maps by design — the engine validates values against its component
    /// registry and ignores what it doesn't model.
    #[serde(default)]
    pub components: BTreeMap<String, BTreeMap<String, String>>,
}

/// Theme-shipped layout posture — the theme-default leg of the layout cascade.
/// Every field optional: absent = the engine builtin. (`show_author` is
/// deliberately not part of the vocabulary: no theme renders an author.)
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayoutDefaults {
    #[serde(default)] pub max_width: Option<i64>,
    #[serde(default)] pub sticky_nav: Option<bool>,
    #[serde(default)] pub grid_min_width: Option<i64>,
    /// Zero leaves the grid uncapped; 1–6 sets a responsive upper bound.
    #[serde(default)] pub grid_max_columns: Option<i64>,
    #[serde(default)] pub post_follows_page: Option<bool>,
    #[serde(default)] pub post_width: Option<i64>,
    #[serde(default)] pub toc: Option<String>,
    #[serde(default)] pub show_tags: Option<bool>,
    #[serde(default)] pub show_date: Option<bool>,
}

/// One editable token: which control the editor renders and its constraints.
///
/// The [`control`](EditableToken::control) kind drives which of the optional
/// fields are meaningful — `options` for [`ControlKind::Select`];
/// `min`/`max`/`step` for [`ControlKind::Range`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditableToken {
    /// The control the editor renders for this token.
    pub control: ControlKind,

    /// Optional human label; falls back to the token path when absent.
    #[serde(default)]
    pub label: Option<String>,

    /// For `select`: the allowed values (a curated palette / font-pairing set).
    /// Ignored by other controls.
    #[serde(default)]
    pub options: Vec<String>,

    /// For `range`: inclusive minimum (a CSS dimension string, e.g. `"0"`).
    #[serde(default)]
    pub min: Option<String>,

    /// For `range`: inclusive maximum (a CSS dimension string, e.g. `"24px"`).
    #[serde(default)]
    pub max: Option<String>,

    /// For `range`: step increment (a CSS dimension string, e.g. `"1px"`).
    #[serde(default)]
    pub step: Option<String>,
}

/// One structural variant: a named switch the editor exposes whose value the
/// theme's CSS keys off `body[data-<key>="<value>"]`. Unlike an
/// [`EditableToken`] (which edits a token *value*), a variant flips *structure*
/// the theme owns — window chrome, prompt glyphs, a texture — either on/off
/// (`toggle`) or between a few enumerated treatments (`select`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StructureVariant {
    /// `toggle` (on/off) or `select` (one of `options`).
    pub control: ControlKind,

    /// Optional human label; falls back to the variant key when absent.
    #[serde(default)]
    pub label: Option<String>,

    /// For `select`: the allowed variant values (e.g. `["window", "none"]`).
    #[serde(default)]
    pub options: Vec<String>,

    /// The value when the user hasn't overridden it. Absent resolves to `"on"`,
    /// matching the default-visible `body:not([data-<key>="off"])` CSS
    /// convention, so a forgotten default never silently hides structure.
    #[serde(default)]
    pub default: Option<String>,
}

/// The kind of control the editor renders for an editable token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ControlKind {
    /// A color picker (DTCG `color` tokens).
    Color,
    /// A dropdown constrained to `options` (curated palettes / font pairings).
    Select,
    /// A numeric slider bounded by `min`/`max`/`step` (dimensions).
    Range,
    /// A free-text field (e.g. the `ornament` glyph). The default control when
    /// none is declared — a plain CSS value entry.
    #[default]
    Text,
    /// An on/off switch (boolean-ish enum tokens).
    Toggle,
}

/// A curated bundle of token overrides applied as a single one-click preset.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    /// Display name (e.g. `"Amber"`).
    pub name: String,
    /// Token-path → value overrides this preset applies over the base tokens.
    pub tokens: BTreeMap<String, String>,
}

/// How a theme represents itself as a hub card — pure data, no markup.
///
/// The card is rendered by ONE Sakka-owned generic partial
/// (`partials/cards/card.html`): the theme declares a `style` hook, two
/// decoration toggles, and an ordered list of content [`slots`](CardSpec::slots),
/// and the generic partial emits a flat span per slot. No theme-authored HTML
/// executes — the [`CardSource`] enum is the allowlist of fields a card may
/// surface, so an (eventually untrusted) imported theme can only ever expose
/// the public space fields the enum names.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CardSpec {
    /// CSS hook for this card's look — emitted as `space-card--<style>` on the
    /// card root. A slug validated like a CSS class token (the same charset as a
    /// structure variant value).
    pub style: String,

    /// Emit four corner-decoration spans (`.card-corner--{tl,tr,bl,br}`) the CSS
    /// can paint — the codex gilt corner-crests. Off by default.
    #[serde(default)]
    pub corners: bool,

    /// Emit an ornament-divider span (`.card-divider`) the CSS can decorate —
    /// the codex floweret rule. Off by default.
    #[serde(default)]
    pub divider: bool,

    /// Ordered content slots. Each names a [`region`](CardSlot::region) (the CSS
    /// layout role) and a [`source`](CardSlot::source) (which public space field
    /// fills it). The generic partial renders them in order; multiple slots may
    /// share a region (e.g. two `footer` slots) and CSS distinguishes them by
    /// `[data-source]`.
    #[serde(default)]
    pub slots: Vec<CardSlot>,
}

/// One content slot on a hub card: a region (layout role) paired with the
/// public space field that fills it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CardSlot {
    /// The CSS layout role for this slot — emitted as `card-<region>`.
    pub region: CardRegion,
    /// Which public space field supplies this slot's text.
    pub source: CardSource,
    /// Optional visual effect applied to this slot's rendered value (e.g. the
    /// goo title filter). A fixed allowlist — a theme can only ask for an effect
    /// Sakka ships.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<CardEffect>,
}

/// The CSS layout role of a card slot — emitted as the `card-<region>` class.
///
/// A small fixed vocabulary covering the three shipped identity cards and the
/// obvious near-future ones; adding a genuinely new *kind* of region is a
/// one-line extension here plus the matching arm in the generic partial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum CardRegion {
    /// A chrome line above the body (terminal's window path bar).
    Chrome,
    /// A small label above the title (terminal command line, editorial kicker).
    Eyebrow,
    /// The card's primary heading.
    Title,
    /// The card's description / blurb.
    Desc,
    /// A footer line (counts, paths, latest-post title).
    Footer,
    /// A standalone meta line (codex's count line).
    Meta,
    /// The card's visual body — the space's face (cover/video/effect/og:card),
    /// rendered as media rather than text.
    Body,
}

/// The public space field a card slot surfaces — the **safety allowlist**.
///
/// This enum (not a free string) is the boundary: a card can only ever read one
/// of these fields off the serialized `SpaceView`. `deny_unknown_fields` plus
/// this enum reject any other source at manifest-parse time, so no card —
/// including an untrusted imported one — can reach a private or unintended
/// field. Variants map 1:1 to public `SpaceView` fields; the generic partial
/// resolves each over the fixed set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CardSource {
    /// The space's display name.
    Name,
    /// The space's description.
    Description,
    /// The space's slug.
    Slug,
    /// The space's URL base path (e.g. `/b/kernel`).
    BasePath,
    /// The space type (`blog` / `wiki` / `notes`).
    SpaceType,
    /// The published post/page count.
    PostCount,
    /// The latest post's title (empty when none).
    LatestTitle,
    /// The latest post's date (empty when none).
    LatestDate,
    /// The space's resolved face visual (cover/video/animation/og), rendered as
    /// media in a `body` region rather than as text.
    Visual,
    /// The space's optional card label / kicker (`card_label`); empty when unset,
    /// in which case the generic partial suppresses the slot.
    CardLabel,
}

/// A visual effect a slot may apply to its rendered value — the **effect
/// allowlist**. Like [`CardSource`], an enum (not a free string) so a theme can
/// only ever request an effect Sakka ships; an unknown effect fails at
/// manifest-parse time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum CardEffect {
    /// The gooey-merge filter (`filter: url(#sakka-goo)`, the filter defined in
    /// `base.html`). Fuses per-line text boxes into one blobby shape.
    Goo,
}

/// The public POST field a section's per-item slot surfaces — the safety
/// allowlist, the post-side analogue of [`CardSource`]. A section can only ever
/// read one of these off a post; `deny_unknown_fields` plus this enum reject any
/// other source at manifest-parse time. Variants map to the fields the bespoke
/// `section_post_*` partials surfaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PostSource {
    /// The post's title.
    Title,
    /// The post's summary / blurb.
    Summary,
    /// The post's cover image (rendered as media in a `body` region).
    Cover,
    /// The post's tags (the first reads as a kicker).
    Tags,
    /// The post's published date.
    Date,
    /// The estimated read time, in minutes.
    ReadTime,
    /// The owning space's display name.
    SpaceName,
}

/// One slot of a section's per-post item: a [`region`](SectionSlot::region)
/// layout role paired with the post field that fills it. Reuses [`CardRegion`]
/// and [`CardEffect`]; only the source is post-scoped rather than space-scoped.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionSlot {
    /// The CSS layout role — emitted as `item-<region>` on the per-post item.
    pub region: CardRegion,
    /// Which public post field supplies this slot.
    pub source: PostSource,
    /// Optional visual effect (the same fixed allowlist as cards).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<CardEffect>,
}

/// A CMS-authored post-section style: a `style` hook + the per-post item slots.
/// The arrangement (grid / masonry / columns / …) is CSS on `.section--<style>`,
/// not data — inherited when an author duplicates a built-in, then editable. One
/// generic partial renders the container + a per-post item from these slots.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionSpec {
    /// CSS hook — emitted as `section--<style>` on the section container.
    pub style: String,
    /// Ordered per-post item slots (region + post source [+ effect]).
    #[serde(default)]
    pub slots: Vec<SectionSlot>,
}

/// A hero style — the inner content layer of a hero section. `mode` drives the DOM
/// shape the generic `partials/hero.html` emits (carousel slides vs lead+sidebar)
/// and the default item demand; `slots` are the per-item slots, reusing the section
/// post-field vocab. The arrangement itself is CSS on `.hero--<style>`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HeroSpec {
    /// CSS hook — emitted as `hero--<style>`.
    pub style: String,
    /// Layout intent: carousel (rotating slides) or focus (lead + sidebar).
    #[serde(default)]
    pub mode: HeroMode,
    /// Ordered per-item slots (region + post source [+ effect]); reuses [`SectionSlot`].
    #[serde(default)]
    pub slots: Vec<SectionSlot>,
}

/// The outer decorator layer of a hero — pure decoration (shapes, mascot slot,
/// scroll cue) framing the inner hero. No slots, no feed; composes with any hero.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HeroDecoratorSpec {
    /// CSS hook — emitted as `hero-deco--<style>`.
    pub style: String,
    /// Whether this decorator has a mascot slot (fed by the section's `hero_image`).
    #[serde(default)]
    pub accepts_image: bool,
}

/// A hero's layout intent — a style property, not an author knob.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum HeroMode {
    #[default]
    Carousel,
    Focus,
}

impl HeroMode {
    /// The lowercase wire string used in templates/JSON and CSS hooks
    /// (`"carousel"` / `"focus"`) — the canonical serialization, not the Debug name.
    pub fn as_str(self) -> &'static str {
        match self {
            HeroMode::Carousel => "carousel",
            HeroMode::Focus => "focus",
        }
    }
}

/// Authoring metadata about a theme — informational, not load-bearing.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThemeMeta {
    /// Theme author / attribution.
    #[serde(default)]
    pub author: Option<String>,
    /// SPDX-style license identifier for the theme's own assets.
    #[serde(default)]
    pub license: Option<String>,
    /// One-line description shown in pickers.
    #[serde(default)]
    pub description: Option<String>,
    /// Preview image path, relative to the theme directory.
    #[serde(default)]
    pub preview: Option<String>,
    /// Theme version string.
    #[serde(default)]
    pub version: Option<String>,
}

impl ThemeManifest {
    /// Strictly load `<theme_dir>/theme.toml`.
    ///
    /// Returns `Ok(None)` when the file is absent (a root theme with no
    /// manifest), `Ok(Some(_))` when it parses, and `Err` when the file is
    /// present but unreadable or malformed. The strictness is the point: this
    /// is the validating entry point (build-time identity, future import).
    pub fn load(theme_dir: &Path) -> Result<Option<ThemeManifest>> {
        let toml_path = theme_dir.join("theme.toml");
        let text = match std::fs::read_to_string(&toml_path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Err(anyhow::Error::new(e)
                    .context(format!("reading theme manifest {}", toml_path.display())))
            }
        };
        let manifest: ThemeManifest = toml::from_str(&text)
            .with_context(|| format!("parsing theme manifest {}", toml_path.display()))?;
        Ok(Some(manifest))
    }

    /// The DTCG token filename for this theme (the `tokens` field, or
    /// [`DEFAULT_TOKENS_FILE`] when unset).
    pub fn tokens_file(&self) -> &str {
        self.tokens.as_deref().unwrap_or(DEFAULT_TOKENS_FILE)
    }

    /// The container selector this theme maps a catalog slot to, if it exposes
    /// that slot. Returns `None` when the theme doesn't remap the slot — the
    /// caller then falls back to the catalog default container.
    pub fn slot_container(&self, slot_id: &str) -> Option<&str> {
        self.slots.get(slot_id).map(String::as_str)
    }

    /// The JSON Schema for the manifest format, derived from these types.
    ///
    /// The single source of truth for validation: the web editor (ajv /
    /// FormKit) and untrusted-import checks consume this rather than
    /// re-describing the shape by hand, so the contract can't drift from the
    /// Rust types it validates against.
    pub fn json_schema() -> serde_json::Value {
        serde_json::to_value(schemars::schema_for!(ThemeManifest))
            .expect("ThemeManifest JSON Schema is always serializable")
    }

    /// The resolved default value for every declared structural variant: each
    /// variant key → its `default`, falling back to `"on"` when the default is
    /// absent. This is the base layer over which per-scope overrides apply,
    /// matching the default-visible `body:not([data-<key>="off"])` CSS
    /// convention so a forgotten default never silently hides structure.
    pub fn structure_defaults(&self) -> BTreeMap<String, String> {
        self.structure
            .iter()
            .map(|(key, variant)| {
                let value = variant.default.clone().unwrap_or_else(|| "on".to_string());
                (key.clone(), value)
            })
            .collect()
    }
}

/// Resolve a theme's DTCG token layers as `(base_json, Option<delta_json>)` by
/// following `inherits`.
///
/// For an inheriting theme the parent's tokens are the base and the theme's own
/// tokens are the delta; for a root theme the theme's own tokens are the base
/// and there is no delta. This is the single source of the base/delta split —
/// the build-time identity emitter and the serve-time override resolver both
/// read token layers through here. Reads token files from `themes_dir`.
pub fn resolve_token_layers(
    themes_dir: &Path,
    theme: &str,
) -> Result<(String, Option<String>)> {
    let theme_dir = themes_dir.join(theme);
    let manifest = ThemeManifest::load(&theme_dir)?.unwrap_or_default();
    let own = std::fs::read_to_string(theme_dir.join(manifest.tokens_file()))
        .with_context(|| format!("reading tokens for theme '{theme}'"))?;

    match manifest.inherits.as_deref() {
        Some(parent) => {
            let parent_dir = themes_dir.join(parent);
            let parent_manifest = ThemeManifest::load(&parent_dir)?.unwrap_or_default();
            let base = std::fs::read_to_string(parent_dir.join(parent_manifest.tokens_file()))
                .with_context(|| {
                    format!("reading base tokens for parent theme '{parent}'")
                })?;
            Ok((base, Some(own)))
        }
        None => Ok((own, None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn card_allowlists_are_mirrored_in_typescript() {
        // CardRegion / CardSource / CardEffect are hand-mirrored in
        // web/src/api/client.ts as the runtime arrays CARD_REGIONS / CARD_SOURCES
        // / CARD_EFFECTS — there is no codegen for them. A new or renamed Rust
        // variant would otherwise silently drift the editor's allowlist. The
        // exhaustive matches below make that a COMPILE error here, and the asserts
        // pin each variant's serde form. If either trips, update the matching
        // CARD_* array in web/src/api/client.ts (and any selector UI) in the same
        // change.
        fn region(r: CardRegion) -> &'static str {
            match r {
                CardRegion::Chrome => "chrome",
                CardRegion::Eyebrow => "eyebrow",
                CardRegion::Title => "title",
                CardRegion::Desc => "desc",
                CardRegion::Footer => "footer",
                CardRegion::Meta => "meta",
                CardRegion::Body => "body",
            }
        }
        fn source(s: CardSource) -> &'static str {
            match s {
                CardSource::Name => "name",
                CardSource::Description => "description",
                CardSource::Slug => "slug",
                CardSource::BasePath => "base_path",
                CardSource::SpaceType => "space_type",
                CardSource::PostCount => "post_count",
                CardSource::LatestTitle => "latest_title",
                CardSource::LatestDate => "latest_date",
                CardSource::Visual => "visual",
                CardSource::CardLabel => "card_label",
            }
        }
        fn effect(e: CardEffect) -> &'static str {
            match e {
                CardEffect::Goo => "goo",
            }
        }
        // The serde representation must equal the mirrored string (catches a serde
        // rename diverging from the TS array).
        let serde_str = |v: serde_json::Value| v.as_str().unwrap().to_string();
        for r in [
            CardRegion::Chrome, CardRegion::Eyebrow, CardRegion::Title, CardRegion::Desc,
            CardRegion::Footer, CardRegion::Meta, CardRegion::Body,
        ] {
            assert_eq!(serde_str(serde_json::to_value(r).unwrap()), region(r));
        }
        for s in [
            CardSource::Name, CardSource::Description, CardSource::Slug, CardSource::BasePath,
            CardSource::SpaceType, CardSource::PostCount, CardSource::LatestTitle,
            CardSource::LatestDate, CardSource::Visual, CardSource::CardLabel,
        ] {
            assert_eq!(serde_str(serde_json::to_value(s).unwrap()), source(s));
        }
        for e in [CardEffect::Goo] {
            assert_eq!(serde_str(serde_json::to_value(e).unwrap()), effect(e));
        }
        // PostSource is mirrored in client.ts as POST_SOURCES (section authoring).
        fn post_source(s: PostSource) -> &'static str {
            match s {
                PostSource::Title => "title",
                PostSource::Summary => "summary",
                PostSource::Cover => "cover",
                PostSource::Tags => "tags",
                PostSource::Date => "date",
                PostSource::ReadTime => "read_time",
                PostSource::SpaceName => "space_name",
            }
        }
        for s in [
            PostSource::Title, PostSource::Summary, PostSource::Cover, PostSource::Tags,
            PostSource::Date, PostSource::ReadTime, PostSource::SpaceName,
        ] {
            assert_eq!(serde_str(serde_json::to_value(s).unwrap()), post_source(s));
        }
    }

    fn tmp_dir(suffix: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("sakka_manifest_test_{suffix}_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn load_returns_none_when_absent() {
        let dir = tmp_dir("absent");
        assert!(ThemeManifest::load(&dir).unwrap().is_none());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_parses_minimal_inherits_only() {
        let dir = tmp_dir("minimal");
        fs::write(dir.join("theme.toml"), "inherits = \"vanilla-base\"\n").unwrap();
        let m = ThemeManifest::load(&dir).unwrap().expect("should parse");
        assert_eq!(m.inherits.as_deref(), Some("vanilla-base"));
        assert_eq!(m.name, None);
        assert_eq!(m.tokens_file(), "tokens.json");
        assert!(m.editable.is_empty());
        assert!(m.presets.is_empty());
        assert!(m.card.is_none());
        assert!(m.layout.is_none());
        assert!(m.components.is_empty());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn manifest_parses_component_defaults() {
        let m: ThemeManifest = toml::from_str(
            "[components.cards]\ndepth = \"flat\"\nborders = \"none\"\n\n[components.shape]\npreset = \"sharp\"\n",
        ).unwrap();
        assert_eq!(m.components["cards"]["depth"], "flat");
        assert_eq!(m.components["cards"]["borders"], "none");
        assert_eq!(m.components["shape"]["preset"], "sharp");
        assert!(m.components.get("buttons").is_none());
    }

    #[test]
    fn manifest_parses_layout_defaults() {
        let m: ThemeManifest = toml::from_str(
            "[layout]\nmax_width = 60\nsticky_nav = true\ntoc = \"none\"\n",
        ).unwrap();
        let l = m.layout.unwrap();
        assert_eq!(l.max_width, Some(60));
        assert_eq!(l.sticky_nav, Some(true));
        assert_eq!(l.toc.as_deref(), Some("none"));
        assert_eq!(l.show_tags, None, "absent fields stay None");
    }

    #[test]
    fn manifest_layout_rejects_unknown_keys() {
        assert!(toml::from_str::<ThemeManifest>("[layout]\nbogus = 1\n").is_err());
    }

    #[test]
    fn load_parses_full_surface() {
        let dir = tmp_dir("full");
        let toml = r##"
name = "Terminal"
inherits = "vanilla-base"
tokens = "tokens.json"

[editable]
"color.accent" = { control = "color", label = "Phosphor" }
"type.font-body" = { control = "select", options = ["Space Grotesk", "Inter"] }
"dimension.radius" = { control = "range", min = "0", max = "24px", step = "1px" }
"ornament.glyph" = { control = "text" }

[[presets]]
name = "Amber"
tokens = { "color.accent" = "#ffb000", "color.paper" = "#0d0a06" }

[card]
style = "terminal"
corners = false
divider = false
slots = [
  { region = "chrome",  source = "base_path" },
  { region = "title",   source = "name" },
  { region = "desc",    source = "description" },
  { region = "footer",  source = "post_count" },
]

[meta]
author = "Sakka"
description = "A green-phosphor terminal identity."
"##;
        fs::write(dir.join("theme.toml"), toml).unwrap();
        let m = ThemeManifest::load(&dir).unwrap().expect("should parse");

        assert_eq!(m.name.as_deref(), Some("Terminal"));
        assert_eq!(m.editable.len(), 4);

        let accent = &m.editable["color.accent"];
        assert_eq!(accent.control, ControlKind::Color);
        assert_eq!(accent.label.as_deref(), Some("Phosphor"));

        let font = &m.editable["type.font-body"];
        assert_eq!(font.control, ControlKind::Select);
        let opts: Vec<&str> = font.options.iter().map(String::as_str).collect();
        assert_eq!(opts, vec!["Space Grotesk", "Inter"]);

        let radius = &m.editable["dimension.radius"];
        assert_eq!(radius.control, ControlKind::Range);
        assert_eq!(radius.max.as_deref(), Some("24px"));

        assert_eq!(m.presets.len(), 1);
        assert_eq!(m.presets[0].name, "Amber");
        assert_eq!(m.presets[0].tokens["color.accent"], "#ffb000");

        let card = m.card.expect("card block present");
        assert_eq!(card.style, "terminal");
        assert!(!card.corners);
        assert!(!card.divider);
        assert_eq!(card.slots.len(), 4);
        assert_eq!(card.slots[0].region, CardRegion::Chrome);
        assert_eq!(card.slots[0].source, CardSource::BasePath);
        assert_eq!(card.slots[1].source, CardSource::Name);
        assert_eq!(card.slots[3].source, CardSource::PostCount);
        assert_eq!(m.meta.unwrap().author.as_deref(), Some("Sakka"));

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_rejects_unknown_card_source() {
        // The source enum is the allowlist of fields a card may surface; an
        // unknown source must fail at parse so a card can never reach a field
        // outside the public SpaceView vocabulary.
        let dir = tmp_dir("bad_card_source");
        fs::write(
            dir.join("theme.toml"),
            "[card]\nstyle = \"x\"\nslots = [ { region = \"title\", source = \"password\" } ]\n",
        )
        .unwrap();
        let err = ThemeManifest::load(&dir).unwrap_err();
        assert!(
            format!("{err:#}").contains("password") || format!("{err:#}").contains("source"),
            "error should reject the unknown source: {err:#}"
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_rejects_unknown_card_region() {
        // The region enum is likewise fixed — an unknown region fails at parse.
        let dir = tmp_dir("bad_card_region");
        fs::write(
            dir.join("theme.toml"),
            "[card]\nstyle = \"x\"\nslots = [ { region = \"sidebar\", source = \"name\" } ]\n",
        )
        .unwrap();
        assert!(
            ThemeManifest::load(&dir).is_err(),
            "unknown card region must be rejected"
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_rejects_unknown_card_field() {
        // deny_unknown_fields on CardSpec: a stray key inside [card] fails.
        let dir = tmp_dir("bad_card_field");
        fs::write(
            dir.join("theme.toml"),
            "[card]\nstyle = \"x\"\nbogus = true\n",
        )
        .unwrap();
        let err = ThemeManifest::load(&dir).unwrap_err();
        assert!(
            format!("{err:#}").contains("bogus"),
            "error should name the unknown card field: {err:#}"
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn card_slot_parses_optional_effect() {
        // A slot may declare an effect from the fixed CardEffect allowlist.
        let dir = tmp_dir("card_effect_goo");
        fs::write(
            dir.join("theme.toml"),
            "[card]\nstyle = \"x\"\nslots = [ { region = \"title\", source = \"name\", effect = \"goo\" } ]\n",
        )
        .unwrap();
        assert!(matches!(
            ThemeManifest::load(&dir).unwrap().unwrap().card.unwrap().slots[0].effect,
            Some(CardEffect::Goo)
        ));
        fs::remove_dir_all(&dir).ok();

        // effect is optional.
        let dir2 = tmp_dir("card_effect_none");
        fs::write(
            dir2.join("theme.toml"),
            "[card]\nstyle = \"x\"\nslots = [ { region = \"title\", source = \"name\" } ]\n",
        )
        .unwrap();
        assert!(ThemeManifest::load(&dir2).unwrap().unwrap().card.unwrap().slots[0].effect.is_none());
        fs::remove_dir_all(&dir2).ok();

        // an unknown effect is rejected at parse time (the allowlist boundary).
        let dir3 = tmp_dir("card_effect_bad");
        fs::write(
            dir3.join("theme.toml"),
            "[card]\nstyle = \"x\"\nslots = [ { region = \"title\", source = \"name\", effect = \"sparkle\" } ]\n",
        )
        .unwrap();
        assert!(ThemeManifest::load(&dir3).is_err(), "unknown effect must be rejected");
        fs::remove_dir_all(&dir3).ok();
    }

    #[test]
    fn card_supports_body_region_and_visual_source() {
        // The body region + visual source let a slot render the space's face.
        let dir = tmp_dir("card_body_visual");
        fs::write(
            dir.join("theme.toml"),
            "[card]\nstyle = \"x\"\nslots = [ { region = \"body\", source = \"visual\" } ]\n",
        )
        .unwrap();
        let card = ThemeManifest::load(&dir).unwrap().unwrap().card.unwrap();
        assert!(matches!(card.slots[0].region, CardRegion::Body));
        assert!(matches!(card.slots[0].source, CardSource::Visual));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_rejects_card_without_style() {
        // `style` is required (no #[serde(default)]); a card block missing it
        // must fail rather than render a card with an empty CSS hook.
        let dir = tmp_dir("card_no_style");
        fs::write(
            dir.join("theme.toml"),
            "[card]\nslots = [ { region = \"title\", source = \"name\" } ]\n",
        )
        .unwrap();
        assert!(
            ThemeManifest::load(&dir).is_err(),
            "card without a style must be rejected"
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_rejects_unknown_top_level_field() {
        let dir = tmp_dir("unknown_field");
        fs::write(dir.join("theme.toml"), "inherits = \"base\"\nbogus = true\n").unwrap();
        let err = ThemeManifest::load(&dir).unwrap_err();
        assert!(
            format!("{err:#}").contains("bogus"),
            "error should name the unknown field: {err:#}"
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn catalog_chapter_entry_parses_from_cards_table() {
        // A [cards.chapter] TOML block must parse into manifest.cards["chapter"]
        // as a CardSpec, distinct from the identity [card] block.
        let dir = tmp_dir("catalog_chapter");
        fs::write(
            dir.join("theme.toml"),
            "[cards.chapter]\nstyle = \"chapter\"\nslots = [ { region = \"body\", source = \"visual\" } ]\n",
        )
        .unwrap();
        let m = ThemeManifest::load(&dir).unwrap().expect("should parse");

        assert!(m.card.is_none(), "no identity [card] block was declared");
        let chapter = m.cards.get("chapter").expect("catalog entry 'chapter' must be present");
        assert_eq!(chapter.style, "chapter");
        assert_eq!(chapter.slots.len(), 1);
        assert!(matches!(chapter.slots[0].region, CardRegion::Body));
        assert!(matches!(chapter.slots[0].source, CardSource::Visual));

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_rejects_unknown_control_kind() {
        let dir = tmp_dir("bad_control");
        fs::write(
            dir.join("theme.toml"),
            "[editable]\n\"color.accent\" = { control = \"rainbow\" }\n",
        )
        .unwrap();
        assert!(
            ThemeManifest::load(&dir).is_err(),
            "unknown control kind must be rejected"
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_rejects_malformed_toml() {
        let dir = tmp_dir("malformed");
        fs::write(dir.join("theme.toml"), "this is = = not toml\n").unwrap();
        assert!(ThemeManifest::load(&dir).is_err());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn scaffold_terminal_manifest_is_valid() {
        // Load the *shipped* terminal theme.toml, not a synthetic fixture, so a
        // typo in the real manifest fails here rather than silently disabling
        // the terminal identity's editable surface at runtime.
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let terminal_dir =
            std::path::Path::new(manifest_dir).join("../../scaffold/themes/terminal");
        let m = ThemeManifest::load(&terminal_dir)
            .expect("terminal theme.toml must be a valid manifest")
            .expect("terminal theme.toml must exist");

        assert_eq!(m.name.as_deref(), Some("Terminal"));
        assert_eq!(m.inherits.as_deref(), Some("vanilla-base"));

        // Declares a palette the editor can recolour.
        assert_eq!(m.editable["color.accent"].control, ControlKind::Color);
        // Curated one-click palettes are present.
        assert!(m.presets.iter().any(|p| p.name == "Amber"));
        // Exposes its structural gestures as default-on editor toggles.
        let chrome = &m.structure["chrome"];
        assert_eq!(chrome.control, ControlKind::Toggle);
        assert_eq!(chrome.default.as_deref(), Some("on"));
        assert!(m.structure.contains_key("prompts"));
        assert!(m.structure.contains_key("scanlines"));

        // Ships a hub-card representation: data-driven, with a style hook and
        // at least one slot the generic partial can render.
        let card = m.card.expect("terminal ships a [card] block");
        assert_eq!(card.style, "terminal");
        assert!(!card.slots.is_empty(), "terminal card declares content slots");
    }

    #[test]
    fn scaffold_vanilla_base_manifest_matches_vocabulary() {
        // The inheritance root's editable surface must reference only real
        // tokens — a typo'd path would offer a control the validate-overrides
        // gate then rejects at save time.
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let vb_dir =
            std::path::Path::new(manifest_dir).join("../../scaffold/themes/vanilla-base");
        let m = ThemeManifest::load(&vb_dir)
            .expect("vanilla-base theme.toml must be a valid manifest")
            .expect("vanilla-base theme.toml must exist");

        assert_eq!(m.name.as_deref(), Some("Vanilla"));
        assert!(m.inherits.is_none(), "the root inherits from nothing");
        assert_eq!(m.editable["color.accent"].control, ControlKind::Color);
        assert!(m.presets.iter().any(|p| p.name == "Default"));

        // Every editable path + every preset path must resolve to a real token.
        let tokens_json = std::fs::read_to_string(vb_dir.join("tokens.json")).unwrap();
        let vocab = crate::render::tokens::token_css_vars(&tokens_json, None).unwrap();
        for path in m.editable.keys() {
            assert!(vocab.contains_key(path), "editable token '{path}' is not in tokens.json");
        }
        for preset in &m.presets {
            for path in preset.tokens.keys() {
                assert!(
                    vocab.contains_key(path),
                    "preset '{}' references unknown token '{path}'",
                    preset.name
                );
            }
        }
    }

    #[test]
    fn scaffold_range_tokens_have_consistent_units() {
        // A range control's min/max/step must share the token value's unit, or
        // the editor slider maps to the wrong scale (a px range against a rem
        // value pins the handle near zero). Covers every shipped manifest's
        // range tokens, resolving inherited values through `inherits`.
        fn unit(s: &str) -> &str {
            s.trim()
                .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-')
        }
        fn token_value(json: &serde_json::Value, path: &str) -> Option<String> {
            let mut cur = json;
            for seg in path.split('.') {
                cur = cur.get(seg)?;
            }
            match cur.get("$value")? {
                serde_json::Value::String(s) => Some(s.clone()),
                v => Some(v.to_string()),
            }
        }

        let themes_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
        for theme in ["vanilla-base", "terminal", "editorial", "codex"] {
            let dir = themes_dir.join(theme);
            let m = ThemeManifest::load(&dir).unwrap().unwrap();
            let own: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(dir.join("tokens.json")).unwrap())
                    .unwrap();
            let parent: Option<serde_json::Value> = m.inherits.as_deref().map(|p| {
                serde_json::from_str(
                    &std::fs::read_to_string(themes_dir.join(p).join("tokens.json")).unwrap(),
                )
                .unwrap()
            });

            for (path, tok) in &m.editable {
                if tok.control != ControlKind::Range {
                    continue;
                }
                let val = token_value(&own, path)
                    .or_else(|| parent.as_ref().and_then(|p| token_value(p, path)))
                    .unwrap_or_else(|| panic!("{theme}: range token '{path}' resolves to no value"));
                let vu = unit(&val);
                for bound in [tok.min.as_deref(), tok.max.as_deref(), tok.step.as_deref()]
                    .into_iter()
                    .flatten()
                {
                    if bound.trim() == "0" {
                        continue; // a bare "0" is unitless and valid against any unit
                    }
                    assert_eq!(
                        unit(bound),
                        vu,
                        "{theme}: range token '{path}' value '{val}' disagrees with bound '{bound}'",
                    );
                }
            }
        }
    }

    #[test]
    fn scaffold_editable_tokens_are_consumed_by_css() {
        // Every [editable] token must have its CSS var referenced somewhere in
        // the theme's effective stylesheet (its own files + the inheritance
        // parent's), or the editor ships a control that drives nothing — the
        // dead "Prompt glyph" that this guard exists to prevent recurring.
        fn read_all_css(dir: &std::path::Path) -> String {
            let mut out = String::new();
            let mut stack = vec![dir.to_path_buf()];
            while let Some(d) = stack.pop() {
                let Ok(entries) = std::fs::read_dir(&d) else { continue };
                for e in entries.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        stack.push(p);
                    } else if p.extension().and_then(|x| x.to_str()) == Some("css") {
                        if let Ok(s) = std::fs::read_to_string(&p) {
                            out.push_str(&s);
                            out.push('\n');
                        }
                    }
                }
            }
            out
        }

        let themes_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
        for theme in ["vanilla-base", "terminal", "editorial", "codex"] {
            let dir = themes_dir.join(theme);
            let m = ThemeManifest::load(&dir).unwrap().unwrap();
            let own_tokens = std::fs::read_to_string(dir.join("tokens.json")).unwrap();

            // Effective CSS = this theme's stylesheets + the inheritance parent's.
            let mut css = read_all_css(&dir);
            let parent_tokens: Option<String> = if let Some(p) = m.inherits.as_deref() {
                css.push_str(&read_all_css(&themes_dir.join(p)));
                Some(std::fs::read_to_string(themes_dir.join(p).join("tokens.json")).unwrap())
            } else {
                None
            };

            // Resolve each editable path to the var it drives (across inheritance).
            let vocab = match &parent_tokens {
                Some(parent) => crate::render::tokens::token_css_vars(parent, Some(&own_tokens)),
                None => crate::render::tokens::token_css_vars(&own_tokens, None),
            }
            .unwrap();

            for path in m.editable.keys() {
                let css_var = vocab.get(path).unwrap_or_else(|| {
                    panic!("{theme}: editable token '{path}' is not in the vocabulary")
                });
                assert!(
                    css.contains(css_var.as_str()),
                    "{theme}: editable token '{path}' (var '{css_var}') is referenced by no CSS \
                     — a control that drives nothing",
                );
            }
        }
    }

    #[test]
    fn structure_defaults_resolve_from_terminal_manifest() {
        // The shipped terminal manifest declares chrome/prompts/scanlines, each
        // default-on; structure_defaults must surface those resolved defaults.
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let terminal_dir =
            std::path::Path::new(manifest_dir).join("../../scaffold/themes/terminal");
        let m = ThemeManifest::load(&terminal_dir)
            .expect("terminal theme.toml must be a valid manifest")
            .expect("terminal theme.toml must exist");

        let defaults = m.structure_defaults();
        assert_eq!(defaults.get("chrome").map(String::as_str), Some("on"));
        assert_eq!(defaults.get("prompts").map(String::as_str), Some("on"));
        assert_eq!(defaults.get("scanlines").map(String::as_str), Some("on"));
    }

    #[test]
    fn structure_defaults_fall_back_to_on_when_absent() {
        // A variant with no explicit default resolves to "on", matching the
        // default-visible CSS convention.
        let dir = tmp_dir("structure_default_fallback");
        fs::write(
            dir.join("theme.toml"),
            "[structure]\n\"chrome\" = { control = \"toggle\" }\n",
        )
        .unwrap();
        let m = ThemeManifest::load(&dir).unwrap().expect("should parse");
        assert_eq!(m.structure_defaults().get("chrome").map(String::as_str), Some("on"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn json_schema_describes_manifest() {
        let schema = ThemeManifest::json_schema();
        let s = serde_json::to_string(&schema).unwrap();

        // Every documented top-level property must appear.
        for key in ["name", "inherits", "tokens", "editable", "presets", "structure", "card", "meta"] {
            assert!(s.contains(&format!("\"{key}\"")), "schema must mention `{key}`");
        }
        // The control-kind enum must surface its lowercase variants.
        for kind in ["color", "select", "range", "text", "toggle"] {
            assert!(
                s.contains(&format!("\"{kind}\"")),
                "schema must enumerate control `{kind}`"
            );
        }
        // The card region + source enums must surface so the import validator
        // can constrain a card's slots to the allowlist.
        for region in ["chrome", "eyebrow", "title", "desc", "footer", "meta"] {
            assert!(
                s.contains(&format!("\"{region}\"")),
                "schema must enumerate card region `{region}`"
            );
        }
        for source in ["name", "description", "slug", "base_path", "space_type",
                       "post_count", "latest_title", "latest_date"] {
            assert!(
                s.contains(&format!("\"{source}\"")),
                "schema must enumerate card source `{source}`"
            );
        }
        // deny_unknown_fields → additionalProperties: false (compact form).
        assert!(
            s.contains("\"additionalProperties\":false"),
            "manifest schema must forbid unknown fields"
        );
    }

    #[test]
    fn manifest_parses_background_and_decoration_defaults() {
        let toml = r##"
name = "Cosmos"

[background]
effect = "starfield"
stars = 600
shooting = true

[[decoration]]
kind = "corner"
position = "tl"
"##;
        let m: ThemeManifest = toml::from_str(toml).expect("parse");
        let bg = m.background.expect("background present");
        assert_eq!(bg.get("effect").and_then(|v| v.as_str()), Some("starfield"));
        assert_eq!(bg.get("stars").and_then(|v| v.as_i64()), Some(600));
        let deco = m.decoration.expect("decoration present");
        assert_eq!(deco.as_array().map(|a| a.len()), Some(1));
    }

    #[test]
    fn manifest_without_appearance_is_none() {
        let m: ThemeManifest = toml::from_str("name = \"Bare\"\n").expect("parse");
        assert!(m.background.is_none());
        assert!(m.decoration.is_none());
    }

    #[test]
    fn manifest_parses_slot_container_mappings() {
        let toml = r##"
name = "Terminal"

[slots]
card = ".term-card"
page-background = ".crt-screen"
"##;
        let m: ThemeManifest = toml::from_str(toml).expect("parse");
        assert_eq!(m.slot_container("card"), Some(".term-card"));
        assert_eq!(m.slot_container("page-background"), Some(".crt-screen"));
        // An exposed-elsewhere catalog slot the theme doesn't remap → None, so
        // the caller falls back to the catalog default container.
        assert_eq!(m.slot_container("masthead"), None);
    }

    #[test]
    fn manifest_without_slots_exposes_none() {
        let m: ThemeManifest = toml::from_str("name = \"Bare\"\n").expect("parse");
        assert!(m.slots.is_empty());
        assert_eq!(m.slot_container("card"), None);
    }

    #[test]
    fn resolve_token_layers_splits_base_and_delta() {
        // terminal inherits vanilla-base: base = parent tokens, delta = own.
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let themes = std::path::Path::new(manifest_dir).join("../../scaffold/themes");

        let (base, delta) = resolve_token_layers(&themes, "terminal").unwrap();
        assert!(delta.is_some(), "inheriting theme has a delta layer");
        assert!(base.contains("\"paper\""), "base is the parent token set");
        assert!(
            delta.unwrap().contains("0d100e"),
            "delta is the terminal token set"
        );

        // A root theme: own tokens are the base, no delta.
        let (root_base, root_delta) = resolve_token_layers(&themes, "vanilla-base").unwrap();
        assert!(root_delta.is_none(), "root theme has no delta layer");
        assert!(root_base.contains("\"paper\""));
    }

    #[test]
    fn parses_hero_and_decorator_catalogs() {
        let toml = r#"
name = "t"
[heroes.focus]
style = "focus"
mode = "focus"
slots = [
  { region = "body", source = "cover" },
  { region = "title", source = "title" },
]
[heroes.carousel]
style = "carousel"
mode = "carousel"
[hero_decorators.rune]
style = "rune"
accepts_image = true
"#;
        let m: ThemeManifest = toml::from_str(toml).unwrap();
        assert_eq!(m.heroes.len(), 2);
        assert_eq!(m.heroes["focus"].mode, HeroMode::Focus);
        assert_eq!(m.heroes["carousel"].mode, HeroMode::Carousel);
        assert_eq!(m.heroes["focus"].slots.len(), 2);
        assert!(m.hero_decorators["rune"].accepts_image);
    }
}
