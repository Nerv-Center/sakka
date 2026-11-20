//! Read version-one documents without rewriting persisted snapshots. Every
//! explicit save emits the canonical version and preserves the old feed layout.

use super::*;
use serde::{Deserializer, de::Error};
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(remote = "PageDocument")]
struct Document {
    version: u32,
    #[serde(default)]
    theme: Option<String>,
    #[serde(default)]
    space: Option<String>,
    #[serde(default)]
    css: String,
    #[serde(default)]
    css_enabled: bool,
    #[serde(default)]
    script: Option<String>,
    #[serde(default)]
    script_enabled: bool,
    #[serde(default)]
    sections: Vec<PageSection>,
}

impl<'de> Deserialize<'de> for PageDocument {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let mut value = Value::deserialize(deserializer)?;
        let object = value
            .as_object_mut()
            .ok_or_else(|| D::Error::custom("Expected a section document"))?;
        let version = object.get("version").cloned().unwrap_or(json!(1));
        match version.as_u64() {
            Some(1) => {
                if let Some(sections) = object.get_mut("sections") {
                    normalize_sections(sections, 0).map_err(D::Error::custom)?;
                }
                object.insert("version".into(), json!(2));
            }
            Some(2 | 3) => {}
            _ => return Err(D::Error::custom("Unsupported page document version")),
        }
        Document::deserialize(value).map_err(D::Error::custom)
    }
}

fn normalize_sections(value: &mut Value, depth: usize) -> Result<()> {
    if depth > 32 {
        bail!("Section document nesting is excessive");
    }
    let sections = value
        .as_array_mut()
        .ok_or_else(|| anyhow::anyhow!("Expected sections array"))?;
    for section in sections {
        match section.get("type").and_then(Value::as_str) {
            Some("posts") => {
                let fields = section
                    .as_object_mut()
                    .expect("a section with a type field is an object");
                let layout = fields.remove("layout").unwrap_or(json!("cards"));
                fields.insert(
                    "presentation".into(),
                    json!({"kind":"cards","layout":layout}),
                );
                fields.insert("allocation".into(), json!("independent"));
            }
            Some("group") => {
                if let Some(children) = section.get_mut("sections") {
                    normalize_sections(children, depth + 1)?;
                }
            }
            Some("tabs") => {
                if let Some(tabs) = section.get_mut("tabs").and_then(Value::as_array_mut) {
                    for tab in tabs {
                        if let Some(children) = tab.get_mut("sections") {
                            normalize_sections(children, depth + 1)?;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}
