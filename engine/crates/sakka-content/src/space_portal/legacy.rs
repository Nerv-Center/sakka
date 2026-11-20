//! Lossless conversion of known space layout fields. Unknown or conflicting
//! data is reported before persistence rather than discarded during migration.

use crate::content::space::{
    SpaceConfig, resolve_sections, section_post_demand, validate_sections,
};
use crate::page_document::PageDocument;
use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};

const BAND: &[&str] = &[
    "full_bleed",
    "background_color",
    "background_image",
    "sticky",
    "sticky_height",
];
const FEATURE: &[&str] = &[
    "source",
    "limit",
    "slugs",
    "hero_style",
    "decorator",
    "top_bar",
    "sidebar_bg",
    "hero_image",
    "mascot_size",
    "mascot_layer",
    "mascot_anchor",
    "mascot_flip",
];

/// Convert for editing only. The caller decides whether to save or publish.
pub fn legacy_portal_document(config: &SpaceConfig) -> Result<PageDocument> {
    let sections = resolve_sections(config);
    let converted = sections
        .iter()
        .enumerate()
        .map(|(index, section)| {
            convert(section, index).with_context(|| {
                format!(
                    "Section {} cannot be converted without losing settings",
                    index + 1
                )
            })
        })
        .collect::<Result<Vec<_>>>()?;
    serde_json::from_value(json!({"version":2,"sections":converted}))
        .context("Invalid converted Portal document")
}

fn convert(section: &crate::content::space::Section, index: usize) -> Result<Value> {
    let mut fields = serde_json::to_value(&section.props)?
        .as_object()
        .cloned()
        .unwrap_or_default();
    if let Some(nested) = fields.remove("props") {
        let nested = nested
            .as_object()
            .context("Legacy props must be an object")?;
        for (key, value) in nested {
            if fields.get(key).is_some_and(|top| top != value) {
                bail!("Conflicting legacy property '{key}'");
            }
            fields.insert(key.clone(), value.clone());
        }
    }
    let mut normalized = section.clone();
    normalized.props = serde_json::from_value(Value::Object(fields.clone()))?;
    validate_sections(&[normalized.clone()]).map_err(anyhow::Error::msg)?;
    let mut band = Map::new();
    for key in BAND {
        if let Some(value) = fields.remove(*key) {
            band.insert((*key).into(), value);
        }
    }
    let style = fields.remove("style").unwrap_or(json!(""));
    let mut result =
        json!({"id":format!("section-{}",index+1),"name":"Posts","style":style,"band":band});
    let output = result
        .as_object_mut()
        .expect("json! object literal is an object");
    match section.section_type.as_str() {
        "masthead" => {
            output.insert("type".into(), json!("masthead"));
            output.insert("name".into(), json!("Masthead"));
        }
        "hero" => {
            output.insert("type".into(), json!("featured_posts"));
            output.insert("name".into(), json!("Featured posts"));
            for key in FEATURE {
                if let Some(value) = fields.remove(*key) {
                    output.insert((*key).into(), value);
                }
            }
        }
        kind if kind == "posts" || kind.starts_with("post_") => {
            let style = fields
                .remove("section_style")
                .unwrap_or_else(|| json!(kind.strip_prefix("post_").unwrap_or("grid")));
            output.insert("type".into(), json!("posts"));
            output.insert("allocation".into(), json!("remaining"));
            output.insert("count".into(), json!(section_post_demand(&normalized)));
            output.insert(
                "presentation".into(),
                json!({"kind":"section","style":style}),
            );
            fields.remove("limit");
            if kind == "post_hero" || kind == "post_lead" {
                fields.remove("sidebar_count");
            }
        }
        _ => bail!("Unsupported legacy section type"),
    }
    if !fields.is_empty() {
        let mut keys: Vec<_> = fields.keys().cloned().collect();
        keys.sort();
        bail!("Unrepresented legacy properties: {}", keys.join(", "));
    }
    Ok(result)
}
