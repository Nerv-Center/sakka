//! The standard CSS-extension slot catalog.
//!
//! A *slot* is a named region a theme can expose for CSS "addon" effects to
//! decorate. The catalog is **shared and transparent**: a theme picks which
//! slots to expose and (in a later slice) maps each to a container in its own
//! markup; new effects grow this list rather than introducing per-theme private
//! slots. An addon targets a catalog slot, so it is portable across any theme
//! that exposes that slot.
//!
//! Each slot carries the default container selector that scoped addon CSS is
//! bound under. A theme may override that mapping via its manifest (a later
//! slice); until then [`scan_for_slot`] uses the catalog default.

use crate::css_scan::{scan, ScanContext, ScanResult};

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
        description: "A post or space card in listings and grids.",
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
/// selector, then run the [`scan`](crate::css_scan::scan) sandbox bound under
/// it.
///
/// `container_override` lets a theme supply its own container selector for the
/// slot (the manifest mapping, a later slice); pass `None` to use the catalog
/// default. Returns `Err` for an unknown slot id; the inner [`ScanResult`]
/// still carries security/perf findings as usual.
pub fn scan_for_slot(
    css: &str,
    slot_id: &str,
    addon_id: &str,
    container_override: Option<&str>,
) -> Result<ScanResult, String> {
    let slot = slot(slot_id).ok_or_else(|| format!("unknown slot `{slot_id}`"))?;
    let scope_selector = container_override.unwrap_or(slot.default_container).to_string();
    let ctx = ScanContext { scope_selector, addon_id: addon_id.to_string() };
    Ok(scan(css, &ctx))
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
        assert!(css.contains(".sakka-card"), "scoped under the card container: {css}");
    }

    #[test]
    fn scan_for_slot_honours_container_override() {
        let r = scan_for_slot(".frame { color: red; }", "card", "my-addon", Some(".theme-card"))
            .unwrap();
        let css = r.scoped_css.unwrap();
        assert!(css.contains(".theme-card"), "theme container override used: {css}");
        assert!(!css.contains(".sakka-card"), "default container not used when overridden: {css}");
    }

    #[test]
    fn scan_for_slot_rejects_unknown_slot() {
        assert!(scan_for_slot(".a { color: red; }", "nonexistent", "x", None).is_err());
    }

    #[test]
    fn scan_for_slot_still_enforces_security() {
        // The slot entry point must not bypass the sandbox.
        let r = scan_for_slot("@import url('//evil.test');", "card", "x", None).unwrap();
        assert!(r.rejected, "security must still apply through the slot entry point");
    }
}
