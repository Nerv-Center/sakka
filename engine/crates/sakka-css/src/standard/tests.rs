use super::*;
use lightningcss::selector::{Component, Selector};
use lightningcss::stylesheet::{ParserOptions, StyleSheet};
use lightningcss::visit_types;
use lightningcss::visitor::{Visit, VisitTypes, Visitor};
use std::collections::BTreeSet;
use std::convert::Infallible;
use std::path::PathBuf;

fn class_pattern_ok(class: &str) -> bool {
    // ^[a-z][a-z0-9]*(-[a-z0-9]+)*(--[a-z0-9]+(-[a-z0-9]+)*)?$
    fn words(s: &str) -> bool {
        !s.is_empty()
            && s.split('-').all(|w| {
                !w.is_empty()
                    && w.chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            })
    }
    let (head, variant) = match class.split_once("--") {
        Some((h, v)) => (h, Some(v)),
        None => (class, None),
    };
    head.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && words(head)
        && variant.is_none_or(words)
}

#[test]
fn embedded_standard_is_valid() {
    assert_eq!(standard().validate(), Vec::<String>::new());
}

#[test]
fn generated_classes_match_the_stylelint_pattern() {
    for class in standard().classes() {
        assert!(class_pattern_ok(&class), "bad class name: {class}");
    }
    assert!(class_pattern_ok("sakka-card--wide"));
    assert!(!class_pattern_ok("sakka-card__title"));
    assert!(!class_pattern_ok("Sakka-card"));
}

#[test]
fn generated_classes_are_unique() {
    let s = standard();
    let mut seen = BTreeSet::new();
    for o in &s.objects {
        let mut names = vec![format!("sakka-{}", o.name)];
        names.extend(
            o.parts
                .iter()
                .map(|p| format!("sakka-{}-{}", o.name, p.name)),
        );
        names.extend(
            o.variants
                .iter()
                .map(|v| format!("sakka-{}--{}", o.name, v.name)),
        );
        for n in names {
            assert!(seen.insert(n.clone()), "class generated twice: {n}");
        }
    }
}

#[test]
fn colliding_classes_are_reported() {
    let mut s = standard().clone();
    let mut card_title = s.objects[0].clone();
    card_title.name = "card-title".into();
    s.objects.push(card_title);
    let mut card = s.object("card").unwrap().clone();
    card.parts.push(Part {
        name: "title".into(),
        element: None,
        description: "x".into(),
    });
    s.objects.retain(|o| o.name != "card");
    s.objects.push(card);
    assert!(
        s.validate().iter().any(|p| p.contains("sakka-card-title")),
        "{:?}",
        s.validate()
    );
}

#[test]
fn value_settings_have_unique_vars() {
    let s = standard();
    let mut seen = BTreeSet::new();
    for o in &s.objects {
        for set in o.settings.iter().filter(|x| x.attr.is_none()) {
            let var = s.setting_var(&o.name, &set.name).unwrap();
            assert!(seen.insert(var.clone()), "duplicate var {var}");
        }
    }
}

#[test]
fn settings_use_exactly_one_of_var_or_attr() {
    for o in &standard().objects {
        for set in &o.settings {
            assert!(
                !(set.var.is_some() && set.attr.is_some()),
                "{}.{} has both var and attr",
                o.name,
                set.name
            );
        }
    }
    let mut s = standard().clone();
    s.objects[0].settings.push(Setting {
        name: "both".into(),
        var: Some("--x".into()),
        attr: Some("data-x".into()),
        kind: ValueKind::Text,
        responsive: false,
        stateful: false,
        description: "x".into(),
    });
    assert!(s.validate().iter().any(|p| p.contains("both")));
}

#[test]
fn default_setting_var_is_derived_from_object_and_setting() {
    let mut s = standard().clone();
    s.objects[0].settings.push(Setting {
        name: "gap".into(),
        var: None,
        attr: None,
        kind: ValueKind::Length,
        responsive: false,
        stateful: false,
        description: "x".into(),
    });
    let o = s.objects[0].name.clone();
    assert_eq!(s.setting_var(&o, "gap"), Some(format!("--sakka-{o}-gap")));
    assert_eq!(s.setting_var(&o, "missing"), None);
}

