//! The CSS standard registry: every themeable object, its parts, variants,
//! settings and states, plus the foundation variables and the legacy and
//! renamed class names CSS may still select.
//!
//! The data lives in `standard.toml` and `legacy.toml`, embedded at build time and parsed once.
//! [`Standard::validate`] reports naming and uniqueness problems; the tests
//! assert the embedded data is clean. This module does not read or rewrite
//! CSS; it only describes the names themes may use.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::Deserialize;

/// The whole registry.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Standard {
    pub version: u32,
    #[serde(default)]
    pub foundations: Vec<Foundation>,
    #[serde(default)]
    pub objects: Vec<Object>,
    #[serde(default)]
    pub legacy: Vec<Legacy>,
    /// Old class names with one standard twin, old name to standard name.
    #[serde(default)]
    pub renamed: BTreeMap<String, String>,
}

/// A theme-wide variable that keeps its existing name.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Foundation {
    pub var: String,
    pub token: String,
    pub kind: ValueKind,
    pub description: String,
}

/// A themeable object, class `sakka-<name>`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Object {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub parts: Vec<Part>,
    #[serde(default)]
    pub variants: Vec<Variant>,
    #[serde(default)]
    pub settings: Vec<Setting>,
    #[serde(default)]
    /// Only states with no ARIA equivalent; each gives an `is-<state>`
    /// class. ARIA-backed states use ARIA attributes and are rejected here.
    pub states: Vec<String>,
}

/// A named piece of an object, class `sakka-<object>-<name>`. A part with an
/// `element` has no class: it is that HTML element inside the object, for
/// content that the compiler and authors write, where no class can be relied on.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub name: String,
    #[serde(default)]
    pub element: Option<String>,
    pub description: String,
}

/// A named variant of an object, class `sakka-<object>--<name>`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    pub name: String,
    pub description: String,
}

/// A value setting (a CSS custom property) or an arrangement setting (a
/// `data-*` attribute). At most one of `var` or `attr` may be set; with
/// neither, the setting is a value setting named `--sakka-<object>-<name>`.
/// A setting may name a foundation variable to give one object a lever on a
/// theme-wide value; no two settings may share a variable.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub name: String,
    #[serde(default)]
    pub var: Option<String>,
    #[serde(default)]
    pub attr: Option<String>,
    pub kind: ValueKind,
    #[serde(default)]
    pub responsive: bool,
    #[serde(default)]
    pub stateful: bool,
    pub description: String,
}

/// The kind of value a variable or setting holds.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    Color,
    Length,
    Number,
    Duration,
    Font,
    Shadow,
    Keyword { values: Vec<String> },
    Text,
}

/// A class name CSS may still select: exact, or a prefix ending in `-*`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Legacy {
    pub class: String,
    pub reason: String,
}

static STANDARD: OnceLock<Standard> = OnceLock::new();

/// The legacy class list, kept in its own file because it is long.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyFile {
    #[serde(default)]
    renamed: BTreeMap<String, String>,
    #[serde(default)]
    legacy: Vec<Legacy>,
}

/// Builds the registry from the text of `standard.toml` and `legacy.toml`.
fn load(standard_toml: &str, legacy_toml: &str) -> Standard {
    let mut standard: Standard = toml::from_str(standard_toml).expect("standard.toml is invalid");
    let file: LegacyFile = toml::from_str(legacy_toml).expect("legacy.toml is invalid");
    standard.legacy.extend(file.legacy);
    standard.renamed.extend(file.renamed);
    standard
}

/// The embedded standard. Panics if `standard.toml` or `legacy.toml` does not parse.
pub fn standard() -> &'static Standard {
    STANDARD.get_or_init(|| {
        load(
            include_str!("../standard.toml"),
            include_str!("../legacy.toml"),
        )
    })
}

/// States with an ARIA attribute; they never get an `is-<state>` class.
const ARIA_STATES: &[&str] = &[
    "expanded", "current", "selected", "checked", "pressed", "hidden", "disabled",
];

