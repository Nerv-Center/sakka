pub(crate) mod appearance;
pub mod fonts;
pub(crate) mod structure;
pub mod tokens;
mod transfer;

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::response::{Html, IntoResponse, Response};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::api::responses::{DeletedName, OkResponse};
use crate::commands::copy_dir_recursive;
use sakka_content::config::SiteConfig;
use crate::serve::AppState;

use super::{validate_style_key, validate_slug, ApiError};

// Re-export font items so existing `crate::api::themes::X` paths keep working.
pub use fonts::{font_meta_from_filename, list_fonts, upload_font, delete_font};
// Per-scope token customization handlers.
pub use tokens::{get_manifest, get_overrides, get_tokens, put_tokens, scope_tokens_css};
// Per-scope structural-variant customization handlers.
pub use structure::{get_structure, put_structure};
// Per-scope appearance (background + decoration) handlers.
pub use appearance::{get_background, put_background, get_decoration, put_decoration};
// Theme export / import (download a theme as a zip, install one from a zip).
pub use transfer::{export, import};

#[derive(Serialize, schemars::JsonSchema)]
pub struct CardStyleInfo {
    /// The catalog key — what a section's `card_style` stores and the
    /// `space-card--<key>` CSS hook. The picker lists exactly these keys.
    key: String,
    /// Whether this style renders the space's visual body (a `visual` slot) or
    /// is text-only (e.g. `minimal`). Drives the preview tile's content.
    has_body: bool,
}