#[test]
fn foundations_match_vanilla_base_tokens() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scaffold/themes/vanilla-base/tokens.json"
    );
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut vars = BTreeSet::new();
    fn walk(v: &serde_json::Value, out: &mut BTreeSet<String>) {
        if let Some(obj) = v.as_object() {
            if let Some(var) = obj
                .get("$extensions")
                .and_then(|e| e.get("sakka"))
                .and_then(|s| s.get("cssVar"))
                .and_then(|c| c.as_str())
            {
                out.insert(var.to_string());
            }
            obj.values().for_each(|c| walk(c, out));
        }
    }
    walk(&json, &mut vars);
    let foundations: BTreeSet<String> = standard()
        .foundations
        .iter()
        .map(|f| f.var.clone())
        .collect();
    assert_eq!(foundations, vars);
    assert_eq!(foundations.len(), 18);
}

#[test]
fn utility_classes_are_listed_by_exact_name() {
    let s = standard();
    assert!(s.is_allowed_class("text-muted"));
    assert!(s.is_allowed_class("max-w-content"));
    assert!(!s.is_allowed_class("text-mutd"), "a typo of a utility");
    assert!(!s.is_allowed_class("flex-row"), "not defined by the theme");
}

#[test]
fn allowed_classes_cover_standard_legacy_and_states() {
    let s = standard();
    assert!(s.is_allowed_class("sakka-card"));
    assert!(s.is_allowed_class("sakka-carousel"), "exact legacy entry");
    assert!(
        s.is_allowed_class("sakka-deco-floating"),
        "prefix legacy entry"
    );
    assert!(!s.is_allowed_class("sakka-carouselx"));
    assert!(!s.is_allowed_class("sakka-unknown"));
    assert!(!s.is_allowed_class("is-pinned"), "no object declares it");

    let mut s = s.clone();
    s.objects[0].states.push("pinned".into());
    assert!(s.is_allowed_class("is-pinned"));
}

fn legacy(class: &str) -> Legacy {
    Legacy {
        class: class.into(),
        reason: "x".into(),
    }
}

fn problems_with_legacy(class: &str) -> Vec<String> {
    let mut s = standard().clone();
    s.legacy.push(legacy(class));
    s.validate()
}

#[test]
fn legacy_prefixes_may_not_cover_an_object_namespace() {
    assert!(!problems_with_legacy("sakka-card-*").is_empty());
    assert!(!problems_with_legacy("sakka-*").is_empty());
    assert!(
        !problems_with_legacy("sakka-site-*").is_empty(),
        "covers site-header"
    );
    assert!(!standard().is_allowed_class("sakka-card-titel"));
    assert!(standard().is_allowed_class("sakka-card-glass-default"));
}

#[test]
fn legacy_entries_need_a_kebab_stem() {
    assert_eq!(problems_with_legacy("wiki-*"), Vec::<String>::new());
    assert_eq!(problems_with_legacy("contacts"), Vec::<String>::new());
    assert_eq!(problems_with_legacy("class_"), Vec::<String>::new());
    for bad in ["wiki*", "-*", "sakka-*-x", "Wiki-*", "a__b", "_"] {
        assert!(
            !problems_with_legacy(bad).is_empty(),
            "{bad} should be rejected"
        );
    }
}

#[test]
fn aria_backed_states_are_rejected() {
    for st in [
        "expanded", "current", "selected", "checked", "pressed", "hidden", "disabled",
    ] {
        let mut s = standard().clone();
        s.objects[0].states.push(st.into());
        assert!(
            s.validate().iter().any(|p| p.contains(st)),
            "{st} should be rejected"
        );
    }
    let mut s = standard().clone();
    s.objects[0].states.push("open".into());
    assert_eq!(s.validate(), Vec::<String>::new());
}

