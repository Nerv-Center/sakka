//! Conversion of the legacy `home.sections` array into a home Portal
//! document. Values the old home never read, or rendered as invalid CSS, are
//! dropped and listed; the conversion itself never fails.

use crate::page_document::{
    FeaturedPosts, PageDocument, PageSection, PageSectionProps, PostsAllocation, PostsPresentation,
    PostsSource, Reveal, SectionBand, valid_identifier,
};
use anyhow::Result;
use serde_json::{Map, Value};

const BAND_KEYS: [&str; 5] = [
    "bg_color",
    "full_bleed",
    "sticky",
    "sticky_height",
    "bg_image",
];
const HERO_KEYS: [&str; 11] = [
    "hero_style",
    "decorator",
    "source",
    "limit",
    "top_bar",
    "sidebar_bg",
    "hero_image",
    "mascot_size",
    "mascot_layer",
    "mascot_anchor",
    "mascot_flip",
];
const POSTS_KEYS: [&str; 6] = ["title", "source", "layout", "count", "space", "slugs"];
const SPACES_KEYS: [&str; 3] = ["layout", "count", "card_style"];
const TEXT_KEYS: [&str; 2] = ["title", "body"];
const LAYOUTS: [&str; 5] = ["cards", "magazine", "masonry", "list", "broadsheet"];
const MAX_SECTIONS: usize = 64;
const MAX_SLUGS: usize = 64;
const MAX_RECENT_COUNT: u64 = 100;
const FEATURED_COUNT: u32 = 64;
const DEFAULT_RECENT_COUNT: u32 = 6;

pub fn legacy_home_document(sections: &[Value]) -> (PageDocument, Vec<String>) {
    let mut log = Vec::new();
    let result = convert_all(sections, &mut log).and_then(|document| {
        super::HomePortalDraft {
            document: document.clone(),
        }
        .validate()?;
        Ok(document)
    });
    match result {
        Ok(document) => (document, log),
        Err(error) => {
            log.push(format!(
                "Home sections could not be converted ({error}); using the default spaces section"
            ));
            (default_document(), log)
        }
    }
}

fn convert_all(sections: &[Value], log: &mut Vec<String>) -> Result<PageDocument> {
    let mut converted = Vec::new();
    for (offset, value) in sections.iter().enumerate() {
        let index = offset + 1;
        let Some(fields) = value.as_object() else {
            log.push(format!(
                "Home section {index}: dropped, it has no section type"
            ));
            continue;
        };
        let Some(type_value) = fields.get("type") else {
            log.push(format!(
                "Home section {index}: dropped, it has no section type"
            ));
            continue;
        };
        let Some(kind) = type_value.as_str() else {
            log.push(format!(
                "Home section {index}: dropped, it has no section type"
            ));
            continue;
        };
        if !matches!(
            kind,
            "hero" | "posts" | "recent_posts" | "featured_posts" | "spaces" | "text"
        ) {
            log.push(format!(
                "Home section {index}: dropped unknown type {type_value}"
            ));
            continue;
        }
        if converted.len() >= MAX_SECTIONS {
            log.push(format!(
                "Home section {index}: dropped, the home holds at most 64 sections"
            ));
            continue;
        }
        if matches!(kind, "posts" | "recent_posts" | "featured_posts")
            && let Some(space_value) = fields.get("space")
            && space_value
                .as_str()
                .is_some_and(|space| !valid_identifier(space))
        {
            log.push(format!(
                "Home section {index}: dropped, its space filter {space_value} matches no space"
            ));
            continue;
        }

        let mut section_log = SectionLog { log, index, kind };
        let band = band(fields, &mut section_log);
        let props = match kind {
            "hero" => hero(fields, &mut section_log)?,
            "posts" | "recent_posts" | "featured_posts" => posts(kind, fields, &mut section_log),
            "spaces" => spaces(fields, &mut section_log),
            "text" => text(fields, &mut section_log),
            _ => unreachable!("known legacy home section type"),
        };
        let name = match kind {
            "hero" => "Featured posts",
            "posts" | "recent_posts" | "featured_posts" => "Posts",
            "spaces" => "Spaces",
            "text" => "Text",
            _ => unreachable!("known legacy home section type"),
        };
        let position = converted.len() + 1;
        converted.push(section(position, name, band, props));
    }
    Ok(PageDocument {
        sections: converted,
        ..PageDocument::default()
    })
}

/// The home a build renders without a database: one section listing every
/// public space as cards.
pub fn default_document() -> PageDocument {
    PageDocument {
        sections: vec![section(
            1,
            "Spaces",
            SectionBand::default(),
            PageSectionProps::Spaces {
                title: String::new(),
                count: None,
                layout: "cards".into(),
                card_style: "standard".into(),
            },
        )],
        ..PageDocument::default()
    }
}

