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
    /// Menu locations the theme renders. Absence keeps standard header/footer slots.
    #[serde(default)]
    pub navigation_slots: Option<Vec<crate::navigation::MenuSlot>>,
    /// Shared document regions placed by this theme's templates.
    #[serde(default)]
    pub regions: ThemeRegions,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeRegions {
    pub sidebar: bool,
}

impl ThemeManifest {
    pub fn menu_slots(&self) -> Result<Vec<crate::navigation::MenuSlot>> {
        let slots = self.navigation_slots.clone().unwrap_or_else(|| {
            vec![
                crate::navigation::MenuSlot {
                    id: "header".into(),
                    label: "Header".into(),
                },
                crate::navigation::MenuSlot {
                    id: "footer".into(),
                    label: "Footer".into(),
                },
            ]
        });
        crate::navigation::validate_menu_slots(&slots)?;
        Ok(slots)
    }
}

/// Theme-shipped layout posture — the theme-default leg of the layout cascade.
/// Every field optional: absent = the engine builtin. (`show_author` is
/// deliberately not part of the vocabulary: no theme renders an author.)
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayoutDefaults {
    #[serde(default)]
    pub max_width: Option<i64>,
    #[serde(default)]
    pub sticky_nav: Option<bool>,
    #[serde(default)]
    pub grid_min_width: Option<i64>,
    /// Zero leaves the grid uncapped; 1–6 sets a responsive upper bound.
    #[serde(default)]
    pub grid_max_columns: Option<i64>,
    #[serde(default)]
    pub post_follows_page: Option<bool>,
    #[serde(default)]
    pub post_width: Option<i64>,
    #[serde(default)]
    pub toc: Option<String>,
    #[serde(default)]
    pub show_tags: Option<bool>,
    #[serde(default)]
    pub show_date: Option<bool>,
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
                    .context(format!("reading theme manifest {}", toml_path.display())));
            }
        };
        let manifest: ThemeManifest = toml::from_str(&text)
            .with_context(|| format!("parsing theme manifest {}", toml_path.display()))?;
        manifest.menu_slots()?;
        manifest.check_paths()?;
        Ok(Some(manifest))
    }

    /// `tokens` names a file inside the theme folder and `inherits` names a
    /// folder beside it, so a manifest cannot point a read anywhere else.
    fn check_paths(&self) -> Result<()> {
        use crate::identifier::is_file_name;
        if let Some(tokens) = &self.tokens {
            anyhow::ensure!(
                tokens.split('/').all(is_file_name),
                "tokens must name a file inside the theme folder, not '{tokens}'"
            );
        }
        if let Some(parent) = &self.inherits {
            anyhow::ensure!(
                is_file_name(parent),
                "inherits must be the name of a theme, not '{parent}'"
            );
        }
        Ok(())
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
pub fn resolve_token_layers(themes_dir: &Path, theme: &str) -> Result<(String, Option<String>)> {
    let theme_dir = themes_dir.join(theme);
    let manifest = ThemeManifest::load(&theme_dir)?.unwrap_or_default();
    let own = std::fs::read_to_string(theme_dir.join(manifest.tokens_file()))
        .with_context(|| format!("reading tokens for theme '{theme}'"))?;

    match manifest.inherits.as_deref() {
        Some(parent) => {
            let parent_dir = themes_dir.join(parent);
            let parent_manifest = ThemeManifest::load(&parent_dir)?.unwrap_or_default();
            let base = std::fs::read_to_string(parent_dir.join(parent_manifest.tokens_file()))
                .with_context(|| format!("reading base tokens for parent theme '{parent}'"))?;
            Ok((base, Some(own)))
        }
        None => Ok((own, None)),
    }
}

#[cfg(test)]
mod tests;