#[test]
fn shell_objects_have_their_parts_variants_and_settings() {
    let s = standard();
    let parts = |object: &str| -> Vec<String> {
        s.object(object)
            .unwrap_or_else(|| panic!("missing object {object}"))
            .parts
            .iter()
            .map(|p| p.name.clone())
            .collect()
    };
    assert_eq!(parts("page"), ["backdrop", "decoration"]);
    assert_eq!(
        parts("site-header"),
        [
            "nav",
            "title",
            "logo",
            "links",
            "link",
            "menu-toggle",
            "theme-toggle",
            "search-trigger"
        ]
    );
    assert_eq!(parts("site-footer"), ["links", "text", "powered"]);
    let variants: Vec<String> = s
        .object("site-header")
        .unwrap()
        .variants
        .iter()
        .map(|v| v.name.clone())
        .collect();
    assert_eq!(variants, ["logo-right"]);
    assert!(s.object("sidebar").is_some(), "sidebar is declared");
    assert_eq!(
        s.setting_var("content", "max-width").as_deref(),
        Some("--max-width")
    );
    assert_eq!(
        s.setting_var("content", "grid-min-width").as_deref(),
        Some("--grid-min-width")
    );
    let classes = s.classes();
    for class in [
        "sakka-site-header--logo-right",
        "sakka-site-header-menu-toggle",
        "sakka-page-backdrop",
        "sakka-sidebar",
    ] {
        assert!(classes.contains(class), "missing {class}");
    }
}

#[test]
fn a_setting_may_take_over_a_foundation_variable_but_two_settings_may_not() {
    let s = standard();
    assert!(
        s.foundations.iter().any(|f| f.var == "--max-width"),
        "the foundation still names the variable"
    );
    assert_eq!(s.validate(), Vec::<String>::new());

    let mut twice = s.clone();
    let content = twice
        .objects
        .iter()
        .position(|o| o.name == "content")
        .unwrap();
    let mut copy = twice.objects[content].settings[0].clone();
    copy.name = "again".into();
    twice.objects[content].settings.push(copy);
    assert!(
        twice
            .validate()
            .iter()
            .any(|p| p.contains("--max-width") && p.contains("twice")),
        "{:?}",
        twice.validate()
    );
}

fn names<T>(items: &[T], name: impl Fn(&T) -> &str) -> Vec<String> {
    items.iter().map(|i| name(i).to_string()).collect()
}

#[test]
fn card_objects_have_their_parts_variants_and_settings() {
    let s = standard();
    let card = s.object("card").expect("card is declared");
    assert_eq!(
        names(&card.parts, |p| &p.name),
        [
            "media",
            "nameplate",
            "nameplate-text",
            "nameplate-tagline",
            "chrome",
            "eyebrow",
            "title",
            "desc",
            "meta",
            "footer",
            "body",
            "corner",
            "divider",
            "tags",
            "space"
        ]
    );
    assert_eq!(
        names(&card.variants, |v| &v.name),
        [
            "dominant",
            "glass",
            "chapter",
            "minimal",
            "goo",
            "terminal",
            "editorial",
            "codex",
            "editorial-item",
            "grid-item",
            "list-item",
            "masonry-item",
            "columns-item",
            "hero-item",
            "lead-item",
            "featured"
        ]
    );
    assert_eq!(
        s.setting_var("card", "accent").as_deref(),
        Some("--card-accent")
    );
    let attr = |object: &str, setting: &str| {
        s.object(object)
            .unwrap()
            .settings
            .iter()
            .find(|x| x.name == setting)
            .and_then(|x| x.attr.clone())
    };
    assert_eq!(attr("card", "face").as_deref(), Some("data-face"));
    assert_eq!(attr("card", "type").as_deref(), Some("data-type"));

    let list = s.object("card-list").expect("card-list is declared");
    assert_eq!(
        names(&list.variants, |v| &v.name),
        [
            "spaces",
            "posts",
            "editorial",
            "grid",
            "list",
            "masonry",
            "columns",
            "hero",
            "lead"
        ]
    );
    assert_eq!(attr("card-list", "layout").as_deref(), Some("data-layout"));
    let layout = list.settings.iter().find(|x| x.name == "layout").unwrap();
    assert_eq!(
        layout.kind,
        ValueKind::Keyword {
            values: ["cards", "magazine", "masonry", "list", "broadsheet"]
                .map(String::from)
                .to_vec()
        }
    );
}

