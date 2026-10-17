use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Emit CSS custom properties from a DTCG-flavored token JSON string.
///
/// `base_json`  — the root token set (e.g. `vanilla-base/tokens.json`)
/// `delta_json` — optional override layer; per-path, delta wins; paths only
///                present in base are inherited as-is.
///
/// Output: a `:root { … }` block for light/base values, followed (when at
/// least one color token carries a `dark` value) by a
/// `[data-theme="dark"] { … }` block.  Declarations within each block are
/// sorted by token path for determinism.
pub fn emit_css(base_json: &str, delta_json: Option<&str>) -> Result<String> {
    let resolved = resolve_merged(base_json, delta_json)?;
    emit_blocks(&resolved)
}

/// Resolve the merged token set (base + optional inheritance delta) to a
/// `path → resolved value` map (aliases + alpha applied, light/base mode).
///
/// Used to show each token's current value before any per-scope override is
/// layered on top (the editor's starting state).
pub fn token_values(base_json: &str, delta_json: Option<&str>) -> Result<BTreeMap<String, String>> {
    let resolved = resolve_merged(base_json, delta_json)?;
    Ok(resolved
        .into_iter()
        .map(|(path, t)| (path, t.value))
        .collect())
}

/// Resolve the merged token set to a `path → dark value` map, for tokens that
/// carry a `.dark` override. Mode-independent tokens (no `.dark`) are omitted, so
/// this is exactly the dark-mode editable surface. Values are the raw `.dark`
/// strings (literal in practice; an alias-valued dark is not resolved here).
pub fn token_dark_values(
    base_json: &str,
    delta_json: Option<&str>,
) -> Result<BTreeMap<String, String>> {
    let resolved = resolve_merged(base_json, delta_json)?;
    Ok(resolved
        .into_iter()
        .filter_map(|(path, t)| t.dark.map(|d| (path, d)))
        .collect())
}

/// Resolve the merged token set to a `path → CSS custom property` map (only
/// tokens that carry a `cssVar`).
///
/// Used to translate user overrides (keyed by token path) into the custom
/// properties they target, and to validate that an override names a real token.
pub fn token_css_vars(
    base_json: &str,
    delta_json: Option<&str>,
) -> Result<BTreeMap<String, String>> {
    let merged = flatten_and_merge(base_json, delta_json)?;
    Ok(merged
        .into_iter()
        .filter_map(|(path, raw)| raw.css_var.map(|cv| (path, cv)))
        .collect())
}

/// The CSS var names of tokens flagged `cssString` (their value is a CSS string
/// literal consumed by `content:`, e.g. an ornament glyph). The editor quotes
/// these when injecting into its live preview so the glyph renders instead of
/// breaking the `content` declaration.
pub fn token_css_strings(base_json: &str, delta_json: Option<&str>) -> Result<Vec<String>> {
    let merged = flatten_and_merge(base_json, delta_json)?;
    Ok(merged
        .into_values()
        .filter_map(|raw| if raw.css_string { raw.css_var } else { None })
        .collect())
}

/// Emit a `:root { … }` block applying user `overrides` (token-path → value) on
/// top of a theme, mapping each path to its CSS custom property via the theme's
/// vocabulary. Only overridden, *known*, *safe* properties are emitted, so the
/// result cascades over the theme's base stylesheet. Returns an empty string
/// when nothing emits.
pub fn emit_overrides_css(
    base_json: &str,
    delta_json: Option<&str>,
    overrides: &BTreeMap<String, String>,
    dark_overrides: &BTreeMap<String, String>,
) -> Result<String> {
    let merged = flatten_and_merge(base_json, delta_json)?;
    // Build one selector block from an override map, or None when it emits nothing.
    let block = |ovr: &BTreeMap<String, String>, selector: &str| -> Option<String> {
        let mut lines: Vec<String> = ovr
            .iter()
            .filter(|(_, v)| is_safe_css_value(v))
            .filter_map(|(path, val)| {
                let raw = merged.get(path)?;
                let cv = raw.css_var.as_deref()?;
                Some(format!("  {cv}: {};", decl_value(val, raw.css_string)))
            })
            .collect();
        if lines.is_empty() {
            return None;
        }
        lines.sort();
        let mut out = format!("{selector} {{\n");
        for l in &lines {
            out.push_str(l);
            out.push('\n');
        }
        out.push_str("}\n");
        Some(out)
    };
    // Light overrides cascade in `:root`; dark overrides in `[data-theme="dark"]`.
    let mut out = String::new();
    if let Some(b) = block(overrides, ":root") {
        out.push_str(&b);
    }
    if let Some(b) = block(dark_overrides, "[data-theme=\"dark\"]") {
        out.push_str(&b);
    }
    Ok(out)
}

