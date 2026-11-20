#![allow(
    clippy::unwrap_in_result,
    reason = "a broken fixture should panic, not return an error the code under test handles"
)]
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
    assert!(
        !css.contains("[data-theme=\"dark\"] {"),
        "no dark block: {css}"
    );
    assert!(
        !css.contains(":root:not([data-theme=\"light\"])"),
        "no OS-dark block: {css}"
    );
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

// -----------------------------------------------------------------------
// Light / dark mode cascade
//
// A page is in dark mode when `<html data-theme="dark">` is set (the reader's
// toggle, saved in localStorage) or when no choice is saved and the OS prefers
// dark (`@media (prefers-color-scheme: dark)`). `ModeCase` covers every
// combination; `computed` resolves a custom property on `<html>` the way a
// browser does for these sheets: matching rules, then specificity, then source
// order. The theme's own `@layer theme` rules are not modelled: the token
// sheets are unlayered, so they win over layered rules whatever the selector.
// -----------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct ModeCase {
    attr: Option<&'static str>,
    os_dark: bool,
}

const LIGHT_CASES: [ModeCase; 3] = [
    ModeCase {
        attr: Some("light"),
        os_dark: false,
    },
    ModeCase {
        attr: Some("light"),
        os_dark: true,
    },
    ModeCase {
        attr: None,
        os_dark: false,
    },
];

const DARK_CASES: [ModeCase; 3] = [
    ModeCase {
        attr: Some("dark"),
        os_dark: false,
    },
    ModeCase {
        attr: Some("dark"),
        os_dark: true,
    },
    ModeCase {
        attr: None,
        os_dark: true,
    },
];

/// Whether a media query applies. Panics on any query the emitters should not
/// produce, so a new form has to be modelled here before it can pass.
fn media_matches(query: &str, case: ModeCase) -> bool {
    match query {
        "@media (prefers-color-scheme: dark)" => case.os_dark,
        "@media not all and (prefers-color-scheme: dark)" => !case.os_dark,
        other => panic!("unmodelled media query: {other}"),
    }
}

/// `(matches, specificity)` of a selector list against `<html>`.
fn selector_matches(selector_list: &str, case: ModeCase) -> (bool, u32) {
    let mut best: Option<u32> = None;
    for selector in selector_list.split(',').map(str::trim) {
        let (matches, specificity) = match selector {
            ":root" => (true, 10),
            "[data-theme=\"dark\"]" => (case.attr == Some("dark"), 10),
            ":root[data-theme=\"light\"]" => (case.attr == Some("light"), 20),
            ":root[data-theme=\"dark\"]" => (case.attr == Some("dark"), 20),
            ":root:not([data-theme=\"light\"])" => (case.attr != Some("light"), 20),
            ":root:not([data-theme=\"dark\"])" => (case.attr != Some("dark"), 20),
            other => panic!("unmodelled selector: {other}"),
        };
        if matches {
            best = Some(best.map_or(specificity, |b| b.max(specificity)));
        }
    }
    (best.is_some(), best.unwrap_or(0))
}

/// The value `var` computes to on `<html>` for `css` in `case`.
fn computed(css: &str, var: &str, case: ModeCase) -> Option<String> {
    // (specificity, source order, value) of the winning declaration so far.
    let mut winner: Option<(u32, usize, String)> = None;
    let mut order = 0usize;
    let mut media: Option<String> = None;
    let mut rest = css;
    while let Some(open) = rest.find('{') {
        let prelude = rest[..open].trim().to_string();
        rest = &rest[open + 1..];
        if prelude.starts_with("@media") {
            media = Some(prelude);
            continue;
        }
        let close = rest.find('}').expect("unclosed rule");
        let body = &rest[..close];
        rest = &rest[close + 1..];
        let media_ok = media.as_deref().is_none_or(|q| media_matches(q, case));
        let (sel_ok, specificity) = selector_matches(&prelude, case);
        for decl in body.split(';') {
            let Some((name, value)) = decl.split_once(':') else {
                continue;
            };
            if name.trim() != var {
                continue;
            }
            order += 1;
            if media_ok
                && sel_ok
                && winner
                    .as_ref()
                    .is_none_or(|(s, o, _)| (specificity, order) >= (*s, *o))
            {
                winner = Some((specificity, order, value.trim().to_string()));
            }
        }
        // A closing brace right after a rule inside @media ends the media block.
        let trimmed = rest.trim_start();
        if media.is_some() && trimmed.starts_with('}') {
            media = None;
            rest = &trimmed[1..];
        }
    }
    winner.map(|(_, _, v)| v)
}