#[test]
fn post_prose_and_toc_objects_have_their_parts_and_settings() {
    let s = standard();
    let post = s.object("post").expect("post is declared");
    assert_eq!(
        names(&post.parts, |p| &p.name),
        [
            "cover",
            "header",
            "breadcrumb",
            "title",
            "meta",
            "read-time",
            "tags",
            "tag",
            "series",
            "license",
            "nav",
            "nav-prev",
            "nav-next",
            "backlinks",
        ]
    );
    let toc = s.object("toc").expect("toc is declared");
    assert_eq!(names(&toc.parts, |p| &p.name), ["label", "item"]);

    let prose = s.object("prose").expect("prose is declared");
    let elements: Vec<(&str, Option<&str>)> = prose
        .parts
        .iter()
        .map(|p| (p.name.as_str(), p.element.as_deref()))
        .collect();
    assert_eq!(
        elements,
        [
            ("quote", Some("blockquote")),
            ("code", Some("code")),
            ("table", Some("table")),
            ("figure", Some("figure")),
            ("caption", Some("figcaption")),
        ]
    );
    assert_eq!(
        s.setting_var("prose", "measure").as_deref(),
        Some("--post-width")
    );
    assert_eq!(
        s.setting_var("prose", "leading").as_deref(),
        Some("--leading")
    );
}

#[test]
fn content_component_objects_have_their_parts_variants_and_settings() {
    let s = standard();
    let spoiler = s.object("spoiler").expect("spoiler is declared");
    assert_eq!(
        names(&spoiler.parts, |p| &p.name),
        [
            "toggle",
            "wrap",
            "body",
            "button",
            "button-label",
            "rehide",
            "redacted",
            "redacted-text",
        ]
    );
    assert_eq!(
        names(&spoiler.variants, |v| &v.name),
        ["blur", "mosaic", "censored", "redacted"]
    );
    assert_eq!(
        s.setting_var("spoiler", "blur").as_deref(),
        Some("--spoiler-blur")
    );
    assert_eq!(
        s.setting_var("spoiler", "placeholder-bg").as_deref(),
        Some("--spoiler-placeholder-bg")
    );
    assert_eq!(
        s.setting_var("spoiler", "placeholder-fg").as_deref(),
        Some("--spoiler-placeholder-fg")
    );

    let compare = s.object("compare").expect("compare is declared");
    assert_eq!(
        names(&compare.parts, |p| &p.name),
        [
            "before",
            "after",
            "label",
            "play",
            "handle",
            "handle-line",
            "handle-thumb"
        ]
    );
    assert_eq!(
        s.setting_var("compare", "handle-color").as_deref(),
        Some("--compare-handle-color")
    );
    assert_eq!(
        s.setting_var("compare", "handle-width").as_deref(),
        Some("--compare-handle-width")
    );

    let figure = s.object("figure").expect("figure is declared");
    assert_eq!(
        names(&figure.variants, |v| &v.name),
        ["shadow", "polaroid", "editorial", "vintage"]
    );

    let parts = |object: &str| names(&s.object(object).expect(object).parts, |p| &p.name);
    assert_eq!(parts("tabs"), ["list", "tab", "panel"]);
    assert_eq!(parts("video"), ["open", "link", "dialog", "close"]);
    assert_eq!(parts("gallery"), ["item"]);
    assert_eq!(parts("button-row"), ["button"]);

    for class in ["sakka-spoiler", "sakka-compare"] {
        assert!(
            s.legacy.iter().all(|l| l.class != class),
            "{class} is an object now"
        );
    }
}

#[test]
fn an_element_part_generates_no_class() {
    let s = standard();
    let classes = s.classes();
    assert!(classes.contains("sakka-prose"));
    for part in ["quote", "code", "table", "figure", "caption"] {
        let class = format!("sakka-prose-{part}");
        assert!(!classes.contains(&class), "{class}");
        assert!(!s.is_allowed_class(&class), "{class}");
    }
}

#[test]
fn an_element_part_selects_the_element_inside_its_object() {
    let s = standard();
    let selector = |object: &str, part: &str| {
        let o = s.object(object).unwrap();
        o.part_selector(o.parts.iter().find(|p| p.name == part).unwrap())
    };
    assert_eq!(selector("prose", "quote"), ".sakka-prose blockquote");
    assert_eq!(selector("post", "title"), ".sakka-post-title");
}