/// `GET /api/themes/{name}/card-styles` — the named card styles a theme's
/// `[cards.*]` catalog offers. The single source of truth for the CMS style
/// picker: a theme that ships a new style is offered automatically, with no
/// hardcoded list. An unknown theme yields an empty list (no error).
pub async fn get_card_styles(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Json<Vec<CardStyleInfo>> {
    let themes_dir = state.project_dir.join("themes");
    let styles = sakka_content::render::pages::theme_card_styles(&themes_dir, &name)
        .into_iter()
        .map(|(key, has_body)| CardStyleInfo { key, has_body })
        .collect();
    Json(styles)
}

/// `GET /api/themes/{name}/card-styles/{style}/preview` — a self-contained HTML
/// page rendering one sample card in `style`, for the picker's live tiles. The
/// admin app loads it same-origin in an iframe; a restrictive CSP keeps it inert
/// (no scripts — only the theme's own styles/fonts and the inline cover).
pub async fn card_style_preview(
    State(state): State<Arc<AppState>>,
    Path((name, style)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    validate_slug(&name)?;
    let themes_dir = state.project_dir.join("themes");
    let html = sakka_content::render::pages::render_card_style_preview(&themes_dir, &name, &style)
        .map_err(|e| ApiError::not_found(format!("card style preview unavailable: {e}")))?;
    Ok(inert_preview_response(html, true))
}

#[derive(Serialize)]
pub struct HomeSpacesPreview {
    /// The `<section class="home-spaces">` fragment from the real partial.
    html: String,
}

/// `GET /api/themes/{name}/home-spaces-preview` — the homepage's spaces section
/// rendered from the real `home_spaces.html` partial against sample spaces, as an
/// HTML fragment. The CMS theme editor splices this into its live preview so the
/// space cards are byte-identical to production — there is no hand-written fixture
/// left to drift. An unknown theme yields a 404 (the preview falls back to its
/// static markup), never a broken preview.
pub async fn home_spaces_preview(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<Json<HomeSpacesPreview>, ApiError> {
    validate_slug(&name)?;
    let themes_dir = state.project_dir.join("themes");
    let html = sakka_content::render::pages::render_home_spaces_preview(&themes_dir, &name)
        .map_err(|e| ApiError::not_found(format!("home-spaces preview unavailable: {e}")))?;
    Ok(Json(HomeSpacesPreview { html }))
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct CardPayload {
    /// The card's structure (the `[cards.<key>]` CardSpec).
    spec: sakka_content::render::manifest::CardSpec,
    /// The card's CSS block (`.space-card--<key>` rules), or "" if none.
    css: String,
}

/// `GET /api/themes/{name}/cards/{key}` — a card style's structure + CSS, for the
/// editor. 404 if the theme's catalog has no such style.
pub async fn get_card(
    State(state): State<Arc<AppState>>,
    Path((name, key)): Path<(String, String)>,
) -> Result<Json<CardPayload>, ApiError> {
    validate_slug(&name)?;
    validate_style_key(&key)?;
    let themes_dir = state.project_dir.join("themes");
    let spec = sakka_content::render::pages::theme_card_spec(&themes_dir, &name, &key)
        .ok_or_else(|| ApiError::not_found(format!("no card style '{key}'")))?;
    let css = sakka_content::render::pages::read_card_css(&themes_dir, &name, &key);
    Ok(Json(CardPayload { spec, css }))
}

#[derive(Deserialize)]
pub struct CardWrite {
    spec: sakka_content::render::manifest::CardSpec,
    css: String,
}

/// A style-catalog write's result: confirmation plus the key written — shared
/// by the card and section style PUTs below.
#[derive(Serialize, schemars::JsonSchema)]
pub struct OkKeyResponse {
    pub ok: bool,
    pub key: String,
}

/// `PUT /api/themes/{name}/cards/{key}` — upsert a CMS-managed card style's
/// structure (`[cards.<key>]`) + CSS (`.space-card--<key>`) as marker blocks.
pub async fn put_card(
    State(state): State<Arc<AppState>>,
    Path((name, key)): Path<(String, String)>,
    Json(body): Json<CardWrite>,
) -> Result<Json<OkKeyResponse>, ApiError> {
    validate_slug(&name)?;
    validate_style_key(&key)?;
    if name == sakka_db::theme_assignments::BUILTIN_THEME {
        return Err(ApiError::forbidden("The built-in theme is read-only"));
    }
    use sakka_content::render::card_blocks;

    if sakka_content::render::card_blocks::has_card_marker(&body.css) {
        return Err(ApiError::bad_request(
            "card CSS must not contain editor markers (lines with 'sakka-card:')",
        ));
    }

    let toml_body = card_blocks::card_spec_to_toml(&key, &body.spec)
        .map_err(|e| ApiError::bad_request(format!("invalid card spec: {e}")))?;

    // Ensure static/ exists before resolving its child path (resolve_theme_file
    // canonicalizes the parent directory and fails if it is absent).
    let static_dir = state.project_dir.join("themes").join(&name).join("static");
    std::fs::create_dir_all(&static_dir)?;

    let toml_path = resolve_theme_file(&state.project_dir, &name, "theme.toml")?;
    let css_path = resolve_theme_file(&state.project_dir, &name, "static/style.css")?;
    let toml_src = std::fs::read_to_string(&toml_path).unwrap_or_default();
    let css_src = std::fs::read_to_string(&css_path).unwrap_or_default();

    let toml_out = card_blocks::upsert_block(
        &toml_src,
        &format!("# >>> sakka-card:{key}"),
        &format!("# <<< sakka-card:{key}"),
        &toml_body,
    );
    let css_out = card_blocks::upsert_block(
        &css_src,
        &format!("/* >>> sakka-card:{key} */"),
        &format!("/* <<< sakka-card:{key} */"),
        body.css.trim(),
    );
    // Write each file atomically (temp + rename) so a crash or ENOSPC mid-write
    // can't leave a half-written style.css — it carries EVERY card's rules, not
    // just this one, so a torn write would corrupt them all. CSS first: if the
    // TOML write then fails, the orphan CSS block is unreferenced (inert) rather
    // than a broken reference.
    atomic_write(&css_path, &css_out)?;
    atomic_write(&toml_path, &toml_out)?;

    state.commit_queue.commit(format!("Update theme {name}: card style {key}")).await;

    Ok(Json(OkKeyResponse { ok: true, key }))
}

/// Write `content` to `path` atomically: stage it in a uniquely-named sibling
/// temp file, flush to disk, then rename over the target. A same-filesystem
/// rename is atomic, so a reader (or a crash) never sees a truncated file — only
/// the old or the new content. The temp name carries the pid + a per-call
/// counter so concurrent writers (two cards, or admin-races-admin) can't collide.
fn atomic_write(path: &std::path::Path, content: &str) -> std::io::Result<()> {
    use std::io::Write;
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".tmp.{}.{}", std::process::id(), n));
    let tmp = std::path::PathBuf::from(tmp);
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()?;
    }
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            std::fs::remove_file(&tmp).ok();
            Err(e)
        }
    }
}