/// Whether a user-supplied token override value is safe to emit verbatim into a
/// `--var: VALUE;` declaration. Rejects anything that could break out of the
/// declaration or inject at-rules, selectors, comments, markup, or `url(...)`.
///
/// This is the write-boundary guard: user override values reach CSS served to
/// every visitor, so an unconstrained value like `red;}body{display:none` would
/// be a stored-CSS-injection vector.
pub fn is_safe_css_value(value: &str) -> bool {
    let v = value.trim();
    // Empty is allowed — it clears a token (e.g. a blank ornament glyph = "no
    // prompt"); empty carries no injection vector. Only the content is gated.
    v.len() <= 256
        && !v.contains(['{', '}', ';', '<', '>', '\\', '\n', '\r', '\t', '@'])
        && !v.contains("/*")
        && !v.contains("*/")
        && !v.to_ascii_lowercase().contains("url(")
}

/// Flatten base (+ optional delta) and merge — shared by the value/cssVar/emit
/// paths so the merge rule lives in one place.
fn flatten_and_merge(
    base_json: &str,
    delta_json: Option<&str>,
) -> Result<BTreeMap<String, RawToken>> {
    let base_flat = flatten_tokens(base_json).context("failed to parse base token JSON")?;
    Ok(match delta_json {
        Some(d) => merge(
            base_flat,
            flatten_tokens(d).context("failed to parse delta token JSON")?,
        ),
        None => base_flat,
    })
}

/// Flatten, merge, and resolve aliases (alpha applied). The merged-then-resolved
/// pipeline shared by [`emit_css`] and [`token_values`].
fn resolve_merged(base_json: &str, delta_json: Option<&str>) -> Result<BTreeMap<String, Token>> {
    let merged = flatten_and_merge(base_json, delta_json)?;
    resolve_aliases(&merged)
}

// ---------------------------------------------------------------------------
// Internal types
// ---------------------------------------------------------------------------

/// A single resolved token ready for CSS emission.
#[derive(Debug, Clone)]
struct Token {
    /// CSS custom property name, e.g. `--bg`
    css_var: String,
    /// Resolved light/base value
    value: String,
    /// Resolved dark value (only set for color tokens with `.dark`)
    dark: Option<String>,
    /// Emit value (and dark) as a quoted CSS string.
    css_string: bool,
}

/// Intermediate (pre-resolved) token from JSON, keyed by `group.name`.
#[derive(Debug, Clone)]
struct RawToken {
    css_var: Option<String>,
    /// Raw `$value` — may be a literal or `"{path}"` alias
    raw_value: Value,
    /// Raw dark override — may also be an alias string
    dark: Option<String>,
    /// Alpha for rgba tint (0.0 – 1.0); only meaningful when `$value` is an alias
    alpha: Option<f64>,
    /// Emit the value as a quoted CSS string (for tokens consumed by `content:`,
    /// e.g. an ornament glyph). From `$extensions.sakka.cssString`.
    css_string: bool,
}

// ---------------------------------------------------------------------------
// Step 1 — flatten JSON into a path → RawToken map
// ---------------------------------------------------------------------------

fn flatten_tokens(json: &str) -> Result<BTreeMap<String, RawToken>> {
    let root: Value = serde_json::from_str(json)?;
    let obj = root.as_object().context("token JSON must be an object")?;

    let mut flat: BTreeMap<String, RawToken> = BTreeMap::new();

    for (group_name, group_val) in obj {
        // Skip the top-level `$description` key.
        if group_name.starts_with('$') {
            continue;
        }
        let group_obj = match group_val.as_object() {
            Some(o) => o,
            None => continue,
        };

        for (token_name, token_val) in group_obj {
            if token_name.starts_with('$') {
                continue;
            }
            let path = format!("{group_name}.{token_name}");
            let raw = parse_raw_token(token_val)
                .with_context(|| format!("failed to parse token at path {path}"))?;
            flat.insert(path, raw);
        }
    }

    Ok(flat)
}

