use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::serve::AppState;
use super::ApiError;
use super::components::ThemeQuery;
use super::responses::OkResponse;

/// Available section types and their field schemas. Shared with the space
/// section-types catalog (api::spaces) — both editors consume one shape.
#[derive(Serialize, schemars::JsonSchema)]
pub struct SectionTypeDef {
    pub(crate) name: &'static str,
    pub(crate) label: &'static str,
    pub(crate) fields: Vec<FieldDef>,
}

#[derive(Serialize, Default, schemars::JsonSchema)]
pub struct FieldDef {
    pub(crate) name: &'static str,
    pub(crate) label: &'static str,
    pub(crate) field_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) default: Option<serde_json::Value>,
    // `#[schemars(default)]` marks the field not-required in the generated
    // schema, matching the wire: schemars only reads `Option<T>` as a signal
    // of optionality by default, so a non-Option field with
    // `skip_serializing_if` (this one, and `collapsible` below) would
    // otherwise stay in the schema's `required` list even though the key is
    // genuinely omitted whenever it's empty/false — Value.Check would then
    // reject the majority of real catalog entries.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(default)]
    pub(crate) options: Vec<&'static str>,
    /// Purpose group the editor renders this field under (e.g. "Content",
    /// "Band", "Mascot"). Ungrouped fields render flat, as before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) group: Option<&'static str>,
    /// Render hint for enum fields: "segmented" shows the options as a
    /// segmented control instead of a dropdown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) control: Option<&'static str>,
    /// One-line helper the editor shows under the control.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) hint: Option<&'static str>,
    /// Only show this field while another field holds a given value
    /// (e.g. scroll distance only while "pin while scrolling" is on).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) show_when: Option<ShowWhen>,
    /// This field's group renders as a collapsible disclosure, closed until
    /// any of the group's fields holds a value (e.g. the hero mascot).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[schemars(default)]
    pub(crate) collapsible: bool,
}

#[derive(Serialize, Default, schemars::JsonSchema)]
pub struct ShowWhen {
    pub(crate) field: &'static str,
    pub(crate) eq: serde_json::Value,
}

/// Layout fields shared by all section types. Grouped under "Band" — they
/// shape the section's band (width, backdrop, scroll pinning), not its content.
fn layout_fields() -> Vec<FieldDef> {
    vec![
        FieldDef { name: "bg_color",      label: "Background Color",   field_type: "text",    default: None,
                   group: Some("Band"), ..Default::default() },
        FieldDef { name: "full_bleed",     label: "Full-width band",    field_type: "boolean", default: Some(serde_json::json!(false)),
                   group: Some("Band"),
                   hint: Some("The section spans the whole viewport instead of the content column."),
                   ..Default::default() },
        FieldDef { name: "sticky",         label: "Pin while scrolling", field_type: "boolean", default: Some(serde_json::json!(false)),
                   group: Some("Band"),
                   hint: Some("The section stays put while the page scrolls past it."),
                   ..Default::default() },
        FieldDef { name: "sticky_height",  label: "Scroll distance",    field_type: "text",    default: Some(serde_json::json!("200vh")),
                   group: Some("Band"),
                   show_when: Some(ShowWhen { field: "sticky", eq: serde_json::json!(true) }),
                   ..Default::default() },
    ]
}

fn section_type_defs() -> Vec<SectionTypeDef> {
    vec![
        // The catalog-driven decorator×hero banner — the SAME shape as the space
        // hero (api::spaces::section_types), but with home content sources
        // (feature blogs / latest articles across blogs) and no picked-by-slug.
        SectionTypeDef {
            name: "hero",
            label: "Hero",
            fields: vec![
                FieldDef { name: "hero_style",    label: "Hero style",  field_type: "hero_style",    default: Some(serde_json::json!("focus")), ..Default::default() },
                FieldDef { name: "decorator",     label: "Decorator",   field_type: "hero_decorator",default: Some(serde_json::json!("rune")),  ..Default::default() },
                FieldDef { name: "source",        label: "What the hero features", field_type: "select", default: Some(serde_json::json!("spaces")), options: vec!["spaces", "recent"],
                           group: Some("Content"), ..Default::default() },
                FieldDef { name: "limit",         label: "Items shown", field_type: "number", default: Some(serde_json::json!(5)),
                           group: Some("Content"), ..Default::default() },
                FieldDef { name: "top_bar",       label: "Site nav rides inside the band", field_type: "boolean", default: Some(serde_json::json!(false)),
                           group: Some("Band"), ..Default::default() },
                FieldDef { name: "sidebar_bg",    label: "Sidebar backdrop", field_type: "select", default: Some(serde_json::json!("transparent")), options: vec!["transparent", "solid"],
                           group: Some("Band"), control: Some("segmented"), ..Default::default() },
                FieldDef { name: "hero_image",    label: "Image",       field_type: "image", default: None,
                           group: Some("Mascot"), collapsible: true,
                           hint: Some("A character or emblem pinned to the hero band."),
                           ..Default::default() },
                FieldDef { name: "mascot_size",   label: "Size",        field_type: "select", default: Some(serde_json::json!("lg")), options: vec!["sm", "md", "lg", "xl"],
                           group: Some("Mascot"), collapsible: true, control: Some("segmented"), ..Default::default() },
                FieldDef { name: "mascot_layer",  label: "Layer",       field_type: "select", default: Some(serde_json::json!("behind")), options: vec!["behind", "front"],
                           group: Some("Mascot"), collapsible: true, control: Some("segmented"),
                           hint: Some("Behind: peeks out from under the hero content. In front: overlaps it."),
                           ..Default::default() },
                FieldDef { name: "mascot_anchor", label: "Anchor",      field_type: "select", default: Some(serde_json::json!("bottom-right")), options: vec!["bottom-right", "bottom-left", "right", "bottom-center"],
                           group: Some("Mascot"), collapsible: true, control: Some("segmented"), ..Default::default() },
                FieldDef { name: "mascot_flip",   label: "Mirror horizontally", field_type: "boolean", default: Some(serde_json::json!(false)),
                           group: Some("Mascot"), collapsible: true, ..Default::default() },
            ],
        },
        // The merged posts section: one type, a `source` toggle between the
        // two intents ("recent" = a self-filling stream tuned by count+space,
        // "featured" = a hand-picked shelf of slugs). `recent_posts` and
        // `featured_posts` stay valid forever as legacy aliases (see
        // VALID_TYPES) — this is the shape the editor now writes for both.
        SectionTypeDef {
            name: "posts",
            label: "Posts",
            fields: vec![
                FieldDef { name: "source", label: "Source", field_type: "select", default: Some(serde_json::json!("recent")), options: vec!["recent", "featured"], ..Default::default() },
                FieldDef { name: "layout", label: "Layout", field_type: "preset", default: Some(serde_json::json!("cards")), options: vec![], ..Default::default() },
                FieldDef { name: "title", label: "Section title", field_type: "text", default: None, options: vec![], ..Default::default() },
                FieldDef { name: "count", label: "Number of posts", field_type: "number", default: Some(serde_json::json!(6)), options: vec![],
                           show_when: Some(ShowWhen { field: "source", eq: serde_json::json!("recent") }), ..Default::default() },
                FieldDef { name: "space", label: "Filter by space (slug)", field_type: "text", default: None, options: vec![],
                           show_when: Some(ShowWhen { field: "source", eq: serde_json::json!("recent") }), ..Default::default() },
                FieldDef { name: "slugs", label: "Post slugs (space/category/post)", field_type: "slugs", default: Some(serde_json::json!([])), options: vec![],
                           show_when: Some(ShowWhen { field: "source", eq: serde_json::json!("featured") }), ..Default::default() },
            ],
        },
        SectionTypeDef {
            name: "spaces",
            label: "Spaces",
            fields: vec![
                FieldDef { name: "layout",     label: "Layout",      field_type: "preset",      default: Some(serde_json::json!("cards")),      options: vec![], ..Default::default() },
                FieldDef { name: "count",      label: "Max spaces to show", field_type: "number", default: Some(serde_json::json!(6)),           options: vec![], ..Default::default() },
                FieldDef { name: "card_style", label: "Card style",  field_type: "card_style",  default: Some(serde_json::json!("standard")),   options: vec![], ..Default::default() },
            ],
        },
        SectionTypeDef {
            name: "text",
            label: "Text Block",
            fields: vec![
                FieldDef { name: "title", label: "Heading", field_type: "text", default: None, options: vec![], ..Default::default() },
                FieldDef { name: "body",  label: "Content (HTML)", field_type: "textarea", default: None, options: vec![], ..Default::default() },
            ],
        },
    ]
}