/// `DELETE /api/themes/{name}/cards/{key}` — remove a CMS-managed card style's
/// blocks from both files. No-op on a key that has no marker blocks.
pub async fn delete_card(
    State(state): State<Arc<AppState>>,
    Path((name, key)): Path<(String, String)>,
) -> Result<Json<OkResponse>, ApiError> {
    validate_slug(&name)?;
    validate_style_key(&key)?;
    if name == sakka_db::theme_assignments::BUILTIN_THEME {
        return Err(ApiError::forbidden("The built-in theme is read-only"));
    }
    use sakka_content::render::card_blocks::remove_block;
    let toml_path = resolve_theme_file(&state.project_dir, &name, "theme.toml")?;
    let css_path = resolve_theme_file(&state.project_dir, &name, "static/style.css")?;
    // Unreference from catalog first (inert orphan CSS beats a broken referenced
    // block), and write each file atomically so a torn write can't corrupt it.
    if let Ok(s) = std::fs::read_to_string(&toml_path) {
        let out = remove_block(
            &s,
            &format!("# >>> sakka-card:{key}"),
            &format!("# <<< sakka-card:{key}"),
        );
        atomic_write(&toml_path, &out)?;
    }
    if let Ok(s) = std::fs::read_to_string(&css_path) {
        let out = remove_block(
            &s,
            &format!("/* >>> sakka-card:{key} */"),
            &format!("/* <<< sakka-card:{key} */"),
        );
        atomic_write(&css_path, &out)?;
    }
    state.commit_queue.commit(format!("Update theme {name}: remove card style {key}")).await;

    Ok(Json(OkResponse { ok: true }))
}

#[derive(Deserialize)]
pub struct CardPreviewRequest {
    /// The live card-style key — what the rendered card root becomes
    /// (`space-card--<key>`) and what the CSS targets.
    key: String,
    /// The in-progress card structure. `CardSpec` deserialization enforces the
    /// region/source/effect allowlists, so the preview can never surface a field
    /// outside the safe set.
    spec: sakka_content::render::manifest::CardSpec,
    /// The in-progress card CSS (`.space-card--<key>` rules), inlined after the
    /// theme's saved CSS so unsaved edits win in the preview.
    css: String,
}

/// `POST /api/themes/{name}/card-preview` — render the editor's live preview from
/// an in-progress `{key, spec, css}`. Unlike the GET catalog tile (which renders
/// the *saved* style), this renders whatever the editor currently holds, so the
/// preview updates on every change — including for a brand-new, not-yet-saved
/// card. Admin-gated (the editor is admin-only; the same restrictive CSP as the
/// catalog tile keeps the returned page inert: no scripts, only the theme's own
/// styles/fonts and the inline cover).
pub async fn card_preview(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Json(body): Json<CardPreviewRequest>,
) -> Result<Response, ApiError> {
    validate_slug(&name)?;
    validate_style_key(&body.key)?;
    let themes_dir = state.project_dir.join("themes");
    let html = sakka_content::render::pages::render_card_preview_adhoc(
        &themes_dir, &name, &body.key, &body.spec, &body.css,
    )
    .map_err(|e| ApiError::not_found(format!("card preview unavailable: {e}")))?;
    Ok(inert_preview_response(html, false))
}

// ── Section style API (the post-section analogue of the card API above) ──────