fn parse_raw_token(val: &Value) -> Result<RawToken> {
    let obj = val.as_object().context("token must be an object")?;

    let raw_value = obj.get("$value").cloned().context("token missing $value")?;

    let css_var = obj
        .get("$extensions")
        .and_then(|e| e.get("sakka"))
        .and_then(|s| s.get("cssVar"))
        .and_then(|v| v.as_str())
        .map(str::to_owned);

    let dark = obj
        .get("$extensions")
        .and_then(|e| e.get("sakka"))
        .and_then(|s| s.get("dark"))
        .and_then(|v| v.as_str())
        .map(str::to_owned);

    let alpha = obj
        .get("$extensions")
        .and_then(|e| e.get("sakka"))
        .and_then(|s| s.get("alpha"))
        .and_then(|v| v.as_f64());

    let css_string = obj
        .get("$extensions")
        .and_then(|e| e.get("sakka"))
        .and_then(|s| s.get("cssString"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    Ok(RawToken {
        css_var,
        raw_value,
        dark,
        alpha,
        css_string,
    })
}

// ---------------------------------------------------------------------------
// Step 2 — merge: delta overrides base per path; base-only paths kept
// ---------------------------------------------------------------------------

fn merge(
    base: BTreeMap<String, RawToken>,
    delta: BTreeMap<String, RawToken>,
) -> BTreeMap<String, RawToken> {
    let mut merged = base;
    for (path, raw) in delta {
        merged.insert(path, raw);
    }
    merged
}

// ---------------------------------------------------------------------------
// Step 3 — resolve aliases
// ---------------------------------------------------------------------------

/// Returns a new map with all alias `$value`s resolved to their literal values.
/// Alpha tinting is applied here.
fn resolve_aliases(flat: &BTreeMap<String, RawToken>) -> Result<BTreeMap<String, Token>> {
    let mut resolved: BTreeMap<String, Token> = BTreeMap::new();

    for (path, raw) in flat {
        let css_var = match &raw.css_var {
            Some(v) => v.clone(),
            // No cssVar → skip; we still store the resolved value internally
            // so it can be referenced by aliases.
            None => {
                // Store a placeholder with empty css_var so aliases can find it.
                let value = resolve_value(&raw.raw_value, flat, &resolved, path)?;
                resolved.insert(
                    path.clone(),
                    Token {
                        css_var: String::new(),
                        value,
                        dark: raw.dark.clone(),
                        css_string: raw.css_string,
                    },
                );
                continue;
            }
        };

        let value = resolve_value(&raw.raw_value, flat, &resolved, path)?;
        let value = apply_alpha(&value, raw.alpha, path)?;

        let dark = raw.dark.clone();

        resolved.insert(
            path.clone(),
            Token {
                css_var,
                value,
                dark,
                css_string: raw.css_string,
            },
        );
    }

    Ok(resolved)
}

/// Resolve a single `$value` (literal or alias string).
fn resolve_value(
    raw: &Value,
    flat: &BTreeMap<String, RawToken>,
    already_resolved: &BTreeMap<String, Token>,
    current_path: &str,
) -> Result<String> {
    match raw {
        Value::String(s) => {
            if let Some(alias_path) = parse_alias(s) {
                // Alias reference: look up in already-resolved first (fast path),
                // then fall back to re-resolving the raw value in `flat`.
                if let Some(t) = already_resolved.get(alias_path) {
                    return Ok(t.value.clone());
                }
                // Target hasn't been resolved yet — resolve it now (1 level).
                if let Some(target_raw) = flat.get(alias_path) {
                    return resolve_value(
                        &target_raw.raw_value,
                        flat,
                        already_resolved,
                        alias_path,
                    );
                }
                bail!("token {current_path}: alias '{s}' references unknown path '{alias_path}'");
            }
            Ok(s.clone())
        }
        Value::Number(n) => {
            // Emit integers without decimal point, floats with minimal precision.
            if let Some(i) = n.as_i64() {
                Ok(i.to_string())
            } else if let Some(f) = n.as_f64() {
                Ok(format_float(f))
            } else {
                Ok(n.to_string())
            }
        }
        Value::Bool(b) => Ok(b.to_string()),
        Value::Null => Ok(String::new()),
        other => bail!("token {current_path}: unsupported $value type: {other:?}"),
    }
}

/// Parse `"{group.name}"` → `"group.name"`.  Returns `None` for plain strings.
fn parse_alias(s: &str) -> Option<&str> {
    let s = s.trim();
    if s.starts_with('{') && s.ends_with('}') {
        Some(&s[1..s.len() - 1])
    } else {
        None
    }
}

/// If `alpha` is set and `value` is a `#rrggbb` string, convert to
/// `rgba(r,g,b,alpha)`.  Otherwise return `value` unchanged.
fn apply_alpha(value: &str, alpha: Option<f64>, path: &str) -> Result<String> {
    let Some(a) = alpha else {
        return Ok(value.to_owned());
    };
    let (r, g, b) = hex_to_rgb(value).with_context(|| {
        format!("token {path}: alpha set but value '{value}' is not a valid #rrggbb color")
    })?;
    Ok(format!("rgba({r}, {g}, {b}, {})", format_float(a)))
}

// ---------------------------------------------------------------------------
// Step 4 — emit CSS blocks
// ---------------------------------------------------------------------------

/// Format a token value for a `--var: VALUE;` declaration. A CSS-string token
/// (e.g. an ornament glyph consumed by `content:`) is wrapped in quotes with any
/// embedded quote escaped; every other token emits verbatim. `is_safe_css_value`
/// already bars `\`, `;`, braces, etc., so escaping `"` alone is sufficient.
fn decl_value(value: &str, css_string: bool) -> String {
    if css_string {
        format!("\"{}\"", value.replace('"', "\\\""))
    } else {
        value.to_string()
    }
}

fn emit_blocks(resolved: &BTreeMap<String, Token>) -> Result<String> {
    // Collect tokens that have a cssVar, sorted by path (BTreeMap is already sorted).
    let emittable: Vec<&Token> = resolved
        .values()
        .filter(|t| !t.css_var.is_empty())
        .collect();

    let mut root_lines: Vec<String> = emittable
        .iter()
        .map(|t| format!("  {}: {};", t.css_var, decl_value(&t.value, t.css_string)))
        .collect();
    root_lines.sort();

    let dark_tokens: Vec<&Token> = emittable
        .iter()
        .filter(|t| t.dark.is_some())
        .copied()
        .collect();

    let mut out = String::new();
    out.push_str(":root {\n");
    for line in &root_lines {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("}\n");

    if !dark_tokens.is_empty() {
        let mut dark_lines: Vec<String> = dark_tokens
            .iter()
            .map(|t| {
                format!(
                    "  {}: {};",
                    t.css_var,
                    decl_value(t.dark.as_deref().unwrap(), t.css_string)
                )
            })
            .collect();
        dark_lines.sort();

        out.push_str("[data-theme=\"dark\"] {\n");
        for line in &dark_lines {
            out.push_str(line);
            out.push('\n');
        }
        out.push_str("}\n");
    }

    Ok(out)
}

// ---------------------------------------------------------------------------
// Tiny helpers
// ---------------------------------------------------------------------------

/// Parse `#rrggbb` (with or without `#`) into `(r, g, b)`.
pub(crate) fn hex_to_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let hex = hex.trim().trim_start_matches('#');
    if hex.len() < 6 || !hex.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

/// Format a float without trailing zeros, with at most 6 decimal places.
fn format_float(f: f64) -> String {
    // Use up to 6 significant decimal digits then strip trailing zeros.
    let s = format!("{f:.6}");
    let s = s.trim_end_matches('0');
    // Ensure we keep at least one digit after the decimal point only if
    // there was a fractional part; for whole numbers like 1.0 → "1".
    let s = s.trim_end_matches('.');
    s.to_owned()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // The real vanilla-base token file, embedded at compile time.
    const BASE_JSON: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scaffold/themes/vanilla-base/tokens.json"
    ));

    // Terminal dark theme override (no `dark` keys — it's the canonical dark set).
    // NOTE: uses r##"..."## because the JSON contains "#" as a token value,
    // which would prematurely close r#"..."#.
    const TERMINAL_DELTA: &str = r##"
{
  "color": {
    "paper":  { "$type": "color", "$value": "#0d100e", "$extensions": { "sakka": { "cssVar": "--bg" } } },
    "ink":    { "$type": "color", "$value": "#cfe5d3", "$extensions": { "sakka": { "cssVar": "--fg" } } },
    "accent": { "$type": "color", "$value": "#7fdc8a", "$extensions": { "sakka": { "cssVar": "--accent" } } },
    "rule":   { "$type": "color", "$value": "#1f3a25", "$extensions": { "sakka": { "cssVar": "--border" } } },
    "muted":  { "$type": "color", "$value": "{color.ink}", "$extensions": { "sakka": { "cssVar": "--muted", "alpha": 0.6 } } },
    "panel":  { "$type": "color", "$value": "#0a0d0b", "$extensions": { "sakka": { "cssVar": "--card-bg" } } }
  },
  "type": {
    "font-display": { "$type": "fontFamily", "$value": "ui-monospace, sfmono-regular, menlo, consolas, monospace", "$extensions": { "sakka": { "cssVar": "--font-display" } } },
    "font-body":    { "$type": "fontFamily", "$value": "\"Space Grotesk\", ui-sans-serif, system-ui, sans-serif", "$extensions": { "sakka": { "cssVar": "--font-family" } } }
  },
  "ornament": { "glyph": { "$type": "string", "$value": "#", "$extensions": { "sakka": { "cssVar": "--ornament", "cssString": true } } } }
}
"##;

    // -----------------------------------------------------------------------
    // Focused unit tests
    // -----------------------------------------------------------------------

    #[test]
    fn token_dark_values_returns_color_dark_only() {
        let dark = token_dark_values(BASE_JSON, None).unwrap();
        // Colors carry a `.dark` value in vanilla-base.
        assert_eq!(
            dark.get("color.accent").map(String::as_str),
            Some("#60a5fa")
        );
        assert_eq!(dark.get("color.paper").map(String::as_str), Some("#141414"));
        // Mode-independent tokens (fonts, dimensions, ornament) carry no dark value.
        assert!(
            !dark.contains_key("type.font-body"),
            "font omitted: {dark:?}"
        );
        assert!(
            !dark.contains_key("dimension.radius"),
            "radius omitted: {dark:?}"
        );
    }

    #[test]
    fn emit_overrides_css_emits_dark_block() {
        let light: BTreeMap<String, String> =
            [("color.accent".to_string(), "#ff0000".to_string())].into();
        let dark: BTreeMap<String, String> =
            [("color.accent".to_string(), "#aa0000".to_string())].into();
        let css = emit_overrides_css(BASE_JSON, None, &light, &dark).unwrap();
        assert!(css.contains("--accent: #ff0000;"), "light override: {css}");
        assert!(css.contains("[data-theme=\"dark\"] {"), "dark block: {css}");
        assert!(css.contains("--accent: #aa0000;"), "dark override: {css}");
    }

    #[test]
    fn emit_overrides_css_light_only_when_dark_empty() {
        let light: BTreeMap<String, String> =
            [("color.accent".to_string(), "#ff0000".to_string())].into();
        let css = emit_overrides_css(BASE_JSON, None, &light, &BTreeMap::new()).unwrap();
        assert!(css.contains("--accent: #ff0000;"), "{css}");
        assert!(!css.contains("data-theme"), "no dark block: {css}");
    }

    #[test]
    fn hex_to_rgb_parses_with_hash() {
        assert_eq!(hex_to_rgb("#cfe5d3"), Some((207, 229, 211)));
        assert_eq!(hex_to_rgb("#000000"), Some((0, 0, 0)));
        assert_eq!(hex_to_rgb("#ffffff"), Some((255, 255, 255)));
    }

    #[test]
    fn hex_to_rgb_parses_without_hash() {
        assert_eq!(hex_to_rgb("cfe5d3"), Some((207, 229, 211)));
    }

    #[test]
    fn hex_to_rgb_rejects_invalid() {
        assert_eq!(hex_to_rgb("#xyz"), None);
        assert_eq!(hex_to_rgb("short"), None);
        assert_eq!(hex_to_rgb(""), None);
    }

    #[test]
    fn alias_resolution_two_token_chain() {
        // A minimal JSON with token B aliasing token A.
        // Uses r##"..."## because hex color strings contain "#" which would
        // terminate r#"..."#.
        let json = r##"{
            "color": {
                "base": { "$type": "color", "$value": "#aabbcc", "$extensions": { "sakka": { "cssVar": "--base" } } },
                "alias": { "$type": "color", "$value": "{color.base}", "$extensions": { "sakka": { "cssVar": "--alias" } } }
            }
        }"##;
        let out = emit_css(json, None).unwrap();
        assert!(
            out.contains("--base: #aabbcc;"),
            "base token present: {out}"
        );
        assert!(
            out.contains("--alias: #aabbcc;"),
            "alias resolves to base: {out}"
        );
    }

    #[test]
    fn alpha_tinting_converts_hex_to_rgba() {
        let json = r##"{
            "color": {
                "ink": { "$type": "color", "$value": "#cfe5d3", "$extensions": { "sakka": { "cssVar": "--fg" } } },
                "muted": { "$type": "color", "$value": "{color.ink}", "$extensions": { "sakka": { "cssVar": "--muted", "alpha": 0.6 } } }
            }
        }"##;
        let out = emit_css(json, None).unwrap();
        assert!(
            out.contains("--muted: rgba(207, 229, 211, 0.6);"),
            "alpha tint applied: {out}"
        );
    }

    // -----------------------------------------------------------------------
    // base-only (no delta)
    // -----------------------------------------------------------------------

    #[test]
    fn base_only_root_contains_core_vars() {
        let out = emit_css(BASE_JSON, None).unwrap();

        // Color tokens
        assert!(out.contains("--bg: #fafafa;"), "bg: {out}");
        assert!(out.contains("--fg: #222222;"), "fg: {out}");
        assert!(out.contains("--accent: #2563eb;"), "accent: {out}");

        // Dimension tokens
        assert!(out.contains("--radius: 8px;"), "radius: {out}");
        assert!(out.contains("--max-width: 48rem;"), "max-width: {out}");

        // Typography numeric tokens
        assert!(
            out.contains("--display-weight: 700;"),
            "display-weight: {out}"
        );
        assert!(out.contains("--leading: 1.6;"), "leading: {out}");

        // Ornament is a CSS-string token, so an empty value emits quoted: `--ornament: "";`
        assert!(out.contains("--ornament: \"\";"), "ornament empty: {out}");

        // Font family contains Inter
        assert!(
            out.lines()
                .any(|l| l.contains("--font-family:") && l.contains("Inter")),
            "--font-family contains Inter: {out}"
        );
    }

    #[test]
    fn base_only_dark_block_present() {
        let out = emit_css(BASE_JSON, None).unwrap();

        assert!(
            out.contains("[data-theme=\"dark\"]"),
            "dark block present: {out}"
        );
        assert!(out.contains("--bg: #141414;"), "dark bg: {out}");
        assert!(out.contains("--fg: #e8e8e8;"), "dark fg: {out}");
        assert!(out.contains("--accent: #60a5fa;"), "dark accent: {out}");
        assert!(out.contains("--muted: #888888;"), "dark muted: {out}");
        assert!(out.contains("--border: #2e2e2e;"), "dark border: {out}");
        assert!(out.contains("--card-bg: #1e1e1e;"), "dark card-bg: {out}");
    }

    // -----------------------------------------------------------------------
    // base + terminal delta
    // -----------------------------------------------------------------------

    #[test]
    fn delta_overrides_color_vars() {
        let out = emit_css(BASE_JSON, Some(TERMINAL_DELTA)).unwrap();

        // Delta colors replace base
        assert!(out.contains("--bg: #0d100e;"), "delta bg: {out}");
        assert!(out.contains("--fg: #cfe5d3;"), "delta fg: {out}");
        assert!(out.contains("--accent: #7fdc8a;"), "delta accent: {out}");
        assert!(out.contains("--border: #1f3a25;"), "delta border: {out}");
        assert!(out.contains("--card-bg: #0a0d0b;"), "delta card-bg: {out}");
    }

    #[test]
    fn delta_overrides_ornament() {
        let out = emit_css(BASE_JSON, Some(TERMINAL_DELTA)).unwrap();
        // Ornament is a CSS-string token → emitted quoted.
        assert!(out.contains("--ornament: \"#\";"), "ornament hash: {out}");
    }

    #[test]
    fn css_string_token_emits_quoted_and_escapes() {
        // A token flagged cssString is consumed by `content:`, so it must emit
        // quoted, with any embedded quote escaped — never bare.
        let json = r##"{
            "ornament": {
                "glyph": { "$type": "string", "$value": "> ", "$extensions": { "sakka": { "cssVar": "--ornament", "cssString": true } } },
                "quote": { "$type": "string", "$value": "a\"b", "$extensions": { "sakka": { "cssVar": "--quote", "cssString": true } } }
            }
        }"##;
        let out = emit_css(json, None).unwrap();
        assert!(out.contains("--ornament: \"> \";"), "quoted glyph: {out}");
        assert!(out.contains("--quote: \"a\\\"b\";"), "escaped quote: {out}");
    }

    #[test]
    fn delta_overrides_font_vars() {
        let out = emit_css(BASE_JSON, Some(TERMINAL_DELTA)).unwrap();

        assert!(
            out.lines()
                .any(|l| l.contains("--font-display:") && l.contains("ui-monospace")),
            "--font-display contains ui-monospace: {out}"
        );
        assert!(
            out.lines()
                .any(|l| l.contains("--font-family:") && l.contains("Space Grotesk")),
            "--font-family contains Space Grotesk: {out}"
        );
    }

    #[test]
    fn delta_inherits_base_vars() {
        let out = emit_css(BASE_JSON, Some(TERMINAL_DELTA)).unwrap();

        // These are in base only — must be inherited
        assert!(
            out.contains("--max-width: 48rem;"),
            "inherited max-width: {out}"
        );
        assert!(out.contains("--radius: 8px;"), "inherited radius: {out}");

        // --font-meta is only in base
        assert!(
            out.lines().any(|l| l.contains("--font-meta:")),
            "inherited --font-meta: {out}"
        );
    }

    #[test]
    fn delta_alias_resolves_against_merged_ink() {
        // `muted` aliases `color.ink`; in the merged set `ink` is #cfe5d3 (delta override).
        // Alpha 0.6 → rgba(207, 229, 211, 0.6)
        let out = emit_css(BASE_JSON, Some(TERMINAL_DELTA)).unwrap();
        assert!(
            out.contains("--muted: rgba(207, 229, 211, 0.6);"),
            "muted rgba from delta ink: {out}"
        );
    }

    #[test]
    fn no_dark_block_when_no_dark_values() {
        // A minimal token set with no dark values should NOT emit a dark block.
        let json = r##"{
            "color": {
                "bg": { "$type": "color", "$value": "#ffffff", "$extensions": { "sakka": { "cssVar": "--bg" } } }
            }
        }"##;
        let out = emit_css(json, None).unwrap();
        assert!(
            !out.contains("[data-theme"),
            "no dark block expected: {out}"
        );
    }

    #[test]
    fn token_without_css_var_is_skipped_in_output() {
        // A token with no cssVar must not appear in CSS output but must be
        // resolvable as an alias target.
        let json = r##"{
            "color": {
                "hidden": { "$type": "color", "$value": "#aabbcc" },
                "visible": { "$type": "color", "$value": "{color.hidden}", "$extensions": { "sakka": { "cssVar": "--visible" } } }
            }
        }"##;
        let out = emit_css(json, None).unwrap();
        assert!(
            out.contains("--visible: #aabbcc;"),
            "alias from hidden token: {out}"
        );
        // The hidden token's value should not be emitted as a bare line
        let lines: Vec<&str> = out.lines().collect();
        let has_hidden_decl = lines.iter().any(|l| {
            let t = l.trim();
            // Would appear as a line with no var name prefix but the bare value
            // shouldn't show up as a declaration.
            t.starts_with("#aabbcc")
        });
        assert!(!has_hidden_decl, "hidden token emitted unexpectedly: {out}");
    }

    // -----------------------------------------------------------------------
    // New foundation tests
    // -----------------------------------------------------------------------

    #[test]
    fn emit_css_errors_on_malformed_json() {
        let result = emit_css("{ not valid json", None);
        assert!(result.is_err(), "expected Err on malformed JSON, got Ok");
    }

    #[test]
    fn emit_css_errors_on_unknown_alias() {
        // A token whose $value references a path that does not exist in the
        // token set. The resolver should bail with an error.
        //
        // FINDING: The emitter DOES return Err for unknown aliases — confirmed.
        // The bail!() in resolve_value is reached when `flat.get(alias_path)`
        // returns None, so the contract holds.
        let json = r##"{
            "color": {
                "ghost": {
                    "$type": "color",
                    "$value": "{color.does_not_exist}",
                    "$extensions": { "sakka": { "cssVar": "--ghost" } }
                }
            }
        }"##;
        let result = emit_css(json, None);
        assert!(
            result.is_err(),
            "expected Err for unknown alias '{{color.does_not_exist}}', got Ok: {:?}",
            result.ok()
        );
        let msg = result.unwrap_err().to_string();
        assert!(
            msg.contains("does_not_exist"),
            "error message should name the bad alias path, got: {msg}"
        );
    }

    #[test]
    fn font_family_value_preserved_verbatim() {
        // Font-family values contain quotes and commas; the emitter must pass
        // them through as-is — no escaping, no stripping.
        let json = r##"{
            "type": {
                "display": {
                    "$type": "fontFamily",
                    "$value": "\"Source Serif 4\", Georgia, serif",
                    "$extensions": { "sakka": { "cssVar": "--font-display" } }
                }
            }
        }"##;
        let out = emit_css(json, None).unwrap();
        assert!(
            out.contains(r#"--font-display: "Source Serif 4", Georgia, serif;"#),
            "font-family value must be emitted verbatim: {out}"
        );
    }

    #[test]
    fn vanilla_base_emits_all_identity_vars() {
        // Completeness guard: every CSS custom property in the published
        // vocabulary must appear in the base emit output.
        let out = emit_css(BASE_JSON, None).unwrap();

        let expected: &[&str] = &[
            "--bg",
            "--fg",
            "--accent",
            "--muted",
            "--border",
            "--card-bg",
            "--font-display",
            "--font-family",
            "--font-meta",
            "--display-weight",
            "--display-style",
            "--display-transform",
            "--display-tracking",
            "--font-size-body",
            "--leading",
            "--radius",
            "--max-width",
            "--ornament",
        ];

        for var in expected {
            // Each var must appear as a CSS declaration (`--var:`)
            let needle = format!("{var}:");
            assert!(
                out.contains(&needle),
                "missing identity var {var} in base emit output; got:\n{out}"
            );
        }
    }

    #[test]
    fn emit_is_deterministic() {
        // Two independent calls with the same input must produce byte-identical
        // output. This guards against non-deterministic iteration (e.g. HashMap).
        let first = emit_css(BASE_JSON, None).unwrap();
        let second = emit_css(BASE_JSON, None).unwrap();
        assert_eq!(first, second, "emit_css output must be deterministic");
    }

    // -----------------------------------------------------------------------
    // Override resolution (per-scope customization)
    // -----------------------------------------------------------------------

    #[test]
    fn token_css_vars_maps_paths_across_inheritance() {
        // A path defined only in the delta (terminal) and one defined only in
        // base (radius) must both resolve to their cssVar through the merge.
        let map = token_css_vars(BASE_JSON, Some(TERMINAL_DELTA)).unwrap();
        assert_eq!(
            map.get("color.accent").map(String::as_str),
            Some("--accent")
        );
        assert_eq!(
            map.get("dimension.radius").map(String::as_str),
            Some("--radius")
        );
    }

    #[test]
    fn token_css_strings_lists_only_cssstring_tokens() {
        // The ornament glyph is the one cssString token (a CSS string literal for
        // `content:`); the editor quotes it on preview injection.
        let strings = token_css_strings(BASE_JSON, None).unwrap();
        assert_eq!(strings, vec!["--ornament".to_string()]);
    }

    #[test]
    fn token_values_resolves_with_inheritance() {
        // Current value of an overridden-in-delta token and an inherited-from-base
        // token, both visible before any user override.
        let vals = token_values(BASE_JSON, Some(TERMINAL_DELTA)).unwrap();
        assert_eq!(
            vals.get("color.accent").map(String::as_str),
            Some("#7fdc8a")
        );
        assert_eq!(
            vals.get("dimension.radius").map(String::as_str),
            Some("8px")
        );
    }

    #[test]
    fn emit_overrides_css_emits_only_overridden_vars() {
        let mut overrides = BTreeMap::new();
        overrides.insert("color.accent".to_string(), "#ffb000".to_string());
        let css = emit_overrides_css(
            BASE_JSON,
            Some(TERMINAL_DELTA),
            &overrides,
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(
            css.contains("--accent: #ffb000;"),
            "override emitted: {css}"
        );
        // Only the overridden var — not the rest of the vocabulary.
        assert!(
            !css.contains("--bg:"),
            "non-overridden var must not emit: {css}"
        );
        assert!(css.starts_with(":root {"), "wrapped in :root block: {css}");
    }

    #[test]
    fn emit_overrides_css_skips_unknown_and_unsafe() {
        let mut overrides = BTreeMap::new();
        overrides.insert("color.accent".to_string(), "#ffb000".to_string()); // valid
        overrides.insert("color.nonsense".to_string(), "#000000".to_string()); // unknown path
        overrides.insert("color.paper".to_string(), "red;}body{x:y".to_string()); // unsafe value
        let css = emit_overrides_css(
            BASE_JSON,
            Some(TERMINAL_DELTA),
            &overrides,
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(
            css.contains("--accent: #ffb000;"),
            "valid override kept: {css}"
        );
        assert!(!css.contains("nonsense"), "unknown path dropped: {css}");
        assert!(!css.contains("body{"), "unsafe value dropped: {css}");
        assert!(
            !css.contains("--bg:"),
            "paper override dropped (unsafe): {css}"
        );
    }

    #[test]
    fn emit_overrides_css_empty_yields_empty_string() {
        let css = emit_overrides_css(
            BASE_JSON,
            Some(TERMINAL_DELTA),
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(css.is_empty(), "no overrides → empty CSS, got: {css:?}");
    }

    #[test]
    fn is_safe_css_value_accepts_real_values() {
        for v in [
            "#ffb000",
            "rgba(207, 229, 211, 0.6)",
            "\"Space Grotesk\", sans-serif",
            "0.5rem",
            "16px",
            "#",
        ] {
            assert!(is_safe_css_value(v), "should accept {v:?}");
        }
    }

    #[test]
    fn is_safe_css_value_accepts_empty() {
        // Empty clears a token (a blank ornament glyph = "no prompt"); it is
        // injection-free and must be accepted, not rejected as "unsafe".
        assert!(is_safe_css_value(""), "empty clears the token");
        assert!(is_safe_css_value("   "), "whitespace-only trims to empty");
    }

    #[test]
    fn is_safe_css_value_rejects_injection() {
        for v in [
            "red; }",
            "red;}body{display:none}",
            "blue} @import 'evil'",
            "url(http://evil.example/x)",
            "/* comment */ red",
            "a\nb",
            "<script>",
        ] {
            assert!(!is_safe_css_value(v), "should reject {v:?}");
        }
        // Over the length cap.
        assert!(
            !is_safe_css_value(&"a".repeat(300)),
            "should reject overlong value"
        );
    }
}
