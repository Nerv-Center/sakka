//! The standard CSS-extension slot catalog.
//!
//! A *slot* is a named region a theme can expose for CSS "addon" effects to
//! decorate. The catalog is **shared and transparent**: a theme picks which
//! slots to expose and maps each to a container in its own markup; new effects
//! grow this list rather than introducing per-theme private
//! slots. An addon targets a catalog slot, so it is portable across any theme
//! that exposes that slot.
//!
//! Each slot carries the default container selector that scoped addon CSS is
//! bound under. A theme may override that mapping through its manifest; without
//! an override [`scan_for_slot`] uses the catalog default.

use crate::css_addon::Addon;
use crate::render::tokens::is_safe_css_value;
use sakka_css::{ScanContext, ScanResult, scan};

/// A catalog slot: one decoratable region.
#[derive(Debug, Clone, Copy)]
pub struct Slot {
    /// Stable catalog id, e.g. `"card"`. Referenced by addon placements.
    pub id: &'static str,
    /// Human-readable label for the editor UI.
    pub label: &'static str,
    /// Default CSS selector of the container that scoped addon CSS is bound
    /// under. A theme may remap this to its own markup via its manifest.
    pub default_container: &'static str,
    /// One-line description of what the slot decorates.
    pub description: &'static str,
}

/// The standard v0 slot catalog. Each entry is a region an addon can decorate;
/// the list grows deliberately as new effects need new regions.
pub const CATALOG: &[Slot] = &[
    Slot {
        id: "page-background",
        label: "Page background",
        default_container: ".sakka-page",
        description: "The full-page backdrop behind all content.",
    },
    Slot {
        id: "content-frame",
        label: "Content frame",
        default_container: ".sakka-content",
        description: "The main content column / article frame.",
    },
    Slot {
        id: "card",
        label: "Card",
        default_container: ".sakka-card",
        description: "A space card, post card or section item in listings and grids.",
    },
    Slot {
        id: "masthead",
        label: "Masthead",
        default_container: ".sakka-masthead",
        description: "The hero / title block at the top of a page.",
    },
    Slot {
        id: "site-header",
        label: "Site header",
        default_container: ".sakka-site-header",
        description: "The site-wide navigation header.",
    },
    Slot {
        id: "site-footer",
        label: "Site footer",
        default_container: ".sakka-site-footer",
        description: "The site-wide footer.",
    },
];

/// Look up a catalog slot by id.
pub fn slot(id: &str) -> Option<&'static Slot> {
    CATALOG.iter().find(|s| s.id == id)
}

/// Scan an addon's CSS for a named catalog slot: resolve the slot's container
/// selector, then run the [`scan`](sakka_css::scan) sandbox bound under
/// it.
///
/// `container_override` lets a theme supply its own container selector for the
/// slot (the theme manifest's mapping); pass `None` to use the catalog
/// default. Returns `Err` for an unknown slot id; the inner [`ScanResult`]
/// still carries security/perf findings as usual.
pub fn scan_for_slot(
    css: &str,
    slot_id: &str,
    addon_id: &str,
    container_override: Option<&str>,
) -> Result<ScanResult, String> {
    let slot = slot(slot_id).ok_or_else(|| format!("unknown slot `{slot_id}`"))?;
    let scope_selector = container_override
        .unwrap_or(slot.default_container)
        .to_string();
    let ctx = ScanContext {
        scope_selector,
        addon_id: addon_id.to_string(),
    };
    Ok(scan(css, &ctx))
}

/// Resolve a placed addon to its final, ready-to-serve CSS: scan the addon's
/// authored CSS for the slot, then prepend its effective parameter values — the
/// manifest defaults overridden by the placement's params — as custom
/// properties on the slot container, so the addon's `var(--param)` references
/// resolve.
///
/// Only parameters the addon *declares* are emitted. Parameter values are
/// user-controlled, so each is checked with the same CSS-injection guard the
/// token system uses ([`is_safe_css_value`]); an unsafe value is dropped (the
/// addon's own `var(--p, fallback)` then covers it). If the authored CSS is
/// rejected, the findings are returned unchanged with no CSS.
pub fn scan_placement(
    addon: &Addon,
    slot_id: &str,
    container_override: Option<&str>,
    placement_params: &serde_json::Value,
) -> Result<ScanResult, String> {
    let slot = slot(slot_id).ok_or_else(|| format!("unknown slot `{slot_id}`"))?;
    let container = container_override.unwrap_or(slot.default_container);

    let mut result = scan_for_slot(&addon.css, slot_id, &addon.id, container_override)?;
    let Some(scoped) = result.scoped_css.take() else {
        // Rejected — nothing to augment; hand back the findings as-is.
        return Ok(result);
    };

    // Effective params: every declared param, value = placement override (if
    // present and safe) else the manifest default (if safe).
    let mut decls = String::new();
    for (name, param) in &addon.manifest.params {
        let value = placement_params
            .get(name)
            .map(json_value_to_css)
            .unwrap_or_else(|| param.default.clone());
        if is_safe_css_value(&value) {
            decls.push_str(&format!("--{name}: {value};"));
        }
    }

    result.scoped_css = Some(if decls.is_empty() {
        scoped
    } else {
        format!("{container} {{ {decls} }}\n{scoped}")
    });
    Ok(result)
}