/// `GET /api/themes/{name}/section-styles` — the named section styles a theme's
/// `[sections.*]` catalog offers. The single source of truth for the CMS
/// section-style picker: a theme that ships a new style is offered automatically,
/// with no hardcoded list. An unknown theme yields an empty list (no error). The
/// card analogue is `get_card_styles`.
pub async fn get_section_styles(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Json<Vec<String>> {
    let themes_dir = state.project_dir.join("themes");
    Json(sakka_content::render::pages::theme_section_styles(&themes_dir, &name))
}

/// `GET /api/themes/{name}/section-styles/{style}/preview` — a self-contained HTML
/// page rendering one sample section in `style`, for the picker's live tiles. The
/// admin app loads it same-origin in an iframe; the same restrictive CSP as the
/// card-style preview tile keeps it inert (no scripts — only the theme's own
/// styles/fonts and the inline cover). The card analogue is `card_style_preview`.
pub async fn section_style_preview(
    State(state): State<Arc<AppState>>,
    Path((name, style)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    validate_slug(&name)?;
    let themes_dir = state.project_dir.join("themes");
    let html = sakka_content::render::pages::render_section_style_preview(&themes_dir, &name, &style)
        .map_err(|e| ApiError::not_found(format!("section style preview unavailable: {e}")))?;
    Ok(inert_preview_response(html, true))
}

// ── Hero catalog API (the section-catalog analogue for hero sections) ──────────

/// `GET /api/themes/{name}/hero-styles` — `(key, mode)` pairs from
/// `[heroes.*]` in the theme manifest. An unknown theme returns an empty list.
pub async fn get_hero_styles(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Json<Vec<(String, String)>> {
    let themes_dir = state.project_dir.join("themes");
    Json(sakka_content::render::pages::theme_hero_styles(&themes_dir, &name))
}

/// `GET /api/themes/{name}/hero-decorators` — `(key, accepts_image)` pairs
/// from `[hero_decorators.*]` in the theme manifest. Unknown theme → empty list.
pub async fn get_hero_decorators(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Json<Vec<(String, bool)>> {
    let themes_dir = state.project_dir.join("themes");
    Json(sakka_content::render::pages::theme_hero_decorators(&themes_dir, &name))
}

/// `GET /api/themes/{name}/hero-styles/{style}/preview` — a self-contained HTML
/// tile rendering one sample hero in `style`, for the picker's live tiles.
/// The same restrictive inert CSP as the section/card tiles (no scripts).
pub async fn hero_style_preview(
    State(state): State<Arc<AppState>>,
    Path((name, style)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    validate_slug(&name)?;
    let themes_dir = state.project_dir.join("themes");
    let html = sakka_content::render::pages::render_hero_style_preview(&themes_dir, &name, &style)
        .map_err(|e| ApiError::not_found(format!("hero style preview unavailable: {e}")))?;
    Ok(inert_preview_response(html, true))
}

/// `GET /api/themes/{name}/hero-decorators/{key}/preview` — a self-contained HTML
/// tile rendering one sample hero with decorator `key`. Inert CSP, no scripts.
pub async fn hero_decorator_preview(
    State(state): State<Arc<AppState>>,
    Path((name, key)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    validate_slug(&name)?;
    let themes_dir = state.project_dir.join("themes");
    let html =
        sakka_content::render::pages::render_hero_decorator_preview(&themes_dir, &name, &key)
            .map_err(|e| ApiError::not_found(format!("hero decorator preview unavailable: {e}")))?;
    Ok(inert_preview_response(html, true))
}

#[derive(serde::Deserialize)]
pub struct HeroPreviewBody { #[serde(flatten)] pub props: serde_json::Value }

/// A rendered HTML fragment — the live-preview response shape shared by
/// endpoints that splice server-rendered markup into the editor.
#[derive(Serialize, schemars::JsonSchema)]
pub struct HtmlFragment {
    pub html: String,
}

/// `POST /api/themes/{name}/hero-preview` — the real hero partial rendered with
/// the section's props + sample items, as a fragment the editor splices into its
/// live preview. Auth-gated (an editor feature); sample items only (no real content).
pub async fn hero_preview(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Json(body): Json<HeroPreviewBody>,
) -> Result<Json<HtmlFragment>, ApiError> {
    validate_slug(&name)?;
    let themes_dir = state.project_dir.join("themes");
    let html = sakka_content::render::pages::render_hero_fragment(&themes_dir, &name, &body.props)
        .map_err(|e| ApiError::not_found(format!("hero preview unavailable: {e}")))?;
    Ok(Json(HtmlFragment { html }))
}

/// Shared response builder for the self-contained preview pages the admin app
/// loads in iframes (card/section/hero tiles and the editors' ad-hoc previews).
/// The restrictive CSP keeps them inert (no `script-src`), so e.g. a carousel's
/// first slide renders via CSS without needing JS.
///
/// Saved-catalog GET tiles are briefly browser-cacheable: the style pickers
/// mount several iframes of the same documents per open (list minis + stage,
/// again on reopen), and each render re-reads the catalog + theme CSS from
/// disk — a visible lag on debug builds. Theme edits go stale for at most the
/// max-age window. The editors' ad-hoc POST previews must always reflect the
/// just-POSTed spec, so they are never marked cacheable.
fn inert_preview_response(html: String, cacheable: bool) -> Response {
    let mut resp = Html(html).into_response();
    resp.headers_mut().insert(
        axum::http::header::CONTENT_SECURITY_POLICY,
        axum::http::HeaderValue::from_static(
            "default-src 'none'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; frame-ancestors 'self'",
        ),
    );
    if cacheable {
        resp.headers_mut().insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("private, max-age=60"),
        );
    }
    resp
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct SectionPayload {
    /// The section's structure (the `[sections.<key>]` SectionSpec).
    spec: sakka_content::render::manifest::SectionSpec,
    /// The section's CSS block (`.section--<key>` rules), or "" if none.
    css: String,
}

/// `GET /api/themes/{name}/sections/{key}` — a section style's structure + CSS,
/// for the editor. 404 if the theme's catalog has no such style.
pub async fn get_section(
    State(state): State<Arc<AppState>>,
    Path((name, key)): Path<(String, String)>,
) -> Result<Json<SectionPayload>, ApiError> {
    validate_slug(&name)?;
    validate_style_key(&key)?;
    let themes_dir = state.project_dir.join("themes");
    let spec = sakka_content::render::pages::theme_section_spec(&themes_dir, &name, &key)
        .ok_or_else(|| ApiError::not_found(format!("no section style '{key}'")))?;
    let css = sakka_content::render::pages::read_section_css(&themes_dir, &name, &key);
    Ok(Json(SectionPayload { spec, css }))
}

#[derive(Deserialize)]
pub struct SectionWrite {
    spec: sakka_content::render::manifest::SectionSpec,
    css: String,
}

/// `PUT /api/themes/{name}/sections/{key}` — upsert a CMS-managed section style's
/// structure (`[sections.<key>]`) + CSS (`.section--<key>`) as marker blocks.
pub async fn put_section(
    State(state): State<Arc<AppState>>,
    Path((name, key)): Path<(String, String)>,
    Json(body): Json<SectionWrite>,
) -> Result<Json<OkKeyResponse>, ApiError> {
    validate_slug(&name)?;
    validate_style_key(&key)?;
    if name == sakka_db::theme_assignments::BUILTIN_THEME {
        return Err(ApiError::forbidden("The built-in theme is read-only"));
    }
    use sakka_content::render::card_blocks;

    if card_blocks::has_card_marker(&body.css) || card_blocks::has_section_marker(&body.css) {
        return Err(ApiError::bad_request(
            "section CSS must not contain editor markers (lines with 'sakka-card:' or 'sakka-section:')",
        ));
    }

    let toml_body = card_blocks::section_spec_to_toml(&key, &body.spec)
        .map_err(|e| ApiError::bad_request(format!("invalid section spec: {e}")))?;

    let static_dir = state.project_dir.join("themes").join(&name).join("static");
    std::fs::create_dir_all(&static_dir)?;

    let toml_path = resolve_theme_file(&state.project_dir, &name, "theme.toml")?;
    let css_path = resolve_theme_file(&state.project_dir, &name, "static/style.css")?;
    let toml_src = std::fs::read_to_string(&toml_path).unwrap_or_default();
    let css_src = std::fs::read_to_string(&css_path).unwrap_or_default();

    let toml_out = card_blocks::upsert_block(
        &toml_src,
        &format!("# >>> sakka-section:{key}"),
        &format!("# <<< sakka-section:{key}"),
        &toml_body,
    );
    let css_out = card_blocks::upsert_block(
        &css_src,
        &format!("/* >>> sakka-section:{key} */"),
        &format!("/* <<< sakka-section:{key} */"),
        body.css.trim(),
    );
    // CSS first: an orphan CSS block is inert; a broken TOML reference is not.
    atomic_write(&css_path, &css_out)?;
    atomic_write(&toml_path, &toml_out)?;

    state.commit_queue.commit(format!("Update theme {name}: section style {key}")).await;

    Ok(Json(OkKeyResponse { ok: true, key }))
}

/// `DELETE /api/themes/{name}/sections/{key}` — remove a CMS-managed section
/// style's blocks from both files. No-op on a key that has no marker blocks.
pub async fn delete_section(
    State(state): State<Arc<AppState>>,
    Path((name, key)): Path<(String, String)>,
) -> Result<Json<OkResponse>, ApiError> {
    validate_slug(&name)?;
    validate_style_key(&key)?;
    if name == sakka_db::theme_assignments::BUILTIN_THEME {
        return Err(ApiError::forbidden("The built-in theme is read-only"));
    }
    use sakka_content::render::card_blocks::remove_block;
    let toml_path = resolve_theme_file(&state.project_dir, &name, "theme.toml")?;
    let css_path = resolve_theme_file(&state.project_dir, &name, "static/style.css")?;
    // Unreference from catalog first (inert orphan CSS beats a broken referenced
    // block), and write each file atomically so a torn write can't corrupt it.
    if let Ok(s) = std::fs::read_to_string(&toml_path) {
        let out = remove_block(
            &s,
            &format!("# >>> sakka-section:{key}"),
            &format!("# <<< sakka-section:{key}"),
        );
        atomic_write(&toml_path, &out)?;
    }
    if let Ok(s) = std::fs::read_to_string(&css_path) {
        let out = remove_block(
            &s,
            &format!("/* >>> sakka-section:{key} */"),
            &format!("/* <<< sakka-section:{key} */"),
        );
        atomic_write(&css_path, &out)?;
    }
    state.commit_queue.commit(format!("Update theme {name}: remove section style {key}")).await;

    Ok(Json(OkResponse { ok: true }))
}

#[derive(Deserialize)]
pub struct SectionPreviewRequest {
    /// The live section-style key — what the rendered container becomes
    /// (`section--<key>`) and what the CSS targets.
    key: String,
    /// The in-progress section structure. `SectionSpec` deserialization enforces
    /// the region/source/effect allowlists.
    spec: sakka_content::render::manifest::SectionSpec,
    /// The in-progress section CSS (`.section--<key>` rules), inlined after the
    /// theme's saved CSS so unsaved edits win in the preview.
    css: String,
}

/// `POST /api/themes/{name}/section-preview` — render the editor's live preview
/// from an in-progress `{key, spec, css}`. Admin-gated; the same restrictive CSP
/// as the card-preview keeps the returned page inert.
pub async fn section_preview(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Json(body): Json<SectionPreviewRequest>,
) -> Result<Response, ApiError> {
    validate_slug(&name)?;
    validate_style_key(&body.key)?;
    let themes_dir = state.project_dir.join("themes");
    let html = sakka_content::render::pages::render_section_preview_adhoc(
        &themes_dir, &name, &body.key, &body.spec, &body.css,
    )
    .map_err(|e| ApiError::not_found(format!("section preview unavailable: {e}")))?;
    Ok(inert_preview_response(html, false))
}

/// A per-scope write's count-of-saved-items result. Shared by the token and
/// structure override PUTs — both persist a `path -> value` map and report
/// how many entries landed, plus the scope written to.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SavedCountScope {
    pub saved: i64,
    pub scope: String,
}

/// A per-scope write's boolean-saved result. Used by the background/decoration
/// PUTs, which store or clear a single whole-object value rather than a map —
/// `saved` is whether the write stored a value (`true`) or cleared it (`false`).
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SavedFlagScope {
    pub saved: bool,
    pub scope: String,
}

/// The resolved appearance value for a scope, plus this scope's own override
/// (if any). `override` is a Rust keyword, so the field is renamed back to its
/// literal name on the wire.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ScopedValueResponse {
    pub value: serde_json::Value,
    #[serde(rename = "override")]
    pub value_override: serde_json::Value,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ThemeInfo {
    slug: String,
    templates: Vec<String>,
}

/// A theme file's kind, by location within the theme directory: files under
/// `static/` are served as-is; everything else is a Tera template. Mirrors
/// the split `collect_files_recursive` makes by path prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ThemeFileKind {
    Template,
    Static,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ThemeFile {
    path: String,
    kind: ThemeFileKind,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ThemeFileContent {
    path: String,
    content: String,
}

#[derive(Deserialize)]
pub struct UpdateFilePayload {
    content: String,
}

/// `updateThemeFile`'s response — the saved file's path. A near-match of
/// [`SavedCountScope`] (also a `{ saved, ... }` shape) but with a `String`
/// payload instead of a count, so it stays a distinct local type rather than
/// overloading the shared shape with a different `saved` type.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SavedPath {
    pub saved: String,
}

#[derive(Deserialize)]
pub struct CreateTheme {
    name: String,
    from: Option<String>,
    /// Theme type: "homepage", "content", or "full" (default).
    /// Controls which files are copied from the base theme.
    theme_type: Option<String>,
}

pub async fn list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<ThemeInfo>>, ApiError> {
    let themes_dir = state.project_dir.join("themes");
    let themes = collect_themes(&themes_dir);
    Ok(Json(themes))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<CreateTheme>,
) -> Result<Json<ThemeInfo>, ApiError> {
    let slug = slug::slugify(&payload.name);
    validate_slug(&slug)?;

    let themes_dir = state.project_dir.join("themes");
    let target = themes_dir.join(&slug);

    if target.exists() {
        return Err(ApiError::conflict(format!(
            "Theme '{}' already exists",
            slug
        )));
    }

    let base = payload.from.as_deref().unwrap_or(sakka_db::theme_assignments::BUILTIN_THEME);
    validate_slug(base)?;
    let source = themes_dir.join(base);
    if !source.exists() {
        return Err(ApiError::not_found(format!(
            "Base theme '{}' not found",
            base
        )));
    }

    let theme_type = payload.theme_type.as_deref().unwrap_or("full");
    copy_theme_filtered(&source, &target, theme_type)
        .map_err(ApiError::from)?;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let slug_audit = slug.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::THEME_CREATE,
            Some("theme"), Some(&slug_audit), None, None,
        ).await;
    });

    let templates = list_templates(&target);
    Ok(Json(ThemeInfo { slug, templates }))
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(name): Path<String>,
) -> Result<Json<DeletedName>, ApiError> {
    validate_slug(&name)?;

    if name == sakka_db::theme_assignments::BUILTIN_THEME {
        return Err(ApiError::forbidden("Cannot delete the built-in theme"));
    }

    let themes_dir = state.project_dir.join("themes");
    let target = themes_dir.join(&name);

    if !target.exists() {
        return Err(ApiError::not_found(format!(
            "Theme '{}' not found",
            name
        )));
    }

    // Guard: cannot delete a theme that's in use
    let config = SiteConfig::load(&state.project_dir)?;
    let site_theme = config.default_theme.as_deref().unwrap_or(sakka_db::theme_assignments::BUILTIN_THEME);
    if site_theme == name {
        return Err(ApiError::conflict(
            "Cannot delete the active site theme",
        ));
    }

    // Check if any space uses this theme
    let content_dir = state.project_dir.join("content");
    if content_dir.exists() {
        for entry in std::fs::read_dir(&content_dir)? {
            let entry = entry?;
            let config_path = entry.path().join("_space.toml");
            if config_path.exists() {
                let content = std::fs::read_to_string(&config_path)?;
                let space_config: sakka_content::content::space::SpaceConfig =
                    toml::from_str(&content)?;
                if space_config.theme.as_deref() == Some(&name) {
                    return Err(ApiError::conflict(format!(
                        "Theme '{}' is in use by space '{}'",
                        name,
                        space_config.name
                    )));
                }
            }
        }
    }

    std::fs::remove_dir_all(&target)?;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let name_audit = name.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::THEME_DELETE,
            Some("theme"), Some(&name_audit), None, None,
        ).await;
    });

    Ok(Json(DeletedName { deleted: name }))
}

