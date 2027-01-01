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
        CardRegion::Chrome,
        CardRegion::Eyebrow,
        CardRegion::Title,
        CardRegion::Desc,
        CardRegion::Footer,
        CardRegion::Meta,
        CardRegion::Body,
    ] {
        assert_eq!(serde_str(serde_json::to_value(r).unwrap()), region(r));
    }
    for s in [
        CardSource::Name,
        CardSource::Description,
        CardSource::Slug,
        CardSource::BasePath,
        CardSource::SpaceType,
        CardSource::PostCount,
        CardSource::LatestTitle,
        CardSource::LatestDate,
        CardSource::Visual,
        CardSource::CardLabel,
    ] {
        assert_eq!(serde_str(serde_json::to_value(s).unwrap()), source(s));
    }
    {
        let e = CardEffect::Goo;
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
        PostSource::Title,
        PostSource::Summary,
        PostSource::Cover,
        PostSource::Tags,
        PostSource::Date,
        PostSource::ReadTime,
        PostSource::SpaceName,
    ] {
        assert_eq!(serde_str(serde_json::to_value(s).unwrap()), post_source(s));
    }
}

fn tmp_dir(suffix: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sakka_manifest_test_{suffix}_{}",
        std::process::id()
    ));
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
    assert!(!m.components.contains_key("buttons"));
}

#[test]
fn manifest_parses_layout_defaults() {
    let m: ThemeManifest =
        toml::from_str("[layout]\nmax_width = 60\nsticky_nav = true\ntoc = \"none\"\n").unwrap();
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
        ThemeManifest::load(&dir)
            .unwrap()
            .unwrap()
            .card
            .unwrap()
            .slots[0]
            .effect,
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
    assert!(
        ThemeManifest::load(&dir2)
            .unwrap()
            .unwrap()
            .card
            .unwrap()
            .slots[0]
            .effect
            .is_none()
    );
    fs::remove_dir_all(&dir2).ok();

    // an unknown effect is rejected at parse time (the allowlist boundary).
    let dir3 = tmp_dir("card_effect_bad");
    fs::write(
        dir3.join("theme.toml"),
        "[card]\nstyle = \"x\"\nslots = [ { region = \"title\", source = \"name\", effect = \"sparkle\" } ]\n",
    )
    .unwrap();
    assert!(
        ThemeManifest::load(&dir3).is_err(),
        "unknown effect must be rejected"
    );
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
    fs::write(
        dir.join("theme.toml"),
        "inherits = \"base\"\nbogus = true\n",
    )
    .unwrap();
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
    let chapter = m
        .cards
        .get("chapter")
        .expect("catalog entry 'chapter' must be present");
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
    let terminal_dir = std::path::Path::new(manifest_dir).join("../../scaffold/themes/terminal");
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
    assert!(
        !card.slots.is_empty(),
        "terminal card declares content slots"
    );
}

#[test]
fn scaffold_vanilla_base_manifest_matches_vocabulary() {
    // The inheritance root's editable surface must reference only real
    // tokens — a typo'd path would offer a control the validate-overrides
    // gate then rejects at save time.
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let vb_dir = std::path::Path::new(manifest_dir).join("../../scaffold/themes/vanilla-base");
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
        assert!(
            vocab.contains_key(path),
            "editable token '{path}' is not in tokens.json"
        );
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

    let themes_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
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
            let Ok(entries) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().and_then(|x| x.to_str()) == Some("css")
                    && let Ok(s) = std::fs::read_to_string(&p)
                {
                    out.push_str(&s);
                    out.push('\n');
                }
            }
        }
        out
    }

    let themes_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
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
    let terminal_dir = std::path::Path::new(manifest_dir).join("../../scaffold/themes/terminal");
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
    assert_eq!(
        m.structure_defaults().get("chrome").map(String::as_str),
        Some("on")
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn json_schema_describes_manifest() {
    let schema = ThemeManifest::json_schema();
    let s = serde_json::to_string(&schema).unwrap();

    // Every documented top-level property must appear.
    for key in [
        "name",
        "inherits",
        "tokens",
        "editable",
        "presets",
        "structure",
        "card",
        "meta",
    ] {
        assert!(
            s.contains(&format!("\"{key}\"")),
            "schema must mention `{key}`"
        );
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
    for source in [
        "name",
        "description",
        "slug",
        "base_path",
        "space_type",
        "post_count",
        "latest_title",
        "latest_date",
    ] {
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

#[test]
fn load_rejects_a_token_file_outside_the_theme_or_a_parent_outside_the_themes() {
    let dir = tmp_dir("outside_paths");
    let load = |manifest: &str| {
        fs::write(dir.join("theme.toml"), manifest).unwrap();
        ThemeManifest::load(&dir)
    };
    for manifest in [
        "tokens = '../tokens.json'",
        "tokens = 'data/../../tokens.json'",
        "tokens = '/tokens.json'",
        "tokens = 'C:tokens.json'",
        "tokens = 'C:\\tokens.json'",
        "tokens = '..\\tokens.json'",
        "tokens = ''",
        "inherits = '..'",
        "inherits = '../outside'",
        "inherits = 'base/nested'",
        "inherits = '/outside'",
        "inherits = 'C:outside'",
        "inherits = ''",
    ] {
        assert!(load(manifest).is_err(), "{manifest}");
    }
    for manifest in [
        "tokens = 'tokens.json'",
        "tokens = 'data/tokens.v2.json'",
        "inherits = 'vanilla-base'",
    ] {
        assert!(load(manifest).unwrap().is_some(), "{manifest}");
    }
    fs::remove_dir_all(&dir).ok();
}
