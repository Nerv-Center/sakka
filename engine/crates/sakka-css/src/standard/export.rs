//! Renders the CSS standard as user documentation and as JSON for browser tests.
//!
//! Both outputs are generated from the same registry and committed; a normal
//! test fails when either file drifts. This module does not read or write the
//! files outside the tests.

use serde_json::{Value, json};

use crate::standard::{Standard, ValueKind};

#[cfg(test)]
mod tests;

fn kind_name(kind: &ValueKind) -> String {
    match kind {
        ValueKind::Color => "color".into(),
        ValueKind::Length => "length".into(),
        ValueKind::Number => "number".into(),
        ValueKind::Duration => "duration".into(),
        ValueKind::Font => "font".into(),
        ValueKind::Shadow => "shadow".into(),
        ValueKind::Text => "text".into(),
        ValueKind::Keyword { values } => format!("keyword: {}", values.join(", ")),
    }
}

/// The JSON copy used by browser tests.
pub fn to_json(s: &Standard) -> Value {
    let objects: Vec<Value> = s
        .objects
        .iter()
        .map(|o| {
            let settings: Vec<Value> = o
                .settings
                .iter()
                .map(|st| {
                    let mut v = json!({
                        "name": st.name,
                        "kind": kind_name(&st.kind),
                        "responsive": st.responsive,
                        "stateful": st.stateful,
                    });
                    match &st.attr {
                        Some(attr) => v["attr"] = json!(attr),
                        None => v["var"] = json!(s.setting_var(&o.name, &st.name)),
                    }
                    v
                })
                .collect();
            json!({
                "name": o.name,
                "class": format!("sakka-{}", o.name),
                "parts": o.parts.iter().map(|p| match o.part_class(p) {
                    Some(class) => json!({ "name": p.name, "class": class }),
                    None => json!({ "name": p.name, "selector": o.part_selector(p) }),
                }).collect::<Vec<_>>(),
                "variants": o.variants.iter().map(|v| json!({
                    "name": v.name,
                    "class": format!("sakka-{}--{}", o.name, v.name),
                })).collect::<Vec<_>>(),
                "settings": settings,
                "states": o.states,
            })
        })
        .collect();
    json!({
        "version": s.version,
        "foundations": s.foundations.iter().map(|f| json!({
            "var": f.var,
            "token": f.token,
            "kind": kind_name(&f.kind),
        })).collect::<Vec<_>>(),
        "objects": objects,
        "legacy": s.legacy_entries().iter().map(|l| json!({
            "class": l.class,
            "reason": l.reason,
        })).collect::<Vec<_>>(),
    })
}

fn list(items: impl Iterator<Item = String>) -> String {
    items.map(|i| format!("- {i}\n")).collect()
}

/// The user documentation.
pub fn to_markdown(s: &Standard) -> String {
    let mut out = String::new();
    out.push_str("# CSS standard\n\n");
    out.push_str(&format!("Version {}.\n\n", s.version));

    out.push_str("## Foundations\n\n");
    out.push_str("| Variable | Token | Kind |\n| --- | --- | --- |\n");
    for f in &s.foundations {
        out.push_str(&format!(
            "| `{}` | `{}` | {} |\n",
            f.var,
            f.token,
            kind_name(&f.kind)
        ));
    }

    out.push_str("\n## Objects\n");
    for o in &s.objects {
        out.push_str(&format!("\n### {}\n\n{}\n\n", o.name, o.description));
        out.push_str(&format!("Class: `sakka-{}`\n", o.name));
        if !o.parts.is_empty() {
            out.push_str("\n#### Parts\n\n");
            out.push_str(&list(o.parts.iter().map(|p| {
                let name = o.part_class(p).unwrap_or_else(|| o.part_selector(p));
                format!("`{name}`: {}", p.description)
            })));
        }
        if !o.variants.is_empty() {
            out.push_str("\n#### Variants\n\n");
            out.push_str(&list(o.variants.iter().map(|v| {
                format!("`sakka-{}--{}`: {}", o.name, v.name, v.description)
            })));
        }
        if !o.settings.is_empty() {
            out.push_str("\n#### Settings\n\n");
            out.push_str("| Setting | Variable or attribute | Kind | Responsive | Stateful |\n| --- | --- | --- | --- | --- |\n");
            for st in &o.settings {
                let name = match &st.attr {
                    Some(attr) => format!("`{attr}`"),
                    None => format!("`{}`", s.setting_var(&o.name, &st.name).unwrap_or_default()),
                };
                out.push_str(&format!(
                    "| {} | {} | {} | {} | {} |\n",
                    st.name,
                    name,
                    kind_name(&st.kind),
                    if st.responsive { "yes" } else { "no" },
                    if st.stateful { "yes" } else { "no" },
                ));
            }
        }
        if !o.states.is_empty() {
            out.push_str("\n#### States\n\n");
            out.push_str(&list(o.states.iter().map(|st| format!("`is-{st}`"))));
        }
    }

    out.push_str("\n## Stylesheet order\n\n");
    out.push_str("Styles apply in this order, later entries overriding earlier ones:\n\n");
    out.push_str("1. `theme`: the base theme's own rules sit in its `theme.base` sublayer; a theme's `identity.css` and `identity/*.css` and rules written directly in `theme` beat them at any specificity\n");
    out.push_str("2. `sakka-tokens`\n3. `sakka-settings`\n4. `sakka-reader`\n");
    out.push_str("5. Custom CSS outside any layer: snippets, addons and page-builder CSS\n");
    out.push_str("\nA layer a stylesheet names itself ranks above `theme` and below `sakka-tokens` when it is first named after the engine's `@layer theme, sakka-tokens, sakka-settings, sakka-reader;` statement. Named before that statement, or in a stylesheet without it, it ranks below `theme`.\n");

    out.push_str("\n## Legacy names\n\n");
    out.push_str("These class names are outside the objects above. CSS may still select them; where an object covers the same element, new CSS should use the object. A name ending in `-*` covers every class that starts with the text before it.\n\n");
    out.push_str("| Class | Reason |\n| --- | --- |\n");
    for l in &s.legacy_entries() {
        out.push_str(&format!("| `{}` | {} |\n", l.class, l.reason));
    }
    out
}