fn section(position: usize, name: &str, band: SectionBand, props: PageSectionProps) -> PageSection {
    PageSection {
        id: format!("section-{position}"),
        name: name.into(),
        links: Default::default(),
        show_on: None,
        style: String::new(),
        band,
        reveal: Reveal::None,
        css: String::new(),
        css_enabled: false,
        script: None,
        script_enabled: false,
        props,
    }
}

struct SectionLog<'a> {
    log: &'a mut Vec<String>,
    index: usize,
    kind: &'a str,
}

impl SectionLog<'_> {
    fn dropped(&mut self, key: &str, value: &Value) {
        self.log.push(format!(
            "Home section {} ({}): dropped {key} = {value}",
            self.index, self.kind
        ));
    }

    fn note(&mut self, message: &str) {
        self.log.push(format!(
            "Home section {} ({}): {message}",
            self.index, self.kind
        ));
    }
}

fn band(fields: &Map<String, Value>, log: &mut SectionLog<'_>) -> SectionBand {
    let mut result = SectionBand::default();
    for key in BAND_KEYS {
        let Some(value) = fields.get(key) else {
            continue;
        };
        match key {
            "bg_color" => {
                let accepted = value.as_str().is_some_and(|color| {
                    let bare_hex = !color.starts_with('#')
                        && matches!(color.len(), 6 | 8)
                        && color.chars().all(|c| c.is_ascii_hexdigit());
                    !bare_hex
                        && SectionBand {
                            background_color: color.into(),
                            ..Default::default()
                        }
                        .validate()
                        .is_ok()
                });
                if let Some(color) = value.as_str().filter(|_| accepted) {
                    result.background_color = color.into();
                } else {
                    log.dropped(key, value);
                }
            }
            "full_bleed" => {
                if let Some(value) = value.as_bool() {
                    result.full_bleed = value;
                } else {
                    log.dropped(key, value);
                }
            }
            "sticky" => {
                if let Some(value) = value.as_bool() {
                    result.sticky = value;
                } else {
                    log.dropped(key, value);
                }
            }
            "sticky_height" => {
                let accepted = value.as_str().is_some_and(|height| {
                    SectionBand {
                        sticky_height: height.into(),
                        ..Default::default()
                    }
                    .validate()
                    .is_ok()
                });
                if let Some(height) = value.as_str().filter(|_| accepted) {
                    result.sticky_height = height.into();
                } else {
                    log.dropped(key, value);
                }
            }
            "bg_image" => {
                if value.as_str() != Some("") {
                    log.dropped(key, value);
                }
            }
            _ => unreachable!("known band key"),
        }
    }
    result
}

fn hero(fields: &Map<String, Value>, log: &mut SectionLog<'_>) -> Result<PageSectionProps> {
    let mut kept = Map::new();
    for key in HERO_KEYS {
        if key == "source" {
            match fields.get(key) {
                Some(value) if matches!(value.as_str(), Some("spaces" | "recent")) => {
                    kept.insert(key.into(), value.clone());
                }
                Some(value) => {
                    log.dropped(key, value);
                    kept.insert(key.into(), Value::String("spaces".into()));
                }
                None => {
                    kept.insert(key.into(), Value::String("spaces".into()));
                }
            }
            continue;
        }
        let Some(value) = fields.get(key) else {
            continue;
        };
        let candidate = Map::from_iter([(key.to_owned(), value.clone())]);
        let accepted = serde_json::from_value::<FeaturedPosts>(Value::Object(candidate))
            .is_ok_and(|feature| feature.validate().is_ok());
        if accepted {
            kept.insert(key.into(), value.clone());
        } else {
            log.dropped(key, value);
        }
    }
    let feature = serde_json::from_value::<FeaturedPosts>(Value::Object(kept))?;
    unknown_keys(fields, &HERO_KEYS, log);
    Ok(PageSectionProps::FeaturedPosts { feature })
}

