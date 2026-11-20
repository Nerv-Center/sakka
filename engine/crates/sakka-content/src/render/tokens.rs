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
/// least one color token carries a `dark` value) by the dark values in a
/// `[data-theme="dark"] { … }` block and again in an OS-dark
/// `@media (prefers-color-scheme: dark)` block for pages with no saved choice.
/// Declarations within each block are sorted by token path for determinism.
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

/// Emit the CSS applying user `overrides` (light mode, token-path → value) and
/// `dark_overrides` (dark mode) on top of a theme, mapping each path to its CSS
/// custom property via the theme's vocabulary. Only overridden, *known*, *safe*
/// properties are emitted, so the result cascades over the theme's base
/// stylesheet. Returns an empty string when nothing emits.
///
/// - A light override of a token that has a dark value applies in light mode
///   only, so dark pages keep the theme's dark value unless `dark_overrides`
///   sets one.
/// - A light override of a token without a dark value (fonts, dimensions)
///   applies in both modes: there is no dark value to keep, and the editor
///   edits these tokens in light mode only.
/// - Dark overrides apply in dark mode only.
///
/// Light and dark mode are matched both ways a page can be in them: the
/// reader's saved `data-theme` choice, and the OS preference when no choice is
/// saved. Each mode-gated rule is at least as specific as the theme's matching
/// rule and comes later, so it wins.
pub fn emit_overrides_css(
    base_json: &str,
    delta_json: Option<&str>,
    overrides: &BTreeMap<String, String>,
    dark_overrides: &BTreeMap<String, String>,
) -> Result<String> {
    let merged = flatten_and_merge(base_json, delta_json)?;
    // The sorted declarations of the overrides whose token passes `keep`.
    let lines = |ovr: &BTreeMap<String, String>, keep: &dyn Fn(&RawToken) -> bool| {
        let mut lines: Vec<String> = ovr
            .iter()
            .filter_map(|(path, val)| {
                let raw = merged.get(path).filter(|raw| keep(raw))?;
                if !is_safe_token_value(raw.css_string, val) {
                    return None;
                }
                let cv = raw.css_var.as_deref()?;
                Some(format!("  {cv}: {};", decl_value(val, raw.css_string)))
            })
            .collect();
        lines.sort();
        lines
    };
    let both_modes = lines(overrides, &|raw| raw.dark.is_none());
    let light_only = lines(overrides, &|raw| raw.dark.is_some());
    let dark_only = lines(dark_overrides, &|_| true);

    let mut out = String::new();
    if !both_modes.is_empty() {
        push_rule(&mut out, "", ":root", &both_modes);
    }
    if !light_only.is_empty() {
        push_light_rules(&mut out, &light_only);
    }
    if !dark_only.is_empty() {
        push_dark_rules(&mut out, &dark_only);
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
    is_safe_css_text(value) && is_balanced(value.trim())
}

/// Whether a token override value is safe to emit for its token. A `cssString`
/// token is emitted quoted with its quotes escaped ([`decl_value`]), so brackets
/// and quotes inside it are text and need not balance; every other check still
/// applies. Other tokens get [`is_safe_css_value`].
pub fn is_safe_token_value(css_string: bool, value: &str) -> bool {
    if css_string {
        is_safe_css_text(value)
    } else {
        is_safe_css_value(value)
    }
}

/// The checks shared by every emitted value: bounded length, and nothing that
/// ends the declaration or starts an at-rule, comment, markup or `url(...)`.
fn is_safe_css_text(value: &str) -> bool {
    let v = value.trim();
    // Empty is allowed — it clears a token (e.g. a blank ornament glyph = "no
    // prompt"); empty carries no injection vector. Only the content is gated.
    v.len() <= 256
        && !v.contains(['{', '}', ';', '<', '>', '\\', '@'])
        && !v.chars().any(char::is_control)
        && !v.contains("/*")
        && !v.contains("*/")
        && !v.to_ascii_lowercase().contains("url(")
}

/// Whether every `(` and `[` closes in order and every quote closes, outside
/// quoted strings. An unclosed one opens a CSS function, block or string that
/// swallows every later rule of the sheet.
fn is_balanced(value: &str) -> bool {
    let mut open: Vec<char> = Vec::new();
    let mut quote: Option<char> = None;
    for c in value.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(' | '[') => open.push(c),
            (None, ')') if open.pop() != Some('(') => return false,
            (None, ']') if open.pop() != Some('[') => return false,
            _ => {}
        }
    }
    open.is_empty() && quote.is_none()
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
        let Some(group_obj) = group_val.as_object() else {
            continue;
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
    push_rule(&mut out, "", ":root", &root_lines);

    if !dark_tokens.is_empty() {
        let mut dark_lines: Vec<String> = dark_tokens
            .iter()
            .map(|t| {
                format!(
                    "  {}: {};",
                    t.css_var,
                    decl_value(
                        t.dark
                            .as_deref()
                            .expect("filtered to tokens with a dark value"),
                        t.css_string
                    )
                )
            })
            .collect();
        dark_lines.sort();

        push_dark_rules(&mut out, &dark_lines);
    }

    Ok(out)
}

/// Selector of the reader's explicit dark choice (`<html data-theme="dark">`,
/// set by the theme toggle).
const DARK_SELECTOR: &str = "[data-theme=\"dark\"]";
/// Media query and selector of the automatic dark mode: no saved choice and an
/// OS that prefers dark. Mirrors the base theme's own `style.css` rule.
const AUTO_DARK_MEDIA: &str = "@media (prefers-color-scheme: dark)";
const AUTO_DARK_SELECTOR: &str = ":root:not([data-theme=\"light\"])";
/// Selector of the reader's explicit light choice.
const LIGHT_SELECTOR: &str = ":root[data-theme=\"light\"]";
/// Media query and selector of the automatic light mode: the exact complement
/// of the automatic dark mode, so no page is in both.
const AUTO_LIGHT_MEDIA: &str = "@media not all and (prefers-color-scheme: dark)";
const AUTO_LIGHT_SELECTOR: &str = ":root:not([data-theme=\"dark\"])";

/// Append `selector { lines }`, every line prefixed by `indent`.
fn push_rule(out: &mut String, indent: &str, selector: &str, lines: &[String]) {
    out.push_str(&format!("{indent}{selector} {{\n"));
    for line in lines {
        out.push_str(indent);
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(&format!("{indent}}}\n"));
}

/// `lines` (`  --var: value;` declarations) as rules for both ways a page is
/// dark, with the selectors the token sheets use. Other generated sheets use
/// it so their dark values apply exactly where the token colours turn dark.
pub fn dark_mode_rules(lines: &[String]) -> String {
    let mut out = String::new();
    push_dark_rules(&mut out, lines);
    out
}

/// Append `lines` for both ways a page is dark: the explicit `data-theme`
/// choice, and the OS preference when no choice is saved. The token sheets
/// come after the base theme's layer, so they beat its dark rules; without
/// the media rule an OS-dark page would get the light token values.
fn push_dark_rules(out: &mut String, lines: &[String]) {
    push_rule(out, "", DARK_SELECTOR, lines);
    out.push_str(&format!("{AUTO_DARK_MEDIA} {{\n"));
    push_rule(out, "  ", AUTO_DARK_SELECTOR, lines);
    out.push_str("}\n");
}

/// Append `lines` for both ways a page is light: the explicit `data-theme`
/// choice, and no saved dark choice with an OS that doesn't prefer dark.
fn push_light_rules(out: &mut String, lines: &[String]) {
    push_rule(out, "", LIGHT_SELECTOR, lines);
    out.push_str(&format!("{AUTO_LIGHT_MEDIA} {{\n"));
    push_rule(out, "  ", AUTO_LIGHT_SELECTOR, lines);
    out.push_str("}\n");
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
mod tests;