// "recent_posts"/"featured_posts" stay valid forever: existing stored
// sections and any raw API writer keep working (aliased into "posts" only
// in the editor's GET response — see `normalize_legacy_posts`).
const VALID_TYPES: &[&str] = &["hero", "posts", "recent_posts", "featured_posts", "spaces", "text"];

#[derive(Serialize, schemars::JsonSchema)]
pub struct HomeSectionsResponse {
    sections: Vec<serde_json::Value>,
    types: Vec<SectionTypeDef>,
    /// Layout fields shared across all section types (bg_color, full_bleed, sticky, etc.)
    layout_fields: Vec<FieldDef>,
}

/// Read the instance's home sections from settings (`home.sections`) — the
/// raw stored shape, untouched (legacy `recent_posts`/`featured_posts` stay
/// exactly as stored; see `normalize_legacy_posts` for the editor-facing view).
async fn read_sections(pool: &sakka_db::Pool) -> Vec<serde_json::Value> {
    sakka_db::settings::get(pool, sakka_db::settings::HOME_SECTIONS)
        .await
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| vec![serde_json::json!({"type": "spaces"})])
}

/// Normalize legacy-typed sections into the merged "posts" shape, GET-response
/// only: `{type:"recent_posts", ...}` becomes `{type:"posts", source:"recent",
/// ...}` (other fields carried through unchanged); `featured_posts` maps to
/// `source:"featured"` the same way. A stored "posts" section, or any other
/// type, passes through unchanged.
///
/// This never touches the stored settings row — `update_home_sections` /
/// `update_portal_config` still accept and store `recent_posts`/`featured_posts`
/// forever (see VALID_TYPES). The editor reads the merged shape here and
/// writes it back on save, so existing homepages migrate lazily, one save at
/// a time, with no migration step and no stored-data rewrite.
fn normalize_legacy_posts(sections: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
    sections
        .into_iter()
        .map(|mut sec| {
            let legacy_source = match sec.get("type").and_then(|v| v.as_str()) {
                Some("recent_posts") => Some("recent"),
                Some("featured_posts") => Some("featured"),
                _ => None,
            };
            if let Some(source) = legacy_source {
                if let Some(obj) = sec.as_object_mut() {
                    obj.insert("type".to_string(), serde_json::json!("posts"));
                    obj.insert("source".to_string(), serde_json::json!(source));
                }
            }
            sec
        })
        .collect()
}

/// `GET /api/home-sections` — read current home sections + available types.
/// Portal data is instance-scoped; a `?theme=` param is accepted and ignored
/// (older clients send it). Sections are normalized (see
/// `normalize_legacy_posts`) — this is the response the Sections editor binds
/// its working copy to, so a legacy-typed homepage already shows as "Posts"
/// with a source toggle instead of two separate legacy rows.
pub async fn get_home_sections(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(_query): axum::extract::Query<ThemeQuery>,
) -> Result<Json<HomeSectionsResponse>, ApiError> {
    Ok(Json(HomeSectionsResponse {
        sections: normalize_legacy_posts(read_sections(&state.pool).await),
        types: section_type_defs(),
        layout_fields: layout_fields(),
    }))
}

#[derive(Deserialize)]
pub struct UpdateSections {
    sections: Vec<serde_json::Value>,
}

/// Validate a CSS length like the ones `home.html` interpolates raw into an
/// inline `style="min-height:{{ sticky_height }};"` — Tera's autoescape does
/// not cover `; : ( )`, so an unconstrained value is a stored-CSS-injection
/// vector on the public home page. Grammar: `^\d{1,4}(\.\d+)?(vh|px|rem|em|%)$`,
/// anchored, lowercase units only.
///
/// Hand-rolled rather than via the `regex` crate: `regex` is a dependency of
/// `sakka-content`, not of this crate (mirrors `backdrop_height_is_valid` in
/// `api::themes::appearance`, which validates the same shape of value for the
/// same write-boundary reason).
fn is_valid_css_length(value: &str) -> bool {
    const UNITS: [&str; 5] = ["vh", "px", "rem", "em", "%"];

    let Some(unit) = UNITS.iter().find(|u| value.ends_with(*u)) else {
        return false;
    };
    let number = &value[..value.len() - unit.len()];
    let (int_part, frac_part) = match number.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (number, None),
    };

    let is_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !is_digits(int_part) || int_part.len() > 4 {
        return false;
    }
    match frac_part {
        Some(frac) => is_digits(frac),
        None => true,
    }
}

