use std::sync::Arc;

use axum::extract::State;
use axum::{Extension, Json, http::HeaderMap};
use serde::{Deserialize, Serialize};

use super::ApiError;
use super::auth::AuthUser;
use super::components::ThemeQuery;
use super::pages_handler::editor::preview::context as preview_context;
use super::responses::OkResponse;
use crate::serve::AppState;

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
        FieldDef {
            name: "bg_color",
            label: "Background Color",
            field_type: "text",
            default: None,
            group: Some("Band"),
            ..Default::default()
        },
        FieldDef {
            name: "full_bleed",
            label: "Full-width band",
            field_type: "boolean",
            default: Some(serde_json::json!(false)),
            group: Some("Band"),
            hint: Some("The section spans the whole viewport instead of the content column."),
            ..Default::default()
        },
        FieldDef {
            name: "sticky",
            label: "Pin while scrolling",
            field_type: "boolean",
            default: Some(serde_json::json!(false)),
            group: Some("Band"),
            hint: Some("The section stays put while the page scrolls past it."),
            ..Default::default()
        },
        FieldDef {
            name: "sticky_height",
            label: "Scroll distance",
            field_type: "text",
            default: Some(serde_json::json!("200vh")),
            group: Some("Band"),
            show_when: Some(ShowWhen {
                field: "sticky",
                eq: serde_json::json!(true),
            }),
            ..Default::default()
        },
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
                FieldDef {
                    name: "hero_style",
                    label: "Hero style",
                    field_type: "hero_style",
                    default: Some(serde_json::json!("focus")),
                    ..Default::default()
                },
                FieldDef {
                    name: "decorator",
                    label: "Decorator",
                    field_type: "hero_decorator",
                    default: Some(serde_json::json!("rune")),
                    ..Default::default()
                },
                FieldDef {
                    name: "source",
                    label: "What the hero features",
                    field_type: "select",
                    default: Some(serde_json::json!("spaces")),
                    options: vec!["spaces", "recent"],
                    group: Some("Content"),
                    ..Default::default()
                },
                FieldDef {
                    name: "limit",
                    label: "Items shown",
                    field_type: "number",
                    default: Some(serde_json::json!(5)),
                    group: Some("Content"),
                    ..Default::default()
                },
                FieldDef {
                    name: "top_bar",
                    label: "Site nav rides inside the band",
                    field_type: "boolean",
                    default: Some(serde_json::json!(false)),
                    group: Some("Band"),
                    ..Default::default()
                },
                FieldDef {
                    name: "sidebar_bg",
                    label: "Sidebar backdrop",
                    field_type: "select",
                    default: Some(serde_json::json!("transparent")),
                    options: vec!["transparent", "solid"],
                    group: Some("Band"),
                    control: Some("segmented"),
                    ..Default::default()
                },
                FieldDef {
                    name: "hero_image",
                    label: "Image",
                    field_type: "image",
                    default: None,
                    group: Some("Mascot"),
                    collapsible: true,
                    hint: Some("A character or emblem pinned to the hero band."),
                    ..Default::default()
                },
                FieldDef {
                    name: "mascot_size",
                    label: "Size",
                    field_type: "select",
                    default: Some(serde_json::json!("lg")),
                    options: vec!["sm", "md", "lg", "xl"],
                    group: Some("Mascot"),
                    collapsible: true,
                    control: Some("segmented"),
                    ..Default::default()
                },
                FieldDef {
                    name: "mascot_layer",
                    label: "Layer",
                    field_type: "select",
                    default: Some(serde_json::json!("behind")),
                    options: vec!["behind", "front"],
                    group: Some("Mascot"),
                    collapsible: true,
                    control: Some("segmented"),
                    hint: Some(
                        "Behind: peeks out from under the hero content. In front: overlaps it.",
                    ),
                    ..Default::default()
                },
                FieldDef {
                    name: "mascot_anchor",
                    label: "Anchor",
                    field_type: "select",
                    default: Some(serde_json::json!("bottom-right")),
                    options: vec!["bottom-right", "bottom-left", "right", "bottom-center"],
                    group: Some("Mascot"),
                    collapsible: true,
                    control: Some("segmented"),
                    ..Default::default()
                },
                FieldDef {
                    name: "mascot_flip",
                    label: "Mirror horizontally",
                    field_type: "boolean",
                    default: Some(serde_json::json!(false)),
                    group: Some("Mascot"),
                    collapsible: true,
                    ..Default::default()
                },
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
                FieldDef {
                    name: "source",
                    label: "Source",
                    field_type: "select",
                    default: Some(serde_json::json!("recent")),
                    options: vec!["recent", "featured"],
                    ..Default::default()
                },
                FieldDef {
                    name: "layout",
                    label: "Layout",
                    field_type: "preset",
                    default: Some(serde_json::json!("cards")),
                    options: vec![],
                    ..Default::default()
                },
                FieldDef {
                    name: "title",
                    label: "Section title",
                    field_type: "text",
                    default: None,
                    options: vec![],
                    ..Default::default()
                },
                FieldDef {
                    name: "count",
                    label: "Number of posts",
                    field_type: "number",
                    default: Some(serde_json::json!(6)),
                    options: vec![],
                    show_when: Some(ShowWhen {
                        field: "source",
                        eq: serde_json::json!("recent"),
                    }),
                    ..Default::default()
                },
                FieldDef {
                    name: "space",
                    label: "Filter by space (slug)",
                    field_type: "text",
                    default: None,
                    options: vec![],
                    show_when: Some(ShowWhen {
                        field: "source",
                        eq: serde_json::json!("recent"),
                    }),
                    ..Default::default()
                },
                FieldDef {
                    name: "slugs",
                    label: "Post slugs (space/category/post)",
                    field_type: "slugs",
                    default: Some(serde_json::json!([])),
                    options: vec![],
                    show_when: Some(ShowWhen {
                        field: "source",
                        eq: serde_json::json!("featured"),
                    }),
                    ..Default::default()
                },
            ],
        },
        SectionTypeDef {
            name: "spaces",
            label: "Spaces",
            fields: vec![
                FieldDef {
                    name: "layout",
                    label: "Layout",
                    field_type: "preset",
                    default: Some(serde_json::json!("cards")),
                    options: vec![],
                    ..Default::default()
                },
                FieldDef {
                    name: "count",
                    label: "Max spaces to show",
                    field_type: "number",
                    default: Some(serde_json::json!(6)),
                    options: vec![],
                    ..Default::default()
                },
                FieldDef {
                    name: "card_style",
                    label: "Card style",
                    field_type: "card_style",
                    default: Some(serde_json::json!("standard")),
                    options: vec![],
                    ..Default::default()
                },
            ],
        },
        SectionTypeDef {
            name: "text",
            label: "Text Block",
            fields: vec![
                FieldDef {
                    name: "title",
                    label: "Heading",
                    field_type: "text",
                    default: None,
                    options: vec![],
                    ..Default::default()
                },
                FieldDef {
                    name: "body",
                    label: "Content (HTML)",
                    field_type: "textarea",
                    default: None,
                    options: vec![],
                    ..Default::default()
                },
            ],
        },
    ]
}