// --- Theme file management ---

pub async fn list_files(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<Json<Vec<ThemeFile>>, ApiError> {
    validate_slug(&name)?;
    let theme_dir = state.project_dir.join("themes").join(&name);
    if !theme_dir.exists() {
        return Err(ApiError::not_found(format!("Theme '{}' not found", name)));
    }

    let mut files = Vec::new();
    collect_files_recursive(&theme_dir, &theme_dir, &mut files);
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Json(files))
}

pub async fn get_file(
    State(state): State<Arc<AppState>>,
    Path((name, file_path)): Path<(String, String)>,
) -> Result<Json<ThemeFileContent>, ApiError> {
    validate_slug(&name)?;
    let resolved = resolve_theme_file(&state.project_dir, &name, &file_path)?;

    let content = std::fs::read_to_string(&resolved)
        .map_err(|_| ApiError::not_found(format!("File not found: {}", file_path)))?;

    Ok(Json(ThemeFileContent {
        path: file_path,
        content,
    }))
}

pub async fn update_file(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((name, file_path)): Path<(String, String)>,
    Json(payload): Json<UpdateFilePayload>,
) -> Result<Json<SavedPath>, ApiError> {
    validate_slug(&name)?;

    if name == sakka_db::theme_assignments::BUILTIN_THEME {
        return Err(ApiError::forbidden("The built-in theme is read-only"));
    }

    let resolved = resolve_theme_file(&state.project_dir, &name, &file_path)?;

    // Create parent dirs if needed (e.g. static/)
    if let Some(parent) = resolved.parent() {
        std::fs::create_dir_all(parent)?;
    }

    std::fs::write(&resolved, &payload.content)?;

    state.commit_queue.commit(format!("Update theme {}: {}", name, file_path),
    ).await;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let detail = format!("{}/{}", name, file_path);
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::THEME_UPDATE,
            Some("theme"), Some(&detail), None, None,
        ).await;
    });

    Ok(Json(SavedPath { saved: file_path }))
}