fn posts(kind: &str, fields: &Map<String, Value>, log: &mut SectionLog<'_>) -> PageSectionProps {
    let title = match fields.get("title") {
        Some(Value::String(title)) => title.clone(),
        Some(value) => {
            log.dropped("title", value);
            String::new()
        }
        None => String::new(),
    };
    let source = match kind {
        "recent_posts" => {
            if let Some(value) = fields.get("source") {
                log.dropped("source", value);
            }
            PostsSource::Recent
        }
        "featured_posts" => {
            if let Some(value) = fields.get("source") {
                log.dropped("source", value);
            }
            PostsSource::Featured
        }
        "posts" => match fields.get("source") {
            None => PostsSource::Recent,
            Some(Value::String(source)) if source == "featured" => PostsSource::Featured,
            Some(Value::String(source)) if source == "recent" => PostsSource::Recent,
            Some(value) => {
                log.dropped("source", value);
                PostsSource::Recent
            }
        },
        _ => unreachable!("known posts section type"),
    };
    let layout = legacy_layout(fields, log);
    let count = match source {
        PostsSource::Featured => {
            if let Some(value) = fields.get("count") {
                log.dropped("count", value);
            }
            Some(FEATURED_COUNT)
        }
        PostsSource::Recent => match fields.get("count") {
            None => Some(DEFAULT_RECENT_COUNT),
            Some(value) => match value.as_u64() {
                Some(n) if n <= MAX_RECENT_COUNT => Some(n as u32),
                Some(n) => {
                    log.note(&format!("count {n} lowered to 100"));
                    Some(MAX_RECENT_COUNT as u32)
                }
                None => {
                    log.dropped("count", value);
                    Some(DEFAULT_RECENT_COUNT)
                }
            },
        },
    };
    let space = match fields.get("space") {
        None => None,
        Some(Value::String(space)) => Some(space.clone()),
        Some(value) => {
            log.dropped("space", value);
            None
        }
    };
    let slugs = match fields.get("slugs") {
        None => Vec::new(),
        Some(Value::Array(items)) => {
            let mut candidates = Vec::new();
            for (index, item) in items.iter().enumerate() {
                let valid = item.as_str().is_some_and(|slug| {
                    slug.len() <= 512
                        && !slug.contains(['\\', '\0'])
                        && slug.split('/').all(valid_identifier)
                });
                if let Some(slug) = item.as_str().filter(|_| valid) {
                    candidates.push(slug.to_owned());
                } else {
                    log.dropped(&format!("slugs[{index}]"), item);
                }
            }
            if candidates.len() > MAX_SLUGS {
                let dropped = candidates.len() - MAX_SLUGS;
                candidates.truncate(MAX_SLUGS);
                log.note(&format!("kept the first 64 slugs and dropped {dropped}"));
            }
            candidates
        }
        Some(value) => {
            log.dropped("slugs", value);
            Vec::new()
        }
    };
    unknown_keys(fields, &POSTS_KEYS, log);
    PageSectionProps::Posts {
        title,
        source,
        count,
        pagination: false,
        space,
        category: None,
        tag: None,
        byline: None,
        slugs,
        allocation: PostsAllocation::Independent,
        presentation: PostsPresentation::Cards { layout },
    }
}

fn spaces(fields: &Map<String, Value>, log: &mut SectionLog<'_>) -> PageSectionProps {
    let layout = legacy_layout(fields, log);
    if let Some(value) = fields.get("count") {
        log.dropped("count", value);
    }
    let card_style = match fields.get("card_style") {
        None => "standard".into(),
        Some(Value::String(style)) if style.is_empty() => "standard".into(),
        Some(Value::String(style)) if valid_identifier(style) => style.clone(),
        Some(value) => {
            log.dropped("card_style", value);
            "standard".into()
        }
    };
    unknown_keys(fields, &SPACES_KEYS, log);
    PageSectionProps::Spaces {
        title: String::new(),
        count: None,
        layout,
        card_style,
    }
}

fn text(fields: &Map<String, Value>, log: &mut SectionLog<'_>) -> PageSectionProps {
    let title = match fields.get("title") {
        Some(Value::String(title)) => title.clone(),
        Some(value) => {
            log.dropped("title", value);
            String::new()
        }
        None => String::new(),
    };
    let body = match fields.get("body") {
        Some(Value::String(body)) => crate::render::pages::escape_attr(body),
        Some(value) => {
            log.dropped("body", value);
            String::new()
        }
        None => String::new(),
    };
    unknown_keys(fields, &TEXT_KEYS, log);
    PageSectionProps::Text { title, body }
}

fn legacy_layout(fields: &Map<String, Value>, log: &mut SectionLog<'_>) -> String {
    match fields.get("layout") {
        None => "cards".into(),
        Some(Value::String(layout)) if LAYOUTS.contains(&layout.as_str()) => layout.clone(),
        Some(value) => {
            log.dropped("layout", value);
            "cards".into()
        }
    }
}

fn unknown_keys(fields: &Map<String, Value>, known: &[&str], log: &mut SectionLog<'_>) {
    let mut keys: Vec<_> = fields
        .keys()
        .filter(|key| {
            key.as_str() != "type"
                && !BAND_KEYS.contains(&key.as_str())
                && !known.contains(&key.as_str())
        })
        .collect();
    keys.sort_unstable();
    for key in keys {
        if let Some(value) = fields.get(key) {
            log.dropped(key, value);
        }
    }
}