// "recent_posts"/"featured_posts" stay valid forever: existing stored
// sections and any raw API writer keep working (aliased into "posts" only
// in the editor's GET response — see `normalize_legacy_posts`).
const VALID_TYPES: &[&str] = &[
    "hero",
    "posts",
    "recent_posts",
    "featured_posts",
    "spaces",
    "text",
];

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
            if let Some(source) = legacy_source
                && let Some(obj) = sec.as_object_mut()
            {
                obj.insert("type".to_string(), serde_json::json!("posts"));
                obj.insert("source".to_string(), serde_json::json!(source));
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

/// The name a person sees for a section field, for use in error messages.
fn field_label(key: &str) -> String {
    match key {
        "sidebar_bg" => "sidebar background".to_string(),
        other => other.replace('_', " "),
    }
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
        let sec_type = sec.get("type").and_then(|v| v.as_str()).ok_or_else(|| {
            ApiError::bad_request(format!("Section {} is missing 'type' field", i))
        })?;
        if !VALID_TYPES.contains(&sec_type) {
            return Err(ApiError::bad_request(format!(
                "Unknown section type '{}' at index {}",
                sec_type, i
            )));
        }
        if let Some(bg) = sec.get("bg_color").and_then(|v| v.as_str()) {
            let ok = bg.is_empty()
                || (bg.starts_with('#')
                    && bg.len() >= 4
                    && bg.len() <= 9
                    && bg[1..].chars().all(|c| c.is_ascii_hexdigit()))
                || bg.chars().all(|c| c.is_ascii_alphabetic());
            if !ok {
                return Err(ApiError::bad_request(format!(
                    "Section {i}: background color must be a hex color or a CSS color name"
                )));
            }
        }
        if let Some(sh) = sec.get("sticky_height").and_then(|v| v.as_str())
            && !sh.is_empty()
            && !is_valid_css_length(sh)
        {
            return Err(ApiError::bad_request(format!(
                "Section {i}: sticky height must be a CSS length like '200vh', '640px', or '50%'"
            )));
        }
        // `bg_image` is not currently populated from this JSON by the renderer
        // (sakka_content::render::pages hardcodes it to None), but home.html's
        // template already interpolates `section.bg_image` raw into
        // `background-image:url('/media/{{ section.bg_image }}')` — the same
        // raw-into-style sink as bg_color/sticky_height. Validate it now, at
        // the write boundary, so it can't ship unguarded the day it's wired up.
        if let Some(bg_image) = sec.get("bg_image").and_then(|v| v.as_str())
            && bg_image.contains([';', ':', '\'', '"', '(', ')'])
        {
            return Err(ApiError::bad_request(format!(
                "Section {i}: background image must not contain ';', ':', quotes, or parentheses"
            )));
        }
        if sec_type == "hero" {
            let str_enum = |key: &str, allowed: &[&str]| -> Result<(), ApiError> {
                match sec.get(key).and_then(|v| v.as_str()) {
                    Some(v) if !allowed.contains(&v) => Err(ApiError::bad_request(format!(
                        "Section {i}: {} must be one of {}",
                        field_label(key),
                        allowed.join(", ")
                    ))),
                    _ => Ok(()),
                }
            };
            str_enum("source", &["spaces", "recent"])?;
            str_enum("mascot_size", &["sm", "md", "lg", "xl"])?;
            str_enum("mascot_layer", &["behind", "front"])?;
            str_enum(
                "mascot_anchor",
                &["bottom-right", "bottom-left", "right", "bottom-center"],
            )?;
            str_enum("sidebar_bg", &["transparent", "solid"])?;
            if let Some(limit) = sec.get("limit") {
                let n = limit.as_i64().ok_or_else(|| {
                    ApiError::bad_request(format!("Section {i}: limit must be an integer"))
                })?;
                if !(1..=100).contains(&n) {
                    return Err(ApiError::bad_request(format!(
                        "Section {i}: limit must be between 1 and 100"
                    )));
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
                    Some(v) if !allowed.contains(&v) => Err(ApiError::bad_request(format!(
                        "Section {i}: {} must be one of {}",
                        field_label(key),
                        allowed.join(", ")
                    ))),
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
    Extension(actor): Extension<AuthUser>,
    headers: HeaderMap,
    axum::extract::Query(_query): axum::extract::Query<ThemeQuery>,
    Json(body): Json<UpdateSections>,
) -> Result<Json<OkResponse>, ApiError> {
    validate_sections(&body.sections)?;

    let json = serde_json::to_string(&body.sections)
        .map_err(|e| ApiError::bad_request(format!("Invalid JSON: {}", e)))?;
    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, true)
            .await?;
    writer.set(sakka_db::settings::HOME_SECTIONS, &json).await?;
    writer.commit().await?;

    state.build_queue.build_background();

    Ok(Json(OkResponse { ok: true }))
}

/// `POST /api/home-sections/preview?theme=<slug>` — render homepage from sections JSON.
/// Store the production home render under a short-lived preview token.
pub async fn preview_home(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    axum::extract::Query(_query): axum::extract::Query<ThemeQuery>,
    Json(body): Json<UpdateSections>,
) -> Result<Json<RenderTokenResponse>, ApiError> {
    // Same guard as the write paths and the render-to-token endpoint: cap the
    // section count and reject bad types/bg_color before ever rendering, so
    // this authenticated "server preview" button can't be driven into an
    // unbounded synchronous render, and unvalidated CSS can't reach
    // the rendered preview.
    validate_sections(&body.sections)?;
    let (user, sources) = super::mutation::read_for_request(&state, user, &headers).await?;
    super::operator_access::require(&state.pool, &user).await?;

    let sections_json = serde_json::to_string(&body.sections)
        .map_err(|e| ApiError::bad_request(format!("Invalid JSON: {}", e)))?;

    let project_dir = state.project_dir.clone();
    // Space names, kinds and visibility live in the database, as for the build.
    let preloaded = preview_context::preload(&state).await?;

    let html = tokio::task::spawn_blocking(move || {
        let _sources = sources;
        use sakka_content::config::SiteConfig;
        use sakka_content::content::graph::ContentGraph;
        use sakka_content::render::pages;
        use sakka_content::render::templates::TemplateEngine;

        let config = SiteConfig::load(&project_dir)?;
        let themes_dir = project_dir.join("themes");

        // Reuse the cached graph while content, config and space metadata are
        // unchanged: this "server preview" fires on demand, but the
        // per-keystroke render endpoint below shares the same cache, so neither
        // re-walks + re-parses every `.typ` across all spaces on each call.
        let graph = ContentGraph::load_cached(&project_dir, config, false, Some(&preloaded))?;
        // The home render only ever renders `home.html` (+ its inherited base)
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

        pages::render_home_sections_preview(&templates, &graph, &themes_dir, &sections_json)
    })
    .await
    .map_err(|e| ApiError::internal(format!("Preview task failed: {}", e)))?
    .map_err(|e| ApiError::internal(format!("Preview render failed: {}", e)))?;

    let token = crate::api::preview_handler::store_preview_html(&state, html).await;
    Ok(Json(RenderTokenResponse { token }))
}

// ── Render-to-token endpoint ───────────────────────────────────────────────

#[derive(Deserialize)]
pub struct RenderHome {
    pub sections: Vec<serde_json::Value>,
    #[serde(default)]
    pub nav_links: Vec<serde_json::Value>,
    #[serde(default)]
    pub header: serde_json::Value,
    #[serde(default)]
    pub footer: serde_json::Value,
    #[serde(default)]
    #[allow(
        dead_code,
        reason = "accepted in the request body but not used for rendering"
    )]
    pub theme: String,
    #[serde(default = "default_mode")]
    pub mode: String,
}

fn default_mode() -> String {
    "light".into()
}

/// Short-lived preview token for a rendered homepage.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct RenderTokenResponse {
    pub token: String,
}