/// Coerce a JSON parameter value to a CSS value string. Objects/arrays/null
/// have no sensible CSS rendering and become empty (then fail the safety check
/// or are simply blank).
fn json_value_to_css(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_lookup_finds_known_slots() {
        assert!(slot("card").is_some());
        assert_eq!(slot("card").unwrap().default_container, ".sakka-card");
        assert!(slot("does-not-exist").is_none());
    }

    #[test]
    fn every_slot_container_is_a_standard_object_class() {
        let classes = sakka_css::standard::standard().classes();
        for slot in CATALOG {
            let class = slot
                .default_container
                .strip_prefix('.')
                .unwrap_or_else(|| panic!("{} is not a class selector", slot.id));
            assert!(
                classes.contains(class),
                "slot {} container {} is not in the CSS standard",
                slot.id,
                slot.default_container
            );
        }
    }

    #[test]
    fn catalog_ids_are_unique() {
        let mut ids: Vec<&str> = CATALOG.iter().map(|s| s.id).collect();
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total, "duplicate slot id in the catalog");
    }

    #[test]
    fn scan_for_slot_scopes_under_slot_container() {
        let r = scan_for_slot(".frame { color: red; }", "card", "my-addon", None).unwrap();
        assert!(!r.rejected, "{:?}", r.findings);
        let css = r.scoped_css.unwrap();
        assert!(
            css.contains(".sakka-card"),
            "scoped under the card container: {css}"
        );
    }

    #[test]
    fn scan_for_slot_honours_container_override() {
        let r = scan_for_slot(
            ".frame { color: red; }",
            "card",
            "my-addon",
            Some(".theme-card"),
        )
        .unwrap();
        let css = r.scoped_css.unwrap();
        assert!(
            css.contains(".theme-card"),
            "theme container override used: {css}"
        );
        assert!(
            !css.contains(".sakka-card"),
            "default container not used when overridden: {css}"
        );
    }

    #[test]
    fn scan_for_slot_rejects_unknown_slot() {
        assert!(scan_for_slot(".a { color: red; }", "nonexistent", "x", None).is_err());
    }

    #[test]
    fn scan_for_slot_still_enforces_security() {
        // The slot entry point must not bypass the sandbox.
        let r = scan_for_slot("@import url('//evil.test');", "card", "x", None).unwrap();
        assert!(
            r.rejected,
            "security must still apply through the slot entry point"
        );
    }

    // ── scan_placement: addon + params → final CSS ─────────────────────────────

    fn addon_with_params(id: &str, css: &str, params: &[(&str, &str)]) -> crate::css_addon::Addon {
        use crate::css_addon::{AddonManifest, AddonParam};
        let mut map = std::collections::BTreeMap::new();
        for (name, default) in params {
            map.insert(
                name.to_string(),
                AddonParam {
                    label: None,
                    default: default.to_string(),
                    ..Default::default()
                },
            );
        }
        crate::css_addon::Addon {
            id: id.to_string(),
            manifest: AddonManifest {
                name: None,
                slots: Vec::new(),
                params: map,
                meta: None,
            },
            css: css.to_string(),
        }
    }

    #[test]
    fn scan_placement_injects_default_params() {
        let addon = addon_with_params(
            "scanlines",
            ".x { opacity: var(--opacity); }",
            &[("opacity", "0.2")],
        );
        let r = scan_placement(&addon, "page-background", None, &serde_json::json!({})).unwrap();
        let css = r.scoped_css.unwrap();
        assert!(
            css.contains("--opacity: 0.2"),
            "manifest default injected: {css}"
        );
        assert!(
            css.contains(".sakka-page"),
            "params + addon under the slot container: {css}"
        );
    }

    #[test]
    fn scan_placement_override_beats_default() {
        let addon = addon_with_params(
            "scanlines",
            ".x { opacity: var(--opacity); }",
            &[("opacity", "0.2")],
        );
        let r = scan_placement(
            &addon,
            "page-background",
            None,
            &serde_json::json!({"opacity": 0.7}),
        )
        .unwrap();
        let css = r.scoped_css.unwrap();
        assert!(
            css.contains("--opacity: 0.7"),
            "placement override used: {css}"
        );
        assert!(
            !css.contains("0.2"),
            "manifest default not used when overridden: {css}"
        );
    }

    #[test]
    fn scan_placement_drops_unsafe_param_value() {
        let addon = addon_with_params("x", ".x { background: var(--bg); }", &[("bg", "#000")]);
        // A breakout attempt in a (user-controlled) param value must not reach CSS.
        let evil = serde_json::json!({"bg": "red; } body { display: none"});
        let r = scan_placement(&addon, "card", None, &evil).unwrap();
        let css = r.scoped_css.unwrap();
        assert!(
            !css.contains("display: none"),
            "injection neutralised: {css}"
        );
        assert!(!css.contains("--bg: red"), "unsafe value dropped: {css}");
    }

    #[test]
    fn scan_placement_ignores_undeclared_params() {
        let addon = addon_with_params("x", ".x { color: red; }", &[("a", "1")]);
        let r = scan_placement(&addon, "card", None, &serde_json::json!({"b": "2"})).unwrap();
        let css = r.scoped_css.unwrap();
        assert!(css.contains("--a: 1"), "declared param present: {css}");
        assert!(
            !css.contains("--b"),
            "undeclared placement param ignored: {css}"
        );
    }

    #[test]
    fn scan_placement_rejected_css_returns_findings() {
        let addon = addon_with_params("x", "@import url('//evil.test');", &[]);
        let r = scan_placement(&addon, "card", None, &serde_json::json!({})).unwrap();
        assert!(
            r.rejected,
            "a malicious addon is still rejected through scan_placement"
        );
        assert!(r.scoped_css.is_none());
    }

    /// The shipped CRT-screen addon must scan clean through the real placement
    /// path. Beyond guarding the built-in itself, this pins down that an addon
    /// may decorate its *slot container* via a top-level `&::before` / `&::after`
    /// — i.e. that a leading nesting selector survives the scanner's first
    /// (pre-scope) parse. A regression here means the built-in serves nothing.
    #[test]
    fn shipped_crt_screen_addon_scans_clean() {
        let addons_root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/addons");
        let addon = crate::css_addon::load_from_root(&addons_root, "crt-screen")
            .expect("the shipped crt-screen addon package must load");
        assert_eq!(addon.manifest.slots, vec!["page-background"]);

        // Rich controls: params declare a range slider with bounds, not bare
        // text — so the editor renders sliders rather than free-text fields.
        let vignette = &addon.manifest.params["vignette"];
        assert_eq!(
            vignette.control,
            crate::render::manifest::ControlKind::Range
        );
        assert_eq!(vignette.min.as_deref(), Some("0"));
        assert_eq!(vignette.max.as_deref(), Some("1"));

        let r = scan_placement(&addon, "page-background", None, &serde_json::json!({}))
            .expect("page-background is a known slot");
        assert!(
            !r.rejected,
            "shipped addon must pass the sandbox: {:?}",
            r.findings
        );
        let css = r.scoped_css.expect("a clean scan yields scoped CSS");

        // Bound under the page-background container, with the manifest defaults
        // injected so the addon's var() references resolve, and both backdrop
        // layers (vignette + scanlines) carried through.
        assert!(
            css.contains(".sakka-page"),
            "scoped under the slot container: {css}"
        );
        assert!(
            css.contains("--vignette: 0.35"),
            "vignette default injected: {css}"
        );
        assert!(css.contains("--gap: 3px"), "gap default injected: {css}");
        assert!(
            css.contains("radial-gradient"),
            "vignette layer present: {css}"
        );
        assert!(
            css.contains("repeating-linear-gradient"),
            "scanline layer present: {css}"
        );
    }

    /// Every shipped built-in must scan clean on the slot it targets, so a new
    /// built-in that trips the sandbox fails here rather than silently serving
    /// nothing in production.
    #[test]
    fn all_shipped_addons_scan_clean() {
        let addons_root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/addons");
        let addons = crate::css_addon::list_installed(&addons_root);
        assert!(
            addons.len() >= 3,
            "expected the shipped built-ins, found {}",
            addons.len()
        );
        for addon in &addons {
            let slot = addon
                .manifest
                .slots
                .first()
                .map(String::as_str)
                .unwrap_or_else(|| panic!("addon `{}` declares no slot", addon.id));
            let r = scan_placement(addon, slot, None, &serde_json::json!({}))
                .unwrap_or_else(|e| panic!("addon `{}`: {e}", addon.id));
            assert!(
                !r.rejected,
                "shipped addon `{}` must pass the sandbox: {:?}",
                addon.id, r.findings
            );
        }
    }
}