/// Validate a sections list (shared by both write paths).
fn validate_sections(sections: &[serde_json::Value]) -> Result<(), ApiError> {
    if sections.len() > 20 {
        return Err(ApiError::bad_request("Maximum 20 sections allowed"));
    }
    for (i, sec) in sections.iter().enumerate() {
        let sec_type = sec.get("type")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ApiError::bad_request(
                format!("Section {} is missing 'type' field", i)
            ))?;
        if !VALID_TYPES.contains(&sec_type) {
            return Err(ApiError::bad_request(
                format!("Unknown section type '{}' at index {}", sec_type, i)
            ));
        }
        if let Some(bg) = sec.get("bg_color").and_then(|v| v.as_str()) {
            let ok = bg.is_empty()
                || (bg.starts_with('#') && bg.len() >= 4 && bg.len() <= 9
                    && bg[1..].chars().all(|c| c.is_ascii_hexdigit()))
                || bg.chars().all(|c| c.is_ascii_alphabetic());
            if !ok {
                return Err(ApiError::bad_request(format!(
                    "Section {i}: 'bg_color' must be a hex color or a CSS color name"
                )));
            }
        }
        if let Some(sh) = sec.get("sticky_height").and_then(|v| v.as_str()) {
            if !sh.is_empty() && !is_valid_css_length(sh) {
                return Err(ApiError::bad_request(format!(
                    "Section {i}: 'sticky_height' must be a CSS length like '200vh', '640px', or '50%'"
                )));
            }
        }
        // `bg_image` is not currently populated from this JSON by the renderer
        // (sakka_content::render::pages hardcodes it to None), but home.html's
        // template already interpolates `section.bg_image` raw into
        // `background-image:url('/media/{{ section.bg_image }}')` — the same
        // raw-into-style sink as bg_color/sticky_height. Validate it now, at
        // the write boundary, so it can't ship unguarded the day it's wired up.
        if let Some(bg_image) = sec.get("bg_image").and_then(|v| v.as_str()) {
            if bg_image.contains([';', ':', '\'', '"', '(', ')']) {
                return Err(ApiError::bad_request(format!(
                    "Section {i}: 'bg_image' must not contain ';', ':', quotes, or parentheses"
                )));
            }
        }
        if sec_type == "hero" {
            let str_enum = |key: &str, allowed: &[&str]| -> Result<(), ApiError> {
                match sec.get(key).and_then(|v| v.as_str()) {
                    Some(v) if !allowed.contains(&v) => Err(ApiError::bad_request(
                        format!("Section {i}: '{key}' must be one of {allowed:?}")
                    )),
                    _ => Ok(()),
                }
            };
            str_enum("source", &["spaces", "recent"])?;
            str_enum("mascot_size", &["sm", "md", "lg", "xl"])?;
            str_enum("mascot_layer", &["behind", "front"])?;
            str_enum("mascot_anchor", &["bottom-right", "bottom-left", "right", "bottom-center"])?;
            str_enum("sidebar_bg", &["transparent", "solid"])?;
            if let Some(limit) = sec.get("limit") {
                let n = limit.as_i64().ok_or_else(|| ApiError::bad_request(
                    format!("Section {i}: 'limit' must be an integer")))?;
                if !(1..=100).contains(&n) {
                    return Err(ApiError::bad_request(format!("Section {i}: 'limit' must be between 1 and 100")));
                }
            }
        }
        // Only the merged "posts" type carries an explicit `source` — the
        // legacy `recent_posts`/`featured_posts` names imply their own
        // source from the type string and are never expected to carry this
        // key, so they stay unvalidated for it (mirrors how they're already
        // excluded from every other type-specific check in this function).
        if sec_type == "posts" {
            let str_enum = |key: &str, allowed: &[&str]| -> Result<(), ApiError> {
                match sec.get(key).and_then(|v| v.as_str()) {
                    Some(v) if !allowed.contains(&v) => Err(ApiError::bad_request(
                        format!("Section {i}: '{key}' must be one of {allowed:?}")
                    )),
                    _ => Ok(()),
                }
            };
            str_enum("source", &["recent", "featured"])?;
        }
    }
    Ok(())
}

/// `PUT /api/home-sections` — validate and save home sections, trigger rebuild.
/// Instance-scoped; `?theme=` accepted and ignored.
pub async fn update_home_sections(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(_query): axum::extract::Query<ThemeQuery>,
    Json(body): Json<UpdateSections>,
) -> Result<Json<OkResponse>, ApiError> {
    validate_sections(&body.sections)?;

    let json = serde_json::to_string(&body.sections)
        .map_err(|e| ApiError::bad_request(format!("Invalid JSON: {}", e)))?;
    sakka_db::settings::set(&state.pool, sakka_db::settings::HOME_SECTIONS, &json).await?;

    state.build_queue.build_background();

    Ok(Json(OkResponse { ok: true }))
}

/// `POST /api/home-sections/preview?theme=<slug>` — render homepage from sections JSON.
/// (The theme param is only meaningful here for preview rendering context.)
pub async fn preview_home(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(_query): axum::extract::Query<ThemeQuery>,
    Json(body): Json<UpdateSections>,
) -> Result<Json<OkResponse>, ApiError> {
    // Same guard as the write paths and the render-to-token endpoint: cap the
    // section count and reject bad types/bg_color before ever rendering, so
    // this authenticated "server preview" button can't be driven into an
    // unbounded synchronous render, and unvalidated CSS can't reach
    // `_home-preview.html` in the PUBLIC output dir.
    validate_sections(&body.sections)?;

    let sections_json = serde_json::to_string(&body.sections)
        .map_err(|e| ApiError::bad_request(format!("Invalid JSON: {}", e)))?;

    let project_dir = state.project_dir.clone();
    let output_dir = state.output_dir.clone();

    tokio::task::spawn_blocking(move || {
        use sakka_content::config::SiteConfig;
        use sakka_content::content::graph::ContentGraph;
        use sakka_content::render::pages;
        use sakka_content::render::templates::TemplateEngine;

        let config = SiteConfig::load(&project_dir)?;
        let themes_dir = project_dir.join("themes");

        // Reuse the cached graph while content + config are unchanged: this
        // "server preview" fires on demand, but the per-keystroke render endpoint
        // below shares the same cache, so neither re-walks + re-parses every
        // `.typ` across all spaces on each call.
        let graph = ContentGraph::load_cached(&project_dir, config, false, None)?;
        // `render_home` only ever renders `home.html` (+ its inherited base)
        // through the HOME theme's own engine — card data and the catalog
        // read manifests directly, not the TemplateEngine (see
        // `render_home_endpoint` below, which makes the same observation).
        // Loading `graph.unique_themes()` here pulled in every OTHER space's
        // theme too, so a completely unrelated space's broken or dangling
        // theme 500'd this preview; load only the theme this render actually
        // touches. A broken home theme itself failing here is still
        // coherent — the caller is explicitly previewing the home page.
        let theme = graph.config().home_theme().to_string();
        let templates = TemplateEngine::load(&themes_dir, &[theme.as_str()])?;

        let html = pages::render_home(&templates, &graph, &themes_dir, &sections_json)?;

        // Write to output directory so the static file server serves it
        std::fs::write(output_dir.join("_home-preview.html"), &html)?;

        Ok::<_, anyhow::Error>(())
    })
    .await
    .map_err(|e| ApiError::internal(format!("Preview task failed: {}", e)))?
    .map_err(|e| ApiError::internal(format!("Preview render failed: {}", e)))?;

    Ok(Json(OkResponse { ok: true }))
}