fn assert_mode(css: &str, var: &str, cases: &[ModeCase], expected: &str) {
    for case in cases {
        assert_eq!(
            computed(css, var, *case).as_deref(),
            Some(expected),
            "{var} in {case:?}\n{css}"
        );
    }
}

#[test]
fn theme_dark_values_apply_when_the_os_prefers_dark() {
    let css = emit_css(BASE_JSON, None).unwrap();
    assert_mode(&css, "--accent", &LIGHT_CASES, "#2563eb");
    assert_mode(&css, "--accent", &DARK_CASES, "#60a5fa");
}

/// The theme's built token sheet followed by the per-scope override sheet, in
/// the order a page links them.
fn page_css(light: &[(&str, &str)], dark: &[(&str, &str)]) -> String {
    let to_map = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    let theme = emit_css(BASE_JSON, None).unwrap();
    let overrides = emit_overrides_css(BASE_JSON, None, &to_map(light), &to_map(dark)).unwrap();
    format!("{theme}{overrides}")
}

#[test]
fn light_override_applies_in_light_mode_only() {
    let css = page_css(&[("color.accent", "#ff0000")], &[]);
    assert_mode(&css, "--accent", &LIGHT_CASES, "#ff0000");
    assert_mode(&css, "--accent", &DARK_CASES, "#60a5fa");
}

#[test]
fn dark_override_applies_in_dark_mode_only() {
    let css = page_css(&[], &[("color.accent", "#aa0000")]);
    assert_mode(&css, "--accent", &LIGHT_CASES, "#2563eb");
    assert_mode(&css, "--accent", &DARK_CASES, "#aa0000");
}

#[test]
fn light_and_dark_overrides_each_apply_in_their_mode() {
    let css = page_css(
        &[("color.accent", "#ff0000")],
        &[("color.accent", "#aa0000")],
    );
    assert_mode(&css, "--accent", &LIGHT_CASES, "#ff0000");
    assert_mode(&css, "--accent", &DARK_CASES, "#aa0000");
}

#[test]
fn override_of_a_token_without_dark_value_applies_in_both_modes() {
    // Radius has no dark value, so the editor edits it in light mode only; the
    // edit has to reach dark pages too.
    let css = page_css(&[("dimension.radius", "20px")], &[]);
    assert_mode(&css, "--radius", &LIGHT_CASES, "20px");
    assert_mode(&css, "--radius", &DARK_CASES, "20px");
}

/// An unbalanced bracket or quote opens a CSS function, block or string that
/// swallows every later rule in the override sheet, including the dark ones.
#[test]
fn is_safe_css_value_rejects_unbalanced_brackets_and_quotes() {
    for value in ["x(", "\"x", "'x", "[x", "x)", "x]", ")(", "a(b]", "\"a'"] {
        assert!(!is_safe_css_value(value), "{value:?} must be rejected");
    }
    for value in [
        "calc(1px + 2px)",
        "\"Inter\", sans-serif",
        "'Georgia', serif",
        "rgb(0 0 0 / 12%)",
        "\"a (b\"",
        "",
    ] {
        assert!(is_safe_css_value(value), "{value:?} must pass");
    }
}

#[test]
fn is_safe_css_value_rejects_every_control_character() {
    for value in ["a\x0Cb", "a\x0Bb", "a\x00b", "a\x7Fb", "a\u{85}b"] {
        assert!(!is_safe_css_value(value), "{value:?} must be rejected");
    }
}

/// A cssString token (an ornament glyph) is emitted quoted and escaped, so an
/// unbalanced bracket or quote inside it is just text.
#[test]
fn a_css_string_override_may_hold_brackets_and_quotes() {
    for glyph in ["(", "[", "'", "\""] {
        let light: BTreeMap<String, String> =
            [("ornament.glyph".to_string(), glyph.to_string())].into();
        let css = emit_overrides_css(BASE_JSON, None, &light, &BTreeMap::new()).unwrap();
        let expected = format!("--ornament: \"{}\";", glyph.replace('"', "\\\""));
        assert!(css.contains(&expected), "{glyph:?}: {css}");
        assert!(is_safe_token_value(true, glyph), "{glyph:?}");
    }
    // Outside a quoted string the same value still opens a function.
    assert!(!is_safe_token_value(false, "("));
    // Everything else the CSS check refuses is still refused.
    assert!(!is_safe_token_value(true, "a;b"));
    assert!(!is_safe_token_value(true, "a\x0Cb"));
}