/// `POST /api/home-sections/render` — render the home 1:1 from unsaved config,
/// store under a preview token, return `{ token }`.
pub async fn render_home_endpoint(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<RenderHome>,
) -> Result<Json<RenderTokenResponse>, ApiError> {
    use sakka_content::render::pages::PreviewChrome;

    // Same guard as the write paths: cap the section count and reject bad types
    // before rendering, so this per-edit endpoint can't be driven into an
    // unbounded synchronous render with an arbitrarily long sections list.
    validate_sections(&body.sections)?;
    let (user, sources) = super::mutation::read_for_request(&state, user, &headers).await?;
    super::operator_access::require(&state.pool, &user).await?;

    let sections_json = serde_json::to_string(&body.sections)
        .map_err(|e| ApiError::bad_request(format!("Invalid JSON: {e}")))?;
    let header = &body.header;
    let chrome = PreviewChrome {
        nav_links: serde_json::from_value(serde_json::Value::Array(body.nav_links.clone()))
            .unwrap_or_default(),
        footer_text: body
            .footer
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        logo_url: header
            .get("logo_url")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        logo_position: header
            .get("logo_position")
            .and_then(|v| v.as_str())
            .unwrap_or("left")
            .to_string(),
        logo_size: header
            .get("logo_size")
            .and_then(|v| v.as_str())
            .unwrap_or("medium")
            .to_string(),
        show_title: header
            .get("show_title")
            .map(|v| v.as_str() != Some("false"))
            .unwrap_or(true),
    };
    let mode = if body.mode == "dark" { "dark" } else { "light" }.to_string();
    let project_dir = state.project_dir.clone();
    // Space names, kinds and visibility live in the database, as for the build.
    let preloaded = preview_context::preload(&state).await?;

    let html = tokio::task::spawn_blocking(move || {
        let _sources = sources;
        use sakka_content::config::SiteConfig;
        use sakka_content::content::graph::ContentGraph;
        use sakka_content::render::pages;
        use sakka_content::render::templates::TemplateEngine;

        let config = SiteConfig::load(&project_dir)?;
        let themes_dir = project_dir.join("themes");
        // This endpoint fires on every debounced editor keystroke. Reuse the
        // cached graph while content, config and space metadata are unchanged
        // so a preview render is no longer O(posts) disk reads + frontmatter
        // parses per keystroke — it mirrors the cached TemplateEngine used
        // just below.
        let graph = ContentGraph::load_cached(&project_dir, config, false, Some(&preloaded))?;
        // The home render only touches one theme (home.html + its inherited
        // base); card data and the catalog read manifests directly, not the
        // engine. Use the cached engine so per-keystroke previews reuse the
        // parsed templates while they're unchanged — the gallery-preview
        // endpoints use load_cached for the same reason.
        let theme = graph.config().home_theme().to_string();
        let templates = TemplateEngine::load_cached(&themes_dir, &theme)?;
        pages::render_home_preview(
            &templates,
            &graph,
            &themes_dir,
            &sections_json,
            &chrome,
            &mode,
        )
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

    let nav_links: Vec<serde_json::Value> = s::get(&state.pool, s::NAV_LINKS)
        .await?
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default();

    let header = PortalHeader {
        logo_url: kv(s::get(&state.pool, s::HEADER_LOGO_URL).await?),
        logo_position: s::get(&state.pool, s::HEADER_LOGO_POSITION)
            .await?
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "left".into()),
        logo_size: s::get(&state.pool, s::HEADER_LOGO_SIZE)
            .await?
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "medium".into()),
        show_title: s::get(&state.pool, s::HEADER_SHOW_TITLE)
            .await?
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "true".into()),
    };

    let footer = PortalFooter {
        text: kv(s::get(&state.pool, s::SITE_FOOTER_TEXT).await?),
    };

    Ok(Json(PortalConfig {
        sections,
        nav_links,
        header,
        footer,
    }))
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
    Extension(actor): Extension<AuthUser>,
    headers: HeaderMap,
    axum::extract::Query(_query): axum::extract::Query<ThemeQuery>,
    Json(body): Json<UpdatePortalConfig>,
) -> Result<Json<OkResponse>, ApiError> {
    use sakka_db::settings as s;
    let mut entries: Vec<(&'static str, String)> = Vec::new();

    if let Some(sections) = body.sections {
        validate_sections(&sections)?;
        let json = serde_json::to_string(&sections)?;
        entries.push((s::HOME_SECTIONS, json));
    }

    if let Some(nav) = body.nav_links {
        if !nav.is_array() {
            return Err(ApiError::bad_request("nav_links must be an array"));
        }
        entries.push((s::NAV_LINKS, nav.to_string()));
    }

    if let Some(header) = body.header {
        if let Some(url) = header.get("logo_url").and_then(|v| v.as_str()) {
            entries.push((s::HEADER_LOGO_URL, url.to_string()));
        }
        if let Some(pos) = header.get("logo_position").and_then(|v| v.as_str())
            && matches!(pos, "left" | "right" | "")
        {
            entries.push((s::HEADER_LOGO_POSITION, pos.to_string()));
        }
        if let Some(size) = header.get("logo_size").and_then(|v| v.as_str())
            && matches!(size, "small" | "medium" | "large" | "")
        {
            entries.push((s::HEADER_LOGO_SIZE, size.to_string()));
        }
        if let Some(st) = header.get("show_title").and_then(|v| v.as_str())
            && matches!(st, "true" | "false")
        {
            entries.push((s::HEADER_SHOW_TITLE, st.to_string()));
        }
    }

    if let Some(footer) = body.footer
        && let Some(text) = footer.get("text").and_then(|v| v.as_str())
    {
        entries.push((s::SITE_FOOTER_TEXT, text.to_string()));
    }

    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, false)
            .await?;
    let borrowed: Vec<_> = entries
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    writer.set_batch(&borrowed).await?;
    writer.commit().await?;

    state.build_queue.build_background();

    Ok(Json(OkResponse { ok: true }))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod inflight_tests;