// ── Render-to-token endpoint ───────────────────────────────────────────────

#[derive(Deserialize)]
pub struct RenderHome {
    pub sections: Vec<serde_json::Value>,
    #[serde(default)] pub nav_links: Vec<serde_json::Value>,
    #[serde(default)] pub header: serde_json::Value,
    #[serde(default)] pub footer: serde_json::Value,
    #[allow(dead_code)]
    #[serde(default)] pub theme: String,
    #[serde(default = "default_mode")] pub mode: String,
}

fn default_mode() -> String { "light".into() }

/// Single-use preview token for a render-to-token request.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct RenderTokenResponse {
    pub token: String,
}

/// `POST /api/home-sections/render` — render the home 1:1 from unsaved config,
/// store under a preview token, return `{ token }`.
pub async fn render_home_endpoint(
    State(state): State<Arc<AppState>>,
    Json(body): Json<RenderHome>,
) -> Result<Json<RenderTokenResponse>, ApiError> {
    use sakka_content::render::pages::PreviewChrome;

    // Same guard as the write paths: cap the section count and reject bad types
    // before rendering, so this per-edit endpoint can't be driven into an
    // unbounded synchronous render with an arbitrarily long sections list.
    validate_sections(&body.sections)?;

    let sections_json = serde_json::to_string(&body.sections)
        .map_err(|e| ApiError::bad_request(format!("Invalid JSON: {e}")))?;
    let header = &body.header;
    let chrome = PreviewChrome {
        nav_links: serde_json::from_value(serde_json::Value::Array(body.nav_links.clone()))
            .unwrap_or_default(),
        footer_text: body.footer.get("text")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        logo_url: header.get("logo_url")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        logo_position: header.get("logo_position")
            .and_then(|v| v.as_str())
            .unwrap_or("left")
            .to_string(),
        logo_size: header.get("logo_size")
            .and_then(|v| v.as_str())
            .unwrap_or("medium")
            .to_string(),
        show_title: header.get("show_title")
            .map(|v| v.as_str() != Some("false"))
            .unwrap_or(true),
    };
    let mode = if body.mode == "dark" { "dark" } else { "light" }.to_string();
    let project_dir = state.project_dir.clone();

    let html = tokio::task::spawn_blocking(move || {
        use sakka_content::config::SiteConfig;
        use sakka_content::content::graph::ContentGraph;
        use sakka_content::render::pages;
        use sakka_content::render::templates::TemplateEngine;

        let config = SiteConfig::load(&project_dir)?;
        let themes_dir = project_dir.join("themes");
        // This endpoint fires on every debounced editor keystroke. Reuse the
        // cached graph while content + config are unchanged so a preview render
        // is no longer O(posts) disk reads + frontmatter parses per keystroke —
        // it mirrors the cached TemplateEngine used just below.
        let graph = ContentGraph::load_cached(&project_dir, config, false, None)?;
        // The home render only touches one theme (home.html + its inherited
        // base); card data and the catalog read manifests directly, not the
        // engine. Use the cached engine so per-keystroke previews reuse the
        // parsed templates while they're unchanged — the gallery-preview
        // endpoints use load_cached for the same reason.
        let theme = graph.config().home_theme().to_string();
        let templates = TemplateEngine::load_cached(&themes_dir, &theme)?;
        pages::render_home_preview(&templates, &graph, &themes_dir, &sections_json, &chrome, &mode)
    })
    .await
    .map_err(|e| ApiError::internal(format!("Preview task failed: {e}")))?
    .map_err(|e| ApiError::internal(format!("Preview render failed: {e}")))?;

    // Store under a preview token — uses the shared helper so TTL sweep and
    // MAX_ENTRIES eviction apply here too (this endpoint fires on every editor
    // edit; without the sweep the store would grow unbounded within the TTL).
    let raw = crate::api::preview_handler::store_preview_html(&state, html).await;
    Ok(Json(RenderTokenResponse { token: raw }))
}

// ── Portal config API ──────────────────────────────────────────────────────

/// The header chrome block of `PortalConfig`. Always computed with exactly
/// these four keys (see `get_portal_config`) — never free-form despite the
/// surrounding response carrying genuinely free-form fields too, so it gets
/// its own typed shape rather than `serde_json::Value`.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PortalHeader {
    pub logo_url: String,
    pub logo_position: String,
    pub logo_size: String,
    pub show_title: String,
}

/// The footer chrome block of `PortalConfig`. Always exactly one key.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PortalFooter {
    pub text: String,
}

/// Full portal config (sections + header + nav + footer).
///
/// Portal data is INSTANCE-scoped (the site has one homepage): it lives in
/// settings — the same keys the build reads — not under any theme. Themes
/// only decide how it renders.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PortalConfig {
    pub sections: Vec<serde_json::Value>,
    /// Stored verbatim from whatever was last PUT (`update_portal_config`
    /// only checks `nav.is_array()`, not each entry's shape) — genuinely an
    /// array of arbitrary link objects, so items stay `serde_json::Value`
    /// rather than a typed `NavLink`; `Vec` (rather than a bare `Value`)
    /// matches the sibling `RenderHome.nav_links` field and the read path
    /// below, which always resolves to an array.
    pub nav_links: Vec<serde_json::Value>,
    pub header: PortalHeader,
    pub footer: PortalFooter,
}

/// `GET /api/portal/config` — read the portal config. `?theme=` accepted and
/// ignored (older clients send it). `sections` is normalized the same way as
/// `get_home_sections` (see `normalize_legacy_posts`) — the two GET responses
/// must agree on shape since both read the same stored settings row.
pub async fn get_portal_config(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(_query): axum::extract::Query<ThemeQuery>,
) -> Result<Json<PortalConfig>, ApiError> {
    use sakka_db::settings as s;
    let kv = |v: Option<String>| v.unwrap_or_default();

    let sections = normalize_legacy_posts(read_sections(&state.pool).await);

    let nav_links: Vec<serde_json::Value> = s::get(&state.pool, s::NAV_LINKS).await?
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default();

    let header = PortalHeader {
        logo_url:      kv(s::get(&state.pool, s::HEADER_LOGO_URL).await?),
        logo_position: s::get(&state.pool, s::HEADER_LOGO_POSITION).await?.filter(|v| !v.is_empty()).unwrap_or_else(|| "left".into()),
        logo_size:     s::get(&state.pool, s::HEADER_LOGO_SIZE).await?.filter(|v| !v.is_empty()).unwrap_or_else(|| "medium".into()),
        show_title:    s::get(&state.pool, s::HEADER_SHOW_TITLE).await?.filter(|v| !v.is_empty()).unwrap_or_else(|| "true".into()),
    };

    let footer = PortalFooter { text: kv(s::get(&state.pool, s::SITE_FOOTER_TEXT).await?) };

    Ok(Json(PortalConfig { sections, nav_links, header, footer }))
}