/// Resolve a theme file path safely, preventing directory traversal.
fn resolve_theme_file(
    project_dir: &std::path::Path,
    theme: &str,
    file_path: &str,
) -> Result<PathBuf, ApiError> {
    if file_path.contains("..")
        || file_path.contains('\0')
        || file_path.starts_with('/')
        || file_path.starts_with('\\')
    {
        return Err(ApiError::bad_request(format!(
            "Invalid file path: '{}'",
            file_path
        )));
    }

    let theme_dir = project_dir.join("themes").join(theme);
    if !theme_dir.exists() {
        return Err(ApiError::not_found(format!("Theme '{}' not found", theme)));
    }

    let resolved = theme_dir.join(file_path);

    // Ensure resolved path is still inside theme_dir.
    // Fail closed: if canonicalization fails (symlink loop, missing parent),
    // reject the request rather than falling back to an unchecked path.
    let canonical_theme = theme_dir.canonicalize().map_err(|_| {
        ApiError::bad_request("Cannot resolve theme directory")
    })?;

    // For new files the full path may not exist yet — canonicalize the
    // parent directory (which must exist) and re-append the filename.
    let file_name = resolved
        .file_name()
        .ok_or_else(|| ApiError::bad_request("Missing filename"))?;
    let parent = resolved
        .parent()
        .ok_or_else(|| ApiError::bad_request("Invalid path"))?;
    let canonical_parent = parent.canonicalize().map_err(|_| {
        ApiError::bad_request("Cannot resolve parent directory")
    })?;
    let canonical_file = canonical_parent.join(file_name);

    if !canonical_file.starts_with(&canonical_theme) {
        return Err(ApiError::bad_request("Path escapes theme directory"));
    }

    Ok(resolved)
}