#[test]
fn an_element_part_needs_an_element_name() {
    for element in ["blockquote > p", "my-element"] {
        let mut s = standard().clone();
        let prose = s.objects.iter_mut().find(|o| o.name == "prose").unwrap();
        prose.parts[0].element = Some(element.into());
        let problem = format!("{element:?} must be a plain element name");
        assert!(
            s.validate().iter().any(|p| p.contains(&problem)),
            "{:?}",
            s.validate()
        );
    }
}

#[test]
fn an_element_part_does_not_claim_a_class() {
    let mut s = standard().clone();
    let mut named = s.objects[0].clone();
    named.name = "prose-quote".into();
    named.parts.clear();
    named.variants.clear();
    named.settings.clear();
    s.objects.push(named);
    assert_eq!(s.validate(), Vec::<String>::new());
}

fn with_renamed(old: &str, new: &str) -> Standard {
    let mut s = standard().clone();
    s.renamed.insert(old.into(), new.into());
    s
}

#[test]
fn a_renamed_class_is_allowed_only_by_its_exact_name() {
    let s = with_renamed("old-gadget", "sakka-card");
    assert!(s.is_allowed_class("old-gadget"));
    assert!(!s.is_allowed_class("old-gadget-x"));
    assert!(standard().is_allowed_class("hero-stage"));
    assert!(standard().is_allowed_class("hero"));
    assert_eq!(standard().renamed["hero-stage"], "sakka-hero");
    assert_eq!(standard().renamed["hero"], "sakka-hero-stage");
}

#[test]
fn a_renamed_value_must_be_a_standard_class() {
    let problems = with_renamed("old-gadget", "sakka-no-such-class").validate();
    assert!(
        problems
            .iter()
            .any(|p| p.contains("old-gadget") && p.contains("sakka-no-such-class")),
        "{problems:?}"
    );
    let problems = with_renamed("old-gadget", "wiki-tree").validate();
    assert!(
        !problems.is_empty(),
        "a legacy prefix match is not a standard class"
    );
}

#[test]
fn a_renamed_key_may_not_be_a_standard_class() {
    let problems = with_renamed("sakka-card", "sakka-post").validate();
    assert!(
        problems.iter().any(|p| p.contains("sakka-card")),
        "{problems:?}"
    );
}

#[test]
fn a_renamed_key_must_be_a_class_name() {
    for bad in ["old-*", "Old", "a__b"] {
        assert!(
            !with_renamed(bad, "sakka-card").validate().is_empty(),
            "{bad} should be rejected"
        );
    }
}

#[test]
fn a_valid_renamed_entry_is_not_a_problem() {
    assert_eq!(
        with_renamed("old-gadget", "sakka-card").validate(),
        Vec::<String>::new()
    );
}

#[test]
fn a_class_may_not_be_both_renamed_and_legacy() {
    let mut standard = with_renamed("old-gadget", "sakka-card");
    standard.legacy.push(Legacy {
        class: "old-gadget".to_string(),
        reason: "A reason.".to_string(),
    });
    assert_eq!(
        standard.validate(),
        vec!["renamed class old-gadget is also a [[legacy]] entry".to_string()]
    );
}

#[test]
fn legacy_entries_in_either_file_are_kept() {
    let s = load(
        r#"
version = 1

[[legacy]]
class = "from-standard"
reason = "x"
"#,
        r#"
[renamed]
old-gadget = "sakka-gadget"

[[legacy]]
class = "from-legacy"
reason = "y"
"#,
    );
    let classes: Vec<&str> = s.legacy.iter().map(|l| l.class.as_str()).collect();
    assert_eq!(classes, ["from-standard", "from-legacy"]);
    assert_eq!(s.renamed["old-gadget"], "sakka-gadget");
}

/// Collects every class named in a selector, including those inside
/// functional pseudo-classes.
#[derive(Default)]
struct SelectorClasses(BTreeSet<String>);