/// Partial update for portal config — only set provided keys.
#[derive(Deserialize)]
pub struct UpdatePortalConfig {
    pub sections: Option<Vec<serde_json::Value>>,
    pub nav_links: Option<serde_json::Value>,
    pub header: Option<serde_json::Value>,
    pub footer: Option<serde_json::Value>,
}

/// `PUT /api/portal/config` — update portal data in the instance settings —
/// the same keys the build reads, so every tab actually renders. `?theme=`
/// accepted and ignored.
pub async fn update_portal_config(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(_query): axum::extract::Query<ThemeQuery>,
    Json(body): Json<UpdatePortalConfig>,
) -> Result<Json<OkResponse>, ApiError> {
    use sakka_db::settings as s;

    if let Some(sections) = body.sections {
        validate_sections(&sections)?;
        let json = serde_json::to_string(&sections)?;
        s::set(&state.pool, s::HOME_SECTIONS, &json).await?;
    }

    if let Some(nav) = body.nav_links {
        if !nav.is_array() {
            return Err(ApiError::bad_request("nav_links must be an array"));
        }
        s::set(&state.pool, s::NAV_LINKS, &nav.to_string()).await?;
    }

    if let Some(header) = body.header {
        if let Some(url) = header.get("logo_url").and_then(|v| v.as_str()) {
            s::set(&state.pool, s::HEADER_LOGO_URL, url).await?;
        }
        if let Some(pos) = header.get("logo_position").and_then(|v| v.as_str()) {
            if matches!(pos, "left" | "right" | "") {
                s::set(&state.pool, s::HEADER_LOGO_POSITION, pos).await?;
            }
        }
        if let Some(size) = header.get("logo_size").and_then(|v| v.as_str()) {
            if matches!(size, "small" | "medium" | "large" | "") {
                s::set(&state.pool, s::HEADER_LOGO_SIZE, size).await?;
            }
        }
        if let Some(st) = header.get("show_title").and_then(|v| v.as_str()) {
            if matches!(st, "true" | "false") {
                s::set(&state.pool, s::HEADER_SHOW_TITLE, st).await?;
            }
        }
    }

    if let Some(footer) = body.footer {
        if let Some(text) = footer.get("text").and_then(|v| v.as_str()) {
            s::set(&state.pool, s::SITE_FOOTER_TEXT, text).await?;
        }
    }

    state.build_queue.build_background();

    Ok(Json(OkResponse { ok: true }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    fn theme_q(theme: Option<&str>) -> axum::extract::Query<ThemeQuery> {
        axum::extract::Query(ThemeQuery { theme: theme.map(String::from) })
    }

    /// The Portal editor's tabs write to the instance settings the BUILD
    /// reads — regression for the dead Header/Footer tabs (they wrote
    /// theme-keyed rows nothing consumed) and for nav links being lost on a
    /// homepage theme switch.
    #[tokio::test]
    async fn portal_config_round_trips_through_instance_settings() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let _ = update_portal_config(
            State(state.clone()), theme_q(None),
            Json(UpdatePortalConfig {
                sections: Some(vec![serde_json::json!({"type": "spaces"})]),
                nav_links: Some(serde_json::json!([{"label": "Docs", "url": "/docs"}])),
                header: Some(serde_json::json!({"logo_url": "logo.png", "logo_position": "right", "logo_size": "small", "show_title": "false"})),
                footer: Some(serde_json::json!({"text": "made with sakka"})),
            }),
        ).await.expect("portal update must succeed");

        // GET echoes it back...
        let Json(cfg) = get_portal_config(State(state.clone()), theme_q(None)).await.unwrap();
        assert_eq!(cfg.nav_links[0]["label"], "Docs");
        assert_eq!(cfg.header.logo_url, "logo.png");
        assert_eq!(cfg.header.show_title, "false");
        assert_eq!(cfg.footer.text, "made with sakka");

        // ...and the BUILD sees the same values (the live store).
        let ov = sakka_db::settings::get_site_overrides(&state.pool).await.unwrap();
        assert_eq!(ov.logo_url.as_deref(), Some("logo.png"));
        assert_eq!(ov.footer_text.as_deref(), Some("made with sakka"));
        assert_eq!(ov.show_title, Some(false));
        assert_eq!(
            sakka_db::settings::home_sections(&state.pool).await,
            r#"[{"type":"spaces"}]"#,
        );
    }

    /// Settings -> Branding (web/src/pages/settings/BrandingSettings.vue) is
    /// now the only writer of header/footer; HomeSectionsPage.vue's save()
    /// stopped sending them. That's only safe because the write path treats
    /// an absent header/footer as leave-unchanged rather than reset-to-empty
    /// — this pins that guarantee down as a regression test.
    #[tokio::test]
    async fn update_omitting_header_and_footer_leaves_previously_saved_values_untouched() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // First write sets header + footer (as Settings -> Branding does).
        let _ = update_portal_config(
            State(state.clone()), theme_q(None),
            Json(UpdatePortalConfig {
                sections: None,
                nav_links: None,
                header: Some(serde_json::json!({"logo_url": "logo.png", "logo_position": "right", "logo_size": "small", "show_title": "false"})),
                footer: Some(serde_json::json!({"text": "made with sakka"})),
            }),
        ).await.expect("first update must succeed");

        // Second write (the portal editor's save path today) sends sections
        // + nav_links only — header/footer both absent.
        let _ = update_portal_config(
            State(state.clone()), theme_q(None),
            Json(UpdatePortalConfig {
                sections: Some(vec![serde_json::json!({"type": "spaces"})]),
                nav_links: Some(serde_json::json!([{"label": "Docs", "url": "/docs"}])),
                header: None,
                footer: None,
            }),
        ).await.expect("second update must succeed");

        let Json(cfg) = get_portal_config(State(state), theme_q(None)).await.unwrap();
        assert_eq!(cfg.header.logo_url, "logo.png", "header must survive an update that omits it");
        assert_eq!(cfg.header.logo_position, "right");
        assert_eq!(cfg.header.show_title, "false");
        assert_eq!(cfg.footer.text, "made with sakka", "footer must survive an update that omits it");
        // The fields that WERE sent on the second write did apply.
        assert_eq!(cfg.nav_links[0]["label"], "Docs");
    }

    /// Portal data is instance-scoped: the legacy `?theme=` param changes
    /// nothing (switching the homepage theme must not lose nav links).
    #[tokio::test]
    async fn theme_param_is_ignored() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let _ = update_portal_config(
            State(state.clone()), theme_q(Some("zine")),
            Json(UpdatePortalConfig {
                sections: None,
                nav_links: Some(serde_json::json!([{"label": "A", "url": "/a"}])),
                header: None, footer: None,
            }),
        ).await.unwrap();

        let Json(a) = get_portal_config(State(state.clone()), theme_q(Some("zine"))).await.unwrap();
        let Json(b) = get_portal_config(State(state.clone()), theme_q(Some("terminal"))).await.unwrap();
        let Json(c) = get_portal_config(State(state.clone()), theme_q(None)).await.unwrap();
        assert_eq!(a.nav_links, b.nav_links);
        assert_eq!(b.nav_links, c.nav_links);
        assert_eq!(a.nav_links[0]["label"], "A");
    }

    #[tokio::test]
    async fn update_rejects_bad_sections_and_nav_links() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = update_portal_config(
            State(state.clone()), theme_q(None),
            Json(UpdatePortalConfig {
                sections: Some(vec![serde_json::json!({"type": "bogus"})]),
                nav_links: None, header: None, footer: None,
            }),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);

        let err = update_portal_config(
            State(state), theme_q(None),
            Json(UpdatePortalConfig {
                sections: None,
                nav_links: Some(serde_json::json!({"not": "an array"})),
                header: None, footer: None,
            }),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    #[test]
    fn home_hero_type_def_exposes_catalog_fields() {
        let defs = section_type_defs();
        let hero = defs.iter().find(|d| d.name == "hero").expect("hero type");
        let names: Vec<&str> = hero.fields.iter().map(|f| f.name).collect();
        assert!(names.contains(&"hero_style"));
        assert!(names.contains(&"decorator"));
        assert!(names.contains(&"source"));
        assert!(names.contains(&"mascot_size"));
        assert!(!names.contains(&"slugs"), "home hero has no picked-by-slug source");
        let source = hero.fields.iter().find(|f| f.name == "source").unwrap();
        assert_eq!(source.options, vec!["spaces", "recent"]);
    }

    #[test]
    fn home_validate_rejects_bad_hero_source_and_mascot() {
        let bad_source = vec![serde_json::json!({"type":"hero","source":"picked"})];
        assert!(validate_sections(&bad_source).is_err(), "picked is not a home source");
        let bad_mascot = vec![serde_json::json!({"type":"hero","mascot_size":"huge"})];
        assert!(validate_sections(&bad_mascot).is_err());
        let ok = vec![serde_json::json!({"type":"hero","source":"recent","mascot_size":"xl","sidebar_bg":"solid"})];
        assert!(validate_sections(&ok).is_ok());
    }

    #[test]
    fn home_validate_rejects_out_of_range_hero_limit() {
        let zero = vec![serde_json::json!({"type":"hero","source":"spaces","limit":0})];
        assert!(validate_sections(&zero).is_err(), "limit 0 is below the 1..=100 bound");
        let over = vec![serde_json::json!({"type":"hero","source":"spaces","limit":101})];
        assert!(validate_sections(&over).is_err(), "limit 101 is above the 1..=100 bound");
        let ok = vec![serde_json::json!({"type":"hero","source":"spaces","limit":50})];
        assert!(validate_sections(&ok).is_ok(), "limit 50 is within the 1..=100 bound");
    }

    /// `preview_home` (the "server preview" button) writes straight to
    /// `_home-preview.html` in the PUBLIC output dir. It must enforce the same
    /// section cap as the write paths and the render-to-token endpoint before
    /// ever rendering. Regression — `preview_home` skipped `validate_sections`
    /// entirely, so an authenticated admin could drive an unbounded synchronous
    /// render with an arbitrarily long sections list. The cap is checked before
    /// the project loads, so this needs no scaffold.
    #[tokio::test]
    async fn preview_endpoint_rejects_too_many_sections() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sections: Vec<serde_json::Value> =
            (0..21).map(|_| serde_json::json!({ "type": "spaces" })).collect();
        let err = preview_home(
            State(state),
            theme_q(None),
            Json(UpdateSections { sections }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    /// Same missing guard, malformed `bg_color`: without `validate_sections`,
    /// a CSS-injection `bg_color` would reach the renderer and land in
    /// `_home-preview.html`, a PUBLIC file served to anyone who requests it.
    #[tokio::test]
    async fn preview_endpoint_rejects_malformed_bg_color() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sections = vec![serde_json::json!({
            "type": "spaces", "bg_color": "red;position:fixed"
        })];
        let err = preview_home(
            State(state),
            theme_q(None),
            Json(UpdateSections { sections }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    /// The server-side Portal preview renders the PRODUCTION home template
    /// ("home.html") — "exactly what visitors see". Regression for the preview
    /// rendering a non-existent "test-home.html" and 500ing instead.
    #[tokio::test]
    async fn preview_home_renders_the_production_home_template() {
        let tmp = TempDir::new().unwrap();
        // A full scaffold project: preview_home reloads themes + content from
        // project_dir, so the temp must carry both (plus the output dir it writes).
        crate::commands::init(tmp.path(), Some("Preview Test".into())).unwrap();
        std::fs::create_dir_all(tmp.path().join("public")).unwrap();
        let state = make_state(tmp.path()).await;

        let _ = preview_home(
            State(state.clone()),
            theme_q(None),
            Json(UpdateSections { sections: vec![serde_json::json!({ "type": "spaces" })] }),
        )
        .await
        .expect("server preview must render home.html, not a missing test-home.html");

        let html = std::fs::read_to_string(tmp.path().join("public").join("_home-preview.html"))
            .expect("preview wrote _home-preview.html");
        assert!(
            html.contains(r#"data-scope="homepage""#),
            "preview must be the production homepage render",
        );
    }

    /// `render_home` only ever renders `home.html` through the HOME theme's
    /// own engine — card data and the catalog read theme manifests directly
    /// from disk, not through the TemplateEngine. This endpoint used to load
    /// `graph.unique_themes()` (every space's theme, site-wide) strictly, so
    /// a completely unrelated space's broken or dangling theme 500'd the
    /// home preview even though `render_home` never touched it. Regression:
    /// a second space assigned to a theme with no directory on disk at all
    /// must not stop the home preview from rendering.
    #[tokio::test]
    async fn preview_home_survives_an_unrelated_dangling_theme() {
        let tmp = TempDir::new().unwrap();
        crate::commands::init(tmp.path(), Some("Preview Test".into())).unwrap();
        std::fs::create_dir_all(tmp.path().join("public")).unwrap();

        // A second space assigned to a theme that doesn't exist on disk at
        // all. Not the home theme, so render_home never touches it directly
        // — it was only ever reachable through the old unique_themes() scan.
        let broken_space = tmp.path().join("content").join("elsewhere");
        std::fs::create_dir_all(&broken_space).unwrap();
        std::fs::write(
            broken_space.join("_space.toml"),
            "name = \"Elsewhere\"\ntheme = \"ghost\"\n",
        )
        .unwrap();

        let state = make_state(tmp.path()).await;

        let _ = preview_home(
            State(state.clone()),
            theme_q(None),
            Json(UpdateSections { sections: vec![serde_json::json!({ "type": "spaces" })] }),
        )
        .await
        .expect("an unrelated space's dangling theme must not fail the home preview");

        let html = std::fs::read_to_string(tmp.path().join("public").join("_home-preview.html"))
            .expect("preview wrote _home-preview.html");
        assert!(
            html.contains(r#"data-scope="homepage""#),
            "preview must still be the production homepage render:\n{html}"
        );
    }

    #[test]
    fn validate_rejects_malformed_bg_color() {
        let bad = vec![serde_json::json!({"type":"spaces","bg_color":"red;position:fixed"})];
        assert!(validate_sections(&bad).is_err(), "CSS-injection bg_color must be rejected");
        let hex = vec![serde_json::json!({"type":"spaces","bg_color":"#1a2b3c"})];
        assert!(validate_sections(&hex).is_ok(), "a hex color is allowed");
        let named = vec![serde_json::json!({"type":"text","bg_color":"rebeccapurple"})];
        assert!(validate_sections(&named).is_ok(), "a CSS named color is allowed");
    }

    /// `home.html` interpolates `section.sticky_height` raw into an inline
    /// `style="min-height:{{ sticky_height }};"` — Tera's autoescape does not
    /// cover `; : ( )`, so an unconstrained value is a stored-CSS-injection
    /// vector on the public home page. Only a bare CSS length may pass.
    #[test]
    fn validate_rejects_malformed_sticky_height() {
        let bad = vec![serde_json::json!({
            "type": "spaces", "sticky": true,
            "sticky_height": "200vh;position:fixed;inset:0"
        })];
        assert!(validate_sections(&bad).is_err(), "CSS-injection sticky_height must be rejected");
        for good in ["200vh", "640px", "50%"] {
            let ok = vec![serde_json::json!({
                "type": "spaces", "sticky": true, "sticky_height": good
            })];
            assert!(validate_sections(&ok).is_ok(), "'{good}' must be accepted");
        }
    }

    /// `bg_image` is not currently populated from this JSON by the renderer
    /// (`sakka_content::render::pages` hardcodes it to `None`), but
    /// `home.html` already interpolates `section.bg_image` raw into
    /// `background-image:url('/media/{{ bg_image }}')` — the same
    /// raw-into-`style` sink `sticky_height` and `bg_color` reach. Validate it
    /// now, at the write boundary, so it can't ship unguarded the day it's
    /// wired up (mirrors the `background_image` guard in
    /// `sakka_content::content::space::validate_sections` for the identical
    /// pattern on space landing pages).
    #[test]
    fn validate_rejects_css_injection_in_bg_image() {
        let bad = vec![serde_json::json!({
            "type": "spaces",
            "bg_image": "x');position:fixed;inset:0;background:red;--x:url('"
        })];
        assert!(validate_sections(&bad).is_err(), "CSS-injection bg_image must be rejected");
        let ok = vec![serde_json::json!({"type":"spaces","bg_image":"cover.jpg"})];
        assert!(validate_sections(&ok).is_ok(), "a plain filename is allowed");
    }

    /// The render-to-token preview endpoint enforces the same section cap as the
    /// write paths: validate_sections runs before any rendering. Regression —
    /// the endpoint skipped validation, so an admin could drive an unbounded
    /// synchronous render with an arbitrarily long sections list. The cap is
    /// checked before the project loads, so this needs no scaffold.
    #[tokio::test]
    async fn render_endpoint_rejects_too_many_sections() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sections: Vec<serde_json::Value> =
            (0..21).map(|_| serde_json::json!({ "type": "spaces" })).collect();
        let err = render_home_endpoint(
            State(state),
            Json(RenderHome {
                sections,
                nav_links: vec![],
                header: serde_json::Value::Null,
                footer: serde_json::Value::Null,
                theme: String::new(),
                mode: "light".into(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    /// The field schema carries the editor's grouping contract: purpose groups,
    /// segmented-control hints, collapsible groups, and conditional visibility -
    /// and fields that opt into none of it serialize WITHOUT the new keys, so
    /// the payload stays what older clients expect.
    #[test]
    fn hero_field_schema_carries_groups_and_conditions() {
        let defs = section_type_defs();
        let hero = defs.iter().find(|d| d.name == "hero").unwrap();
        let json = serde_json::to_value(&hero.fields).unwrap();
        let fields = json.as_array().unwrap();
        let by_name = |n: &str| fields.iter().find(|f| f["name"] == n).unwrap();

        assert_eq!(by_name("hero_image")["group"], "Mascot");
        assert_eq!(by_name("hero_image")["collapsible"], true);
        assert_eq!(by_name("mascot_size")["control"], "segmented");
        assert_eq!(by_name("source")["group"], "Content");
        assert_eq!(by_name("top_bar")["group"], "Band");

        // Ungrouped fields serialize without any of the new keys.
        for key in ["group", "control", "hint", "show_when", "collapsible"] {
            assert!(
                by_name("hero_style").get(key).is_none(),
                "hero_style must not carry {key}"
            );
        }

        // Shared layout fields: Band group + the conditional scroll distance.
        let layout = serde_json::to_value(layout_fields()).unwrap();
        let sticky_h = layout
            .as_array().unwrap().iter()
            .find(|f| f["name"] == "sticky_height").unwrap();
        assert_eq!(sticky_h["group"], "Band");
        assert_eq!(sticky_h["show_when"]["field"], "sticky");
        assert_eq!(sticky_h["show_when"]["eq"], true);
    }

    // ── Posts section merge (recent_posts + featured_posts -> posts+source) ──

    /// The editor catalog exposes one "posts" type with a source toggle, not
    /// two separate legacy types — count/space only make sense while
    /// source="recent", slugs only while source="featured".
    #[test]
    fn posts_type_def_replaces_the_legacy_pair_with_a_source_toggle() {
        let defs = section_type_defs();
        assert!(defs.iter().any(|d| d.name == "posts"), "the merged posts type must be in the catalog");
        assert!(!defs.iter().any(|d| d.name == "recent_posts"), "recent_posts is no longer a distinct editor type");
        assert!(!defs.iter().any(|d| d.name == "featured_posts"), "featured_posts is no longer a distinct editor type");

        let posts = defs.iter().find(|d| d.name == "posts").unwrap();
        let names: Vec<&str> = posts.fields.iter().map(|f| f.name).collect();
        for expected in ["source", "layout", "title", "count", "space", "slugs"] {
            assert!(names.contains(&expected), "posts fields must include {expected}");
        }

        let by_name = |n: &str| posts.fields.iter().find(|f| f.name == n).unwrap();

        let source = by_name("source");
        assert_eq!(source.label, "Source");
        assert_eq!(source.field_type, "select");
        assert_eq!(source.default, Some(serde_json::json!("recent")));
        assert_eq!(source.options, vec!["recent", "featured"]);

        // count/space only apply while source="recent"; slugs only while source="featured".
        for recent_only in ["count", "space"] {
            let sw = by_name(recent_only).show_when.as_ref()
                .unwrap_or_else(|| panic!("{recent_only} needs show_when"));
            assert_eq!(sw.field, "source");
            assert_eq!(sw.eq, serde_json::json!("recent"));
        }
        let slugs_sw = by_name("slugs").show_when.as_ref().expect("slugs needs show_when");
        assert_eq!(slugs_sw.field, "source");
        assert_eq!(slugs_sw.eq, serde_json::json!("featured"));

        // title has no show_when: it's shared by both sources.
        assert!(by_name("title").show_when.is_none(), "title applies to both sources");
    }

    /// `recent_posts`/`featured_posts` are retired from the editor's type
    /// catalog but never retired as a stored/written shape — any existing
    /// homepage config and any raw API writer keeps validating forever.
    #[test]
    fn valid_types_accepts_posts_and_keeps_legacy_names_valid_forever() {
        for t in ["posts", "recent_posts", "featured_posts"] {
            let sections = vec![serde_json::json!({"type": t})];
            assert!(validate_sections(&sections).is_ok(), "'{t}' must remain a valid section type");
        }
    }

    /// `posts.source` is validated at the write boundary the same way hero's
    /// own `source` field already is (`str_enum` above) — an invalid value
    /// is rejected with a 400 instead of only being caught by the render-side
    /// clamp (`resolve_home_sections` in `sakka-content`, which still clamps
    /// defensively regardless: belt and braces). The legacy `recent_posts`/
    /// `featured_posts` names never carry an explicit `source` in normal use
    /// — it's implied by the type name — so a stray `source` key on one of
    /// them is never validated; `resolve_home_sections` only reads `source`
    /// for the `"posts"` type, so it would be inert there anyway.
    #[test]
    fn home_validate_rejects_bad_posts_source_but_leaves_legacy_names_unvalidated() {
        let bad = vec![serde_json::json!({"type":"posts","source":"bogus"})];
        assert!(validate_sections(&bad).is_err(), "an invalid posts source must be rejected");

        let recent = vec![serde_json::json!({"type":"posts","source":"recent"})];
        assert!(validate_sections(&recent).is_ok(), "source:\"recent\" is valid");
        let featured = vec![serde_json::json!({"type":"posts","source":"featured","slugs":[]})];
        assert!(validate_sections(&featured).is_ok(), "source:\"featured\" is valid");

        let legacy_recent = vec![serde_json::json!({"type":"recent_posts","source":"bogus"})];
        assert!(validate_sections(&legacy_recent).is_ok(), "recent_posts never validates a source field");
        let legacy_featured = vec![serde_json::json!({"type":"featured_posts","source":"bogus"})];
        assert!(validate_sections(&legacy_featured).is_ok(), "featured_posts never validates a source field");
    }

    #[test]
    fn normalize_legacy_posts_converts_both_legacy_shapes_and_carries_fields() {
        let input = vec![
            serde_json::json!({"type":"recent_posts","count":3,"space":"blog","layout":"list","bg_color":"#fff"}),
            serde_json::json!({"type":"featured_posts","title":"Staff Picks","slugs":["a/b/c"],"layout":"masonry"}),
        ];
        let out = normalize_legacy_posts(input);

        assert_eq!(out[0]["type"], "posts");
        assert_eq!(out[0]["source"], "recent");
        assert_eq!(out[0]["count"], 3, "recent_posts fields carry through");
        assert_eq!(out[0]["space"], "blog");
        assert_eq!(out[0]["layout"], "list");
        assert_eq!(out[0]["bg_color"], "#fff");

        assert_eq!(out[1]["type"], "posts");
        assert_eq!(out[1]["source"], "featured");
        assert_eq!(out[1]["title"], "Staff Picks", "featured_posts fields carry through");
        assert_eq!(out[1]["slugs"][0], "a/b/c");
        assert_eq!(out[1]["layout"], "masonry");
    }

    #[test]
    fn normalize_legacy_posts_passes_through_stored_posts_and_other_types_unchanged() {
        let input = vec![
            serde_json::json!({"type":"posts","source":"featured","slugs":["x/y/z"]}),
            serde_json::json!({"type":"spaces","card_style":"chapter"}),
            serde_json::json!({"type":"hero","source":"spaces"}),
        ];
        let out = normalize_legacy_posts(input.clone());
        assert_eq!(out, input, "a stored \"posts\" section, and unrelated types, must pass through byte-identical");
    }

    /// End-to-end: a homepage saved before this feature (legacy-typed
    /// sections stored) reads back through the editor's GET endpoint as the
    /// merged shape. Stored data itself is untouched — this is a response-only
    /// transform (the editor writes the new shape back on its own save).
    #[tokio::test]
    async fn get_home_sections_normalizes_legacy_stored_sections() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let _ = update_home_sections(
            State(state.clone()), theme_q(None),
            Json(UpdateSections { sections: vec![
                serde_json::json!({"type":"recent_posts","count":3,"space":"blog","layout":"list"}),
                serde_json::json!({"type":"featured_posts","title":"Staff Picks","slugs":["a/b/c"]}),
            ] }),
        ).await.expect("seeding legacy sections must succeed: recent_posts/featured_posts stay valid");

        let Json(resp) = get_home_sections(State(state.clone()), theme_q(None)).await.unwrap();
        assert_eq!(resp.sections[0]["type"], "posts");
        assert_eq!(resp.sections[0]["source"], "recent");
        assert_eq!(resp.sections[0]["count"], 3);
        assert_eq!(resp.sections[0]["space"], "blog");
        assert_eq!(resp.sections[1]["type"], "posts");
        assert_eq!(resp.sections[1]["source"], "featured");
        assert_eq!(resp.sections[1]["title"], "Staff Picks");

        // The stored row itself was never rewritten by the GET. (Keys
        // serialize alphabetically — serde_json::Value's map is a BTreeMap
        // in this workspace, not insertion-ordered.)
        assert_eq!(
            sakka_db::settings::home_sections(&state.pool).await,
            r#"[{"count":3,"layout":"list","space":"blog","type":"recent_posts"},{"slugs":["a/b/c"],"title":"Staff Picks","type":"featured_posts"}]"#,
        );
    }

    /// Same normalization, through `GET /api/portal/config` — the two GET
    /// endpoints must agree on shape since both read the same stored row.
    #[tokio::test]
    async fn get_portal_config_normalizes_legacy_stored_sections() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let _ = update_home_sections(
            State(state.clone()), theme_q(None),
            Json(UpdateSections { sections: vec![serde_json::json!({"type":"recent_posts"})] }),
        ).await.unwrap();

        let Json(cfg) = get_portal_config(State(state), theme_q(None)).await.unwrap();
        assert_eq!(cfg.sections[0]["type"], "posts");
        assert_eq!(cfg.sections[0]["source"], "recent");
    }
}