fn collect_files_recursive(
    base: &std::path::Path,
    dir: &std::path::Path,
    files: &mut Vec<ThemeFile>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && name.starts_with('.') {
                continue;
            }

        if path.is_dir() {
            collect_files_recursive(base, &path, files);
        } else if path.is_file()
            && let Ok(rel) = path.strip_prefix(base) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                let kind = if rel_str.starts_with("static/") {
                    ThemeFileKind::Static
                } else {
                    ThemeFileKind::Template
                };
                files.push(ThemeFile {
                    path: rel_str,
                    kind,
                });
            }
    }
}

fn collect_themes(themes_dir: &std::path::Path) -> Vec<ThemeInfo> {
    let mut themes = Vec::new();

    if let Ok(entries) = std::fs::read_dir(themes_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir()
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
                    && !name.starts_with('.') {
                        themes.push(ThemeInfo {
                            slug: name.to_string(),
                            templates: list_templates(&path),
                        });
                    }
        }
    }

    themes.sort_by(|a, b| a.slug.cmp(&b.slug));
    themes
}

fn list_templates(theme_dir: &std::path::Path) -> Vec<String> {
    let mut templates = Vec::new();

    if let Ok(entries) = std::fs::read_dir(theme_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file()
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
                    && name.ends_with(".html") {
                        templates.push(name.to_string());
                    }
        }
    }

    templates.sort();
    templates
}