impl SelectorClasses {
    fn walk(&mut self, selector: &Selector<'_>) {
        for component in selector.iter_raw_match_order() {
            match component {
                Component::Class(class) => {
                    self.0.insert(class.to_string());
                }
                Component::Negation(list)
                | Component::Is(list)
                | Component::Where(list)
                | Component::Has(list)
                | Component::Any(_, list) => list.iter().for_each(|s| self.walk(s)),
                Component::NthOf(data) => data.selectors().iter().for_each(|s| self.walk(s)),
                Component::Slotted(inner) | Component::Host(Some(inner)) => self.walk(inner),
                _ => {}
            }
        }
    }
}

impl<'i> Visitor<'i> for SelectorClasses {
    type Error = Infallible;

    fn visit_types(&self) -> VisitTypes {
        visit_types!(SELECTORS)
    }

    fn visit_selector(&mut self, selector: &mut Selector<'i>) -> Result<(), Infallible> {
        self.walk(selector);
        Ok(())
    }
}

fn selector_classes(css: &str, file: &str) -> BTreeSet<String> {
    let mut sheet = StyleSheet::parse(css, ParserOptions::default())
        .unwrap_or_else(|e| panic!("{file} does not parse: {e}"));
    let mut classes = SelectorClasses::default();
    let Ok(()) = sheet.visit(&mut classes);
    classes.0
}

#[test]
fn the_selector_check_sees_classes_inside_functional_pseudo_classes() {
    let classes = selector_classes(
        ".a:not(.b), :is(.c) .d, :where(.e, .f), .g:has(> .h), .i { & .j { color: red } }\n\
         @media (width > 1px) { @layer x { .k:nth-child(2 of .l) { color: red } } }",
        "test.css",
    );
    let expected = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];
    assert_eq!(classes, expected.map(String::from).into());

    let flagged: Vec<String> =
        selector_classes(".sakka-card:not(.unknown) { color: red }", "test.css")
            .into_iter()
            .filter(|c| !standard().is_allowed_class(c))
            .collect();
    assert_eq!(flagged, ["unknown"]);
}

fn themes_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes")
}

fn read_scaffold_file(path: &std::path::Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A skin's `identity.css` and `identity/*.css`, each named by its path under
/// `scaffold/themes`.
fn skin_sheets(skin: &str) -> Vec<(String, String)> {
    let mut files = vec![format!("{skin}/identity.css")];
    if let Ok(entries) = std::fs::read_dir(themes_dir().join(skin).join("identity")) {
        let mut parts: Vec<String> = entries
            .map(|entry| entry.expect("identity folder entry").file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".css"))
            .map(|name| format!("{skin}/identity/{name}"))
            .collect();
        parts.sort();
        files.extend(parts);
    }
    files
        .into_iter()
        .map(|file| {
            let css = read_scaffold_file(&themes_dir().join(&file));
            (file, css)
        })
        .collect()
}

// Covers the bundled vanilla stylesheet and the skins. `page-controls.css`,
// which the owner bar links on its own, and addon CSS are not read.
#[test]
fn vanilla_base_and_skins_select_only_standard_names() {
    let root = themes_dir().join("vanilla-base/static");
    let read_import = |path: &str| std::fs::read_to_string(root.join(path)).ok();
    let vanilla = crate::imports::inline_local_imports(
        &read_scaffold_file(&root.join("style.css")),
        "theme",
        &read_import,
    )
    .expect("vanilla-base bundles");
    let mut sheets = vec![("vanilla-base/static/style.css".to_string(), vanilla)];
    for skin in ["editorial", "terminal", "codex"] {
        sheets.extend(skin_sheets(skin));
    }

    let mut seen = 0;
    let mut offending = Vec::new();
    for (file, css) in &sheets {
        let classes = selector_classes(css, file);
        assert!(!classes.is_empty(), "{file} selects no classes");
        seen += classes.len();
        offending.extend(
            classes
                .into_iter()
                .filter(|class| !standard().is_allowed_class(class))
                .map(|class| format!("{class} ({file})")),
        );
    }
    assert!(seen >= 800, "expected at least 800 classes, saw {seen}");
    assert!(
        offending.is_empty(),
        "{} classes are outside the standard and the legacy list:\n{}",
        offending.len(),
        offending.join("\n")
    );
}
