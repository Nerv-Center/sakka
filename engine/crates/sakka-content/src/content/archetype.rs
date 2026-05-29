//! Built-in archetype registry.
//!
//! An archetype is a curated identity bundle (card structure + fonts + palette)
//! selected per space. Phase 1 ships three maximally-different archetypes;
//! an unknown or unset value falls back to the generic card (backward-compat).

/// Canonical archetype slugs Sakka ships, in display order.
pub const ARCHETYPES: &[&str] = &["terminal", "editorial", "codex"];

/// Returns true if `slug` is a known archetype.
pub fn is_known(slug: &str) -> bool {
    ARCHETYPES.contains(&slug)
}

/// Normalize a raw archetype value from config: trim + lowercase, returning the
/// canonical `'static` slug only if known; otherwise `None` (→ generic card).
pub fn normalize(raw: Option<&str>) -> Option<&'static str> {
    let raw = raw?.trim().to_lowercase();
    ARCHETYPES.iter().copied().find(|&a| a == raw)
}

/// Resolve a raw archetype value from config into a template-ready `String`:
/// the canonical slug if known, or an empty string for the generic card.
pub fn resolve(raw: Option<&str>) -> String {
    normalize(raw).map(String::from).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_known_returns_canonical() {
        assert_eq!(normalize(Some("terminal")), Some("terminal"));
        assert_eq!(normalize(Some("editorial")), Some("editorial"));
        assert_eq!(normalize(Some("codex")), Some("codex"));
    }

    #[test]
    fn normalize_trims_and_lowercases() {
        assert_eq!(normalize(Some("  Terminal ")), Some("terminal"));
        assert_eq!(normalize(Some("CODEX")), Some("codex"));
    }

    #[test]
    fn normalize_unknown_is_none() {
        assert_eq!(normalize(Some("bogus")), None);
        assert_eq!(normalize(Some("")), None);
        assert_eq!(normalize(None), None);
    }

    #[test]
    fn is_known_matches_registry() {
        assert!(is_known("terminal"));
        assert!(!is_known("bogus"));
    }

    #[test]
    fn resolve_maps_known_and_unknown() {
        assert_eq!(resolve(Some("codex")), "codex");
        assert_eq!(resolve(Some("bogus")), "");
        assert_eq!(resolve(None), "");
    }
}