/// Copy a theme from source to target, filtering files based on theme type.
///
/// - `"full"` — copies everything (default behavior)
/// - `"homepage"` — only base.html, home.html, home partials, and static/
/// - `"content"` — everything except home.html and home partials
fn copy_theme_filtered(src: &std::path::Path, dst: &std::path::Path, theme_type: &str) -> anyhow::Result<()> {
    if theme_type == "full" {
        return copy_dir_recursive(src, dst);
    }

    std::fs::create_dir_all(dst)?;

    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        if ft.is_symlink() { continue; }

        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let src_path = entry.path();
        let dst_path = dst.join(&name);

        if ft.is_dir() {
            if name_str == "static" {
                // Always copy static/ (CSS, JS, fonts)
                copy_dir_recursive(&src_path, &dst_path)?;
            } else if name_str == "partials" {
                // Filter partials based on theme type
                std::fs::create_dir_all(&dst_path)?;
                for partial in std::fs::read_dir(&src_path)? {
                    let partial = partial?;
                    if partial.file_type()?.is_symlink() { continue; }
                    let pname = partial.file_name();
                    let pname_str = pname.to_string_lossy();
                    let include = match theme_type {
                        "homepage" => pname_str.starts_with("home_"),
                        "content" => !pname_str.starts_with("home_"),
                        _ => true,
                    };
                    if include {
                        let pdst = dst_path.join(&pname);
                        if partial.file_type()?.is_dir() {
                            copy_dir_recursive(&partial.path(), &pdst)?;
                        } else {
                            std::fs::copy(partial.path(), pdst)?;
                        }
                    }
                }
            } else {
                copy_dir_recursive(&src_path, &dst_path)?;
            }
        } else {
            // Filter top-level templates
            let include = match theme_type {
                "homepage" => matches!(name_str.as_ref(), "base.html" | "home.html"),
                "content" => name_str.as_ref() != "home.html",
                _ => true,
            };
            if include {
                std::fs::copy(&src_path, &dst_path)?;
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── resolve_theme_file: path traversal prevention ─────────────────

    #[test]
    fn theme_file_rejects_dot_dot() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes_dir = tmp.path().join("themes").join("default");
        std::fs::create_dir_all(&themes_dir).unwrap();
        std::fs::write(themes_dir.join("style.css"), "body{}").unwrap();

        assert!(resolve_theme_file(tmp.path(), "default", "../secret.txt").is_err());
        assert!(resolve_theme_file(tmp.path(), "default", "sub/../../etc").is_err());
    }

    #[test]
    fn theme_file_rejects_null_bytes() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(tmp.path().join("themes/default")).unwrap();

        assert!(resolve_theme_file(tmp.path(), "default", "style\0.css").is_err());
    }

    #[test]
    fn theme_file_rejects_absolute_paths() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(tmp.path().join("themes/default")).unwrap();

        assert!(resolve_theme_file(tmp.path(), "default", "/etc/passwd").is_err());
        assert!(resolve_theme_file(tmp.path(), "default", "\\Windows\\system32").is_err());
    }

    #[test]
    fn theme_file_allows_valid_subpath() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes_dir = tmp.path().join("themes").join("default");
        let sub = themes_dir.join("partials");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("header.html"), "<h1>").unwrap();

        let result = resolve_theme_file(tmp.path(), "default", "partials/header.html");
        assert!(result.is_ok());
    }
}