fn is_word_list(s: &str) -> bool {
    !s.is_empty()
        && s.split('-').all(|w| {
            !w.is_empty()
                && w.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

fn is_valid_name(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_lowercase()) && is_word_list(s)
}

fn is_valid_class(s: &str) -> bool {
    match s.split_once("--") {
        Some((head, variant)) => is_valid_name(head) && is_word_list(variant),
        None => is_valid_name(s),
    }
}

impl Object {
    /// The class of a part, or `None` for an element part.
    pub fn part_class(&self, part: &Part) -> Option<String> {
        part.element
            .is_none()
            .then(|| format!("sakka-{}-{}", self.name, part.name))
    }

    /// The CSS selector that finds a part.
    pub fn part_selector(&self, part: &Part) -> String {
        match &part.element {
            Some(element) => format!(".sakka-{} {element}", self.name),
            None => format!(".sakka-{}-{}", self.name, part.name),
        }
    }
}

impl Standard {
    pub fn object(&self, name: &str) -> Option<&Object> {
        self.objects.iter().find(|o| o.name == name)
    }

    /// Every object, part and variant class name.
    pub fn classes(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for o in &self.objects {
            out.insert(format!("sakka-{}", o.name));
            out.extend(o.parts.iter().filter_map(|p| o.part_class(p)));
            out.extend(
                o.variants
                    .iter()
                    .map(|v| format!("sakka-{}--{}", o.name, v.name)),
            );
        }
        out
    }

    /// The custom property of a value setting, or `None` for an unknown
    /// setting or an arrangement setting.
    pub fn setting_var(&self, object: &str, setting: &str) -> Option<String> {
        let s = self
            .object(object)?
            .settings
            .iter()
            .find(|s| s.name == setting)?;
        if s.attr.is_some() {
            return None;
        }
        Some(
            s.var
                .clone()
                .unwrap_or_else(|| format!("--sakka-{object}-{setting}")),
        )
    }

    /// Every legacy name: the hand-written entries, then the renamed classes
    /// with a reason generated from their standard name.
    pub fn legacy_entries(&self) -> Vec<Legacy> {
        let mut out = self.legacy.clone();
        out.extend(self.renamed.iter().map(|(old, new)| Legacy {
            class: old.clone(),
            reason: format!("Old name of {new}, kept on the same element."),
        }));
        out
    }

    /// Human-readable problems; empty means the registry is valid.
    pub fn validate(&self) -> Vec<String> {
        let mut problems = Vec::new();
        let mut classes = BTreeSet::new();
        let mut foundation_vars = BTreeSet::new();
        let mut setting_vars = BTreeSet::new();
        for f in &self.foundations {
            if !f.var.starts_with("--") {
                problems.push(format!("foundation {} is not a custom property", f.var));
            }
            if !foundation_vars.insert(f.var.clone()) {
                problems.push(format!("foundation variable {} is declared twice", f.var));
            }
        }
        for o in &self.objects {
            let mut claim = |class: String| {
                if !classes.insert(class.clone()) {
                    problems.push(format!("class {class} is generated twice"));
                }
            };
            claim(format!("sakka-{}", o.name));
            for class in o.parts.iter().filter_map(|p| o.part_class(p)) {
                claim(class);
            }
            for v in &o.variants {
                claim(format!("sakka-{}--{}", o.name, v.name));
            }
            if !is_valid_name(&o.name) {
                problems.push(format!("object name {:?} is not kebab-case", o.name));
            }
            for p in &o.parts {
                if !is_valid_name(&p.name) {
                    problems.push(format!("part {:?} of {} is not kebab-case", p.name, o.name));
                }
                if let Some(element) = &p.element
                    && (element.contains('-') || !is_valid_name(element))
                {
                    problems.push(format!(
                        "part {} of {}: {element:?} must be a plain element name",
                        p.name, o.name
                    ));
                }
            }
            for v in &o.variants {
                if !is_valid_name(&v.name) {
                    problems.push(format!(
                        "variant {:?} of {} is not kebab-case",
                        v.name, o.name
                    ));
                }
            }
            for st in &o.states {
                if ARIA_STATES.contains(&st.as_str()) {
                    problems.push(format!(
                        "state {st:?} of {} has an ARIA equivalent; use the ARIA attribute",
                        o.name
                    ));
                } else if !is_valid_name(st) {
                    problems.push(format!("state {st:?} of {} is not kebab-case", o.name));
                }
            }
            for s in &o.settings {
                if s.var.is_some() && s.attr.is_some() {
                    problems.push(format!(
                        "setting {} of {} sets both var and attr",
                        s.name, o.name
                    ));
                } else if let Some(attr) = &s.attr {
                    if !attr.starts_with("data-") {
                        problems.push(format!(
                            "setting {} of {}: {attr} is not a data attribute",
                            s.name, o.name
                        ));
                    }
                } else if let Some(var) = self.setting_var(&o.name, &s.name) {
                    if !var.starts_with("--") {
                        problems.push(format!(
                            "setting {} of {}: {var} is not a custom property",
                            s.name, o.name
                        ));
                    }
                    if !setting_vars.insert(var.clone()) {
                        problems.push(format!("variable {var} is used twice"));
                    }
                }
            }
        }
        for l in &self.legacy {
            match l.class.strip_suffix("-*") {
                Some(stem) => {
                    if !is_valid_name(stem) {
                        problems.push(format!("legacy prefix {} is not `<kebab-case>-*`", l.class));
                    } else if let Some(o) = self.objects.iter().find(|o| {
                        let class = format!("sakka-{}", o.name);
                        class.starts_with(&format!("{stem}-")) || stem.starts_with(&class)
                    }) {
                        problems.push(format!(
                            "legacy prefix {} covers the namespace of object {}",
                            l.class, o.name
                        ));
                    }
                }
                None => {
                    // highlight.js's own names end in underscores.
                    if !is_valid_class(l.class.trim_end_matches('_')) {
                        problems.push(format!("legacy entry {} is not a class name", l.class));
                    }
                }
            }
        }
        for (old, new) in &self.renamed {
            if !is_valid_class(old) {
                problems.push(format!("renamed class {old} is not a class name"));
            }
            if classes.contains(old) {
                problems.push(format!("renamed class {old} is a standard class"));
            }
            if self.legacy.iter().any(|l| l.class == *old) {
                problems.push(format!("renamed class {old} is also a [[legacy]] entry"));
            }
            if !classes.contains(new) {
                problems.push(format!(
                    "renamed class {old}: {new} is not a standard class"
                ));
            }
        }
        problems
    }

    /// True for standard classes, legacy matches, renamed classes and
    /// `is-<state>` classes declared by any object.
    pub fn is_allowed_class(&self, class: &str) -> bool {
        if self.classes().contains(class) || self.renamed.contains_key(class) {
            return true;
        }
        let legacy = self.legacy.iter().any(|l| match l.class.strip_suffix('*') {
            Some(prefix) => class.starts_with(prefix),
            None => class == l.class,
        });
        legacy
            || class.strip_prefix("is-").is_some_and(|st| {
                self.objects
                    .iter()
                    .any(|o| o.states.iter().any(|s| s == st))
            })
    }
}

pub mod export;

#[cfg(test)]
mod tests;
