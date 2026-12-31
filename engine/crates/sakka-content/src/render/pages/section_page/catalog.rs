//! Existing space catalog partials fed with lightweight public projections.
//! No article body compilation or extraction is needed for these collections.

use super::*;
use crate::page_document::{FeaturedPosts, SectionBand};
use crate::render::library_media::encode_url_delimiters;
use crate::render::pages::home::resolve_section_style;
use serde_json::{Value, json};

pub(super) fn featured(
    graph: &ContentGraph,
    themes: &Path,
    theme: &str,
    feature: &FeaturedPosts,
    selected: &[ContentId],
    spaces: &[SpaceView],
) -> Result<Value> {
    let catalog = build_hero_catalog(themes, theme);
    let (style, mode, slots) = resolve_hero(&feature.hero_style, &catalog).unwrap_or_default();
    let mut props = serde_json::to_value(feature)?;
    props["hero_image"] = normalize_media_src(&feature.hero_image).into();
    let items = if feature.source == "spaces" {
        spaces
            .iter()
            .take(feature.limit as usize)
            .map(featured_from_space)
            .collect::<Vec<_>>()
    } else {
        selected
            .iter()
            .map(|id| {
                let post = post_card(graph, *id);
                FeaturedItem {
                    title: post.title,
                    summary: post.summary,
                    cover: post.cover,
                    kicker: post.tags.first().cloned().unwrap_or_default(),
                    link: post.url,
                    date: post.date,
                }
            })
            .collect()
    };
    Ok(
        json!({"section_type":"hero","props":props,"style":style,"mode":mode,"slots":slots,"items":items}),
    )
}

pub(super) fn posts(
    graph: &ContentGraph,
    themes: &Path,
    theme: &str,
    style: &str,
    selected: &[ContentId],
    props: &PageSectionProps,
    page: usize,
) -> Result<Value> {
    let PageSectionProps::Posts {
        count,
        pagination,
        title,
        ..
    } = props
    else {
        unreachable!()
    };
    let count = count.map(|n| n as usize).unwrap_or(selected.len());
    let start = if *pagination { (page - 1) * count } else { 0 };
    let posts: Vec<_> = selected
        .iter()
        .skip(start)
        .take(count)
        .map(|id| post_card(graph, *id))
        .collect();
    let catalog = build_section_catalog(themes, theme);
    let props = std::collections::HashMap::from([(
        "section_style".into(),
        toml::Value::String(style.into()),
    )]);
    let (style, slots) = resolve_section_style("posts", &props, &catalog).unwrap_or_default();
    Ok(
        json!({"section_type":"posts","title":title,"props":{},"style":style,"slots":slots,"posts":posts}),
    )
}

pub(super) fn band_css(css: &mut String, root: &str, band: &SectionBand) {
    let mut rules = String::new();
    if !band.background_color.is_empty() {
        rules.push_str(&format!("background-color:{};", band.background_color));
    }
    if !band.background_image.is_empty() {
        rules.push_str(&format!(
            "background-image:url('{}');background-size:cover;background-position:center;",
            encode_url_delimiters(&normalize_media_src(&band.background_image))
        ));
    }
    if band.sticky {
        rules.push_str(&format!(
            "min-height:{};",
            if band.sticky_height.is_empty() {
                "200vh"
            } else {
                &band.sticky_height
            }
        ));
    }
    if !rules.is_empty() {
        css.push_str(&format!("#{root}{{{rules}}}"));
    }
}
