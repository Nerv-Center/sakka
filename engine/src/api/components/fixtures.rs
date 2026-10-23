//! Public component fixture pages with live theme settings and optional demo assets.
//! Renders previews without persisting configuration.

use std::collections::HashMap;
use std::path::Path as FsPath;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::api::ApiError;
use crate::api::components::{
    ComponentDef, button_shadow, chrome_border, find_component, resolve_theme, shape_radii,
};
use crate::serve::AppState;

/// Escape HTML special characters in user-supplied text before
/// interpolation into fixture HTML.
fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(c),
        }
    }
    out
}

/// `GET /api/components/:name/fixture` — minimal HTML preview page.
///
/// Served public (no auth) so it can load in an iframe.
/// Inlines current DB values so the preview reflects live config without a build.
///
/// Adding component #2: add a match arm here pointing to its fixture function.
pub async fn fixture(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<Response, ApiError> {
    // Pin one generation while assembling all fixture assets. Resolve the
    // snapshot and acquire its cross-process locks off the async worker.
    let output = state.output_dir.clone();
    let snapshot = tokio::task::spawn_blocking(move || crate::publication::Snapshot::open(&output))
        .await
        .map_err(|error| ApiError::internal(format!("Fixture task failed: {error}")))?;
    let snapshot = match snapshot {
        Ok(snapshot) => Some(snapshot),
        Err(error) => {
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
            {
                tracing::debug!(error = %error, "No public generation available for component fixture assets");
            } else {
                tracing::error!(error = %format!("{error:#}"), "Cannot read public generation for component fixture assets");
            }
            None
        }
    };
    let output = snapshot.as_ref().map(|snapshot| snapshot.path());
    match name.as_str() {
        "spoiler" => spoiler_fixture(&state, output).await,
        "carousel" => carousel_fixture(&state, output).await,
        "compare" => compare_fixture(&state, output).await,
        "figure" => figure_fixture(&state, output).await,
        "cards" => cards_fixture(&state).await,
        "shape" => chrome_fixture(&state, "Shape preview").await,
        "buttons" => chrome_fixture(&state, "Buttons preview").await,
        _ => Err(ApiError::not_found(format!("unknown component: {name}"))),
    }
}

// ── Preview asset helpers ────────────────────────────────────────────────────

/// Returns an `<img>` tag if the file exists, otherwise a gradient placeholder.
fn preview_img(
    output: Option<&FsPath>,
    filename: &str,
    alt: &str,
    gradient: &str,
    label: &str,
) -> String {
    if output.is_some_and(|root| root.join("static/preview").join(filename).exists()) {
        format!(r#"<img src="/static/preview/{filename}" alt="{alt}">"#)
    } else {
        format!(
            r#"<div style="width:100%;aspect-ratio:16/9;background:{gradient};display:flex;align-items:center;justify-content:center;color:#fff;font-size:1.5rem;border-radius:6px;">{label}</div>"#
        )
    }
}

/// Returns a `<video>` tag if the file exists, otherwise a placeholder div.
fn preview_video(output: Option<&FsPath>, filename: &str) -> String {
    if output.is_some_and(|root| root.join("static/preview").join(filename).exists()) {
        format!(r#"<video src="/static/preview/{filename}" muted playsinline controls></video>"#)
    } else {
        format!(
            r#"<div style="width:100%;aspect-ratio:16/9;background:#1a1a2e;display:flex;align-items:center;justify-content:center;color:#555;font-size:0.85rem;border-radius:6px;">&#9654; {filename} not found</div>"#
        )
    }
}

/// Map `placeholder_pattern` + optional data URL to a CSS `background-image` value.
pub(crate) fn pattern_to_css(pattern: &str, image: &str) -> String {
    match pattern {
        "stripes" => concat!(
            "repeating-linear-gradient(-45deg,",
            " transparent 0, transparent 6px,",
            " rgba(255,255,255,.2) 6px, rgba(255,255,255,.2) 8px)"
        )
        .to_string(),
        "crosshatch" => concat!(
            "repeating-linear-gradient(0deg,",
            " transparent 0, transparent 8px,",
            " rgba(255,255,255,.15) 8px, rgba(255,255,255,.15) 9px),",
            " repeating-linear-gradient(90deg,",
            " transparent 0, transparent 8px,",
            " rgba(255,255,255,.15) 8px, rgba(255,255,255,.15) 9px)"
        )
        .to_string(),
        "dots" => concat!(
            "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'",
            " width='12' height='12'%3E",
            "%3Ccircle cx='6' cy='6' r='2.5' fill='rgba(255,255,255,.25)'/%3E",
            "%3C/svg%3E\")"
        )
        .to_string(),
        "image" if !image.is_empty() => format!("url(\"{}\")", image),
        _ => "none".to_string(),
    }
}

/// Load all config values for a component, using theme-scoped overrides
/// with code defaults as fallback.
async fn load_component_config<'a>(
    pool: &sakka_db::Pool,
    theme: &str,
    def: &'a ComponentDef,
) -> Result<HashMap<&'a str, String>, ApiError> {
    let overrides = sakka_db::theme_configs::get(pool, theme, "component", def.name)
        .await?
        .unwrap_or_default();

    let mut cfg = HashMap::new();
    for kd in def.keys {
        let val = overrides
            .get(kd.key)
            .and_then(|v| v.as_str())
            .unwrap_or(kd.default)
            .to_string();
        cfg.insert(kd.key, val);
    }
    Ok(cfg)
}

pub(super) async fn spoiler_fixture(
    state: &AppState,
    output: Option<&FsPath>,
) -> Result<Response, ApiError> {
    let def = find_component("spoiler").expect("spoiler is always in COMPONENTS");
    let theme = resolve_theme(&state.pool, None).await;
    let cfg = load_component_config(&state.pool, &theme, def).await?;

    // HexColor / Integer / Float values are validated on write, so direct
    // interpolation into CSS/SVG attributes is safe.  Text values are
    // HTML-escaped to prevent stored XSS via the admin config API.
    let blur = cfg.get("blur_amount").map(|s| s.as_str()).unwrap_or("10");
    let bg = cfg
        .get("placeholder_bg")
        .map(|s| s.as_str())
        .unwrap_or("#111111");
    let fg = cfg
        .get("placeholder_fg")
        .map(|s| s.as_str())
        .unwrap_or("#ffffff");
    let reveal_label_raw = cfg
        .get("reveal_label")
        .map(|s| s.as_str())
        .unwrap_or("⚠ Spoiler — click to reveal");
    let reveal_label = html_escape(reveal_label_raw);
    let pattern = cfg
        .get("placeholder_pattern")
        .map(|s| s.as_str())
        .unwrap_or("none");
    let image = cfg
        .get("placeholder_image")
        .map(|s| s.as_str())
        .unwrap_or("");
    let placeholder_image_css = pattern_to_css(pattern, image);

    let mosaic_v: i32 = cfg
        .get("mosaic_block_size")
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let mosaic_half = (mosaic_v / 2).max(1);
    let mosaic_xy = mosaic_half - 1;
    let censor_blur = cfg.get("censor_blur").map(|s| s.as_str()).unwrap_or("1.5");

    let img_venus = preview_img(
        output,
        "venus.jpg",
        "The Birth of Venus (Botticelli)",
        "linear-gradient(135deg,#667eea,#764ba2)",
        "Image preview",
    );
    let vid_bbb = preview_video(output, "bbb.mp4");

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Spoiler preview</title>
  <link rel="stylesheet" href="/static/style.css">
  <style>
    :root {{
      --spoiler-blur: {blur}px;
      --spoiler-placeholder-bg: {bg};
      --spoiler-placeholder-fg: {fg};
      --spoiler-placeholder-image: {placeholder_image_css};
    }}
    body {{ padding: 2rem; font-family: system-ui, sans-serif; }}
    .preview-section {{ margin-bottom: 2rem; }}
    .preview-section h2 {{
      font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.08em;
      color: #999; margin-bottom: 0.75rem;
    }}
    .demo-text {{
      padding: 1rem; border: 1px solid #e0e0e0; border-radius: 6px;
      font-size: 0.95rem; line-height: 1.6; background: #fff;
    }}
    .sp-body img, .sp-body video {{
      width: 100%; display: block; border-radius: 6px;
    }}
    /* Revealed body is clickable — cursor signals re-hide affordance.
       Video elements are excluded (their controls should work normally). */
    .sakka-spoiler .sp-toggle:checked ~ .sp-wrap .sp-body {{ cursor: pointer; }}
    .sakka-spoiler .sp-toggle:checked ~ .sp-wrap .sp-body video {{ cursor: auto; }}
  </style>
</head>
<body>

<svg xmlns="http://www.w3.org/2000/svg"
     style="position:absolute;width:0;height:0;overflow:hidden" aria-hidden="true">
  <filter id="sp-pixelate" x="0%" y="0%" width="100%" height="100%"
          color-interpolation-filters="sRGB">
    <feFlood id="pf-flood" x="{mosaic_xy}" y="{mosaic_xy}" height="2" width="2"/>
    <feComposite id="pf-tile" width="{mosaic_v}" height="{mosaic_v}"/>
    <feTile result="a"/>
    <feComposite in="SourceGraphic" in2="a" operator="in"/>
    <feMorphology id="pf-dilate" operator="dilate" radius="{mosaic_half}"/>
  </filter>
  <filter id="sp-pixelate-censored" x="0%" y="0%" width="100%" height="100%"
          color-interpolation-filters="sRGB">
    <feGaussianBlur id="pfc-blur" in="SourceGraphic" stdDeviation="{censor_blur}" result="blurred"/>
    <feFlood id="pfc-flood" x="{mosaic_xy}" y="{mosaic_xy}" height="2" width="2"/>
    <feComposite id="pfc-tile" width="{mosaic_v}" height="{mosaic_v}"/>
    <feTile result="a"/>
    <feComposite in="blurred" in2="a" operator="in"/>
    <feMorphology id="pfc-dilate" operator="dilate" radius="{mosaic_half}"/>
  </filter>
</svg>

<div class="preview-section" data-mode="blur">
  <h2>Blur — text</h2>
  <div class="sakka-spoiler">
    <input type="checkbox" id="s1" class="sp-toggle">
    <div class="sp-wrap">
      <div class="sp-blur">
        <div class="sp-body demo-text">
          Snape kills Dumbledore. The Red Wedding happens in season 3.
          Darth Vader is Luke's father.
        </div>
      </div>
      <label for="s1" class="sp-btn"><span class="sp-btn-label">{reveal_label}</span></label>
    </div>
  </div>
</div>

<div class="preview-section" data-mode="blur">
  <h2>Blur — image</h2>
  <div class="sakka-spoiler">
    <input type="checkbox" id="s2" class="sp-toggle">
    <div class="sp-wrap">
      <div class="sp-blur">
        <div class="sp-body">
          {img_venus}
        </div>
      </div>
      <label for="s2" class="sp-btn"><span class="sp-btn-label">{reveal_label}</span></label>
    </div>
  </div>
</div>

<div class="preview-section" data-mode="blur">
  <h2>Blur — video</h2>
  <div class="sakka-spoiler">
    <input type="checkbox" id="s3" class="sp-toggle">
    <div class="sp-wrap">
      <div class="sp-blur">
        <div class="sp-body">
          {vid_bbb}
        </div>
      </div>
      <label for="s3" class="sp-btn"><span class="sp-btn-label">{reveal_label}</span></label>
    </div>
  </div>
</div>

<div class="preview-section" data-mode="box">
  <h2>Box — text</h2>
  <div class="sakka-spoiler">
    <input type="checkbox" id="s4" class="sp-toggle">
    <div class="sp-wrap">
      <div class="sp-body demo-text">
        Snape kills Dumbledore. The Red Wedding happens in season 3.
        Darth Vader is Luke's father.
      </div>
      <label for="s4" class="sp-btn sp-btn-dark"><span class="sp-btn-label">{reveal_label}</span></label>
    </div>
  </div>
</div>

<div class="preview-section" data-mode="box">
  <h2>Box — image</h2>
  <div class="sakka-spoiler">
    <input type="checkbox" id="s5" class="sp-toggle">
    <div class="sp-wrap">
      <div class="sp-body">
        {img_venus}
      </div>
      <label for="s5" class="sp-btn sp-btn-dark"><span class="sp-btn-label">{reveal_label}</span></label>
    </div>
  </div>
</div>

<div class="preview-section" data-mode="mosaic">
  <h2>Mosaic — image</h2>
  <div class="sakka-spoiler">
    <input type="checkbox" id="s6" class="sp-toggle">
    <div class="sp-wrap">
      <div class="sp-censored">
        <div class="sp-body">
          {img_venus}
        </div>
      </div>
      <label for="s6" class="sp-btn"><span class="sp-btn-label">{reveal_label}</span></label>
    </div>
  </div>
</div>

<div class="preview-section" data-mode="mosaic">
  <h2>Mosaic — video</h2>
  <div class="sakka-spoiler">
    <input type="checkbox" id="s7" class="sp-toggle">
    <div class="sp-wrap">
      <div class="sp-censored">
        <div class="sp-body">
          {vid_bbb}
        </div>
      </div>
      <label for="s7" class="sp-btn"><span class="sp-btn-label">{reveal_label}</span></label>
    </div>
  </div>
</div>

<script src="/static/components.js?v=5" defer></script>
</body>
</html>"#
    );

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response())
}

async fn carousel_fixture(state: &AppState, output: Option<&FsPath>) -> Result<Response, ApiError> {
    let def = find_component("carousel").expect("carousel is always in COMPONENTS");
    let theme = resolve_theme(&state.pool, None).await;
    let cfg = load_component_config(&state.pool, &theme, def).await?;

    let speed = cfg
        .get("transition_speed")
        .map(|s| s.as_str())
        .unwrap_or("300");
    let arrows = cfg.get("show_arrows").map(|s| s.as_str()).unwrap_or("true");
    let dots = cfg.get("show_dots").map(|s| s.as_str()).unwrap_or("true");
    let max_height = cfg.get("max_height").map(|s| s.as_str()).unwrap_or("500");
    let object_fit = cfg
        .get("object_fit")
        .map(|s| s.as_str())
        .unwrap_or("contain");

    let slide1 = preview_img(
        output,
        "venus.jpg",
        "Slide 1",
        "linear-gradient(135deg,#43e97b,#38f9d7)",
        "Slide 1",
    );
    let slide2 = preview_img(
        output,
        "goyo.jpg",
        "Slide 2",
        "linear-gradient(135deg,#667eea,#764ba2)",
        "Slide 2",
    );

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Carousel preview</title>
  <link rel="stylesheet" href="/static/style.css">
  <style>
    :root {{
      --carousel-transition: {speed}ms;
      --carousel-max-height: {max_height}px;
      --carousel-object-fit: {object_fit};
    }}
    body {{ padding: 2rem; font-family: system-ui, sans-serif; }}
    .preview-label {{
      font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.08em;
      color: #999; margin-bottom: 0.75rem;
    }}
  </style>
</head>
<body>

<p class="preview-label">Carousel — images</p>

<div class="sakka-carousel" data-autoplay="false" data-interval="5000" data-loop="true">
  <div class="carousel-track">
    <div class="carousel-slide">
      {slide1}
    </div>
    <div class="carousel-slide">
      {slide2}
    </div>
    <div class="carousel-slide">
      <div style="width:100%;aspect-ratio:16/9;background:linear-gradient(135deg,#667eea,#764ba2);display:flex;align-items:center;justify-content:center;color:#fff;font-size:1.5rem;border-radius:6px;">
        Slide 3
      </div>
    </div>
    <div class="carousel-slide">
      <div style="width:100%;aspect-ratio:16/9;background:linear-gradient(135deg,#f093fb,#f5576c);display:flex;align-items:center;justify-content:center;color:#fff;font-size:1.5rem;border-radius:6px;">
        Slide 4
      </div>
    </div>
  </div>
  <button class="carousel-prev {arrows_hide}" aria-label="Previous slide">&#8249;</button>
  <button class="carousel-next {arrows_hide}" aria-label="Next slide">&#8250;</button>
  <div class="carousel-dots {dots_hide}"></div>
</div>

<script src="/static/components.js?v=5" defer></script>
</body>
</html>"#,
        arrows_hide = if arrows == "false" {
            "carousel-hidden"
        } else {
            ""
        },
        dots_hide = if dots == "false" {
            "carousel-hidden"
        } else {
            ""
        },
    );

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response())
}

async fn compare_fixture(state: &AppState, output: Option<&FsPath>) -> Result<Response, ApiError> {
    let def = find_component("compare").expect("compare is always in COMPONENTS");
    let theme = resolve_theme(&state.pool, None).await;
    let cfg = load_component_config(&state.pool, &theme, def).await?;

    let color = cfg
        .get("handle_color")
        .map(|s| s.as_str())
        .unwrap_or("#ffffff");
    let width = cfg.get("handle_width").map(|s| s.as_str()).unwrap_or("3");
    let labels = cfg.get("show_labels").map(|s| s.as_str()).unwrap_or("true");

    let before = preview_img(
        output,
        "venus.jpg",
        "Before",
        "linear-gradient(135deg,#667eea,#764ba2)",
        "Before",
    );
    let after = preview_img(
        output,
        "goyo.jpg",
        "After",
        "linear-gradient(135deg,#43e97b,#38f9d7)",
        "After",
    );

    let label_display = if labels == "false" { "none" } else { "" };

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Compare preview</title>
  <link rel="stylesheet" href="/static/style.css">
  <style>
    :root {{
      --compare-handle-color: {color};
      --compare-handle-width: {width}px;
    }}
    body {{ padding: 2rem; font-family: system-ui, sans-serif; }}
    .preview-label {{
      font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.08em;
      color: #999; margin-bottom: 0.75rem;
    }}
  </style>
</head>
<body>

<p class="preview-label">Compare — images</p>

<div class="sakka-compare" data-position="50">
  {before_tag}
  <div class="compare-after">
    {after_tag}
  </div>
  <span class="compare-label compare-label-before" style="display:{label_display}">Before</span>
  <span class="compare-label compare-label-after" style="display:{label_display}">After</span>
  <div class="compare-handle" role="slider" tabindex="0"
       aria-label="Image comparison" aria-valuenow="50"
       aria-valuemin="0" aria-valuemax="100">
    <div class="compare-handle-line"></div>
    <div class="compare-handle-thumb">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" width="20" height="20"><polyline points="9,6 3,12 9,18"/><polyline points="15,6 21,12 15,18"/></svg>
    </div>
    <div class="compare-handle-line"></div>
  </div>
</div>

<script src="/static/components.js?v=6" defer></script>
</body>
</html>"#,
        before_tag = before.replacen(">", " class=\"compare-before\">", 1),
        after_tag = after,
    );

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response())
}

// ── Figure fixture ───────────────────────────────────────────────────────────

async fn figure_fixture(state: &AppState, output: Option<&FsPath>) -> Result<Response, ApiError> {
    let def = find_component("figure").expect("figure is always in COMPONENTS");
    let theme = resolve_theme(&state.pool, None).await;
    let cfg = load_component_config(&state.pool, &theme, def).await?;

    let style = cfg.get("style").map(|s| s.as_str()).unwrap_or("none");
    let caption_align = cfg
        .get("caption_align")
        .map(|s| s.as_str())
        .unwrap_or("center");

    let img1 = preview_img(
        output,
        "venus.jpg",
        "A landscape photo",
        "linear-gradient(135deg,#43e97b,#38f9d7)",
        "Image 1",
    );
    let img2 = preview_img(
        output,
        "goyo.jpg",
        "A portrait photo",
        "linear-gradient(135deg,#667eea,#764ba2)",
        "Image 2",
    );

    let style_class = if style == "none" {
        String::new()
    } else {
        format!(" figure-{style}")
    };

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Figure preview</title>
  <link rel="stylesheet" href="/static/style.css">
  <style>
    body {{ padding: 2rem; font-family: system-ui, sans-serif; max-width: 40rem; margin: 0 auto; }}
    .preview-label {{
      font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.08em;
      color: #999; margin-bottom: 0.75rem;
    }}
    figure img, figure > div {{ width: 100%; height: auto; display: block; }}
    figure {{ margin: 1.5rem 0; }}
    figcaption {{ text-align: center; font-size: 0.875rem; color: #999; margin-top: 0.5rem; }}
    .figure-shadow {{ box-shadow: 0 4px 16px rgba(0,0,0,0.12), 0 1px 4px rgba(0,0,0,0.08); border-radius: 0.5rem; overflow: hidden; background: #fff; }}
    .figure-shadow figcaption {{ padding: 0.5rem 0.75rem; }}
    .figure-polaroid {{ background: #fff; padding: 0.75rem 0.75rem 0; box-shadow: 0 2px 12px rgba(0,0,0,0.1); transform: rotate(-1deg); }}
    .figure-polaroid img {{ border-radius: 0; }}
    .figure-polaroid figcaption {{ padding: 0.75rem 0 1rem; font-family: Georgia, serif; font-style: italic; color: #555; }}
    .figure-editorial {{ border: 1px solid #e5e5e5; padding: 1rem; }}
    .figure-editorial figcaption {{ margin-top: 0.75rem; padding-top: 0.5rem; border-top: 1px solid #e5e5e5; font-family: Georgia, serif; font-size: 0.8rem; }}
    .figure-vintage {{ padding: 0.6rem; background: linear-gradient(145deg, #f5f0e8, #e8e0d0, #f2ece2); border: 2px solid #c4b89c; box-shadow: inset 0 0 40px rgba(0,0,0,0.08), inset 0 0 4px rgba(0,0,0,0.04), 0 2px 8px rgba(0,0,0,0.1); position: relative; }}
    .figure-vintage::before {{ content: ''; position: absolute; inset: 0; pointer-events: none; background: radial-gradient(ellipse at center, transparent 50%, rgba(0,0,0,0.08) 100%); z-index: 1; }}
    .figure-vintage img {{ filter: sepia(0.25) contrast(0.9) brightness(0.95) saturate(0.85); border-radius: 0; border: 1px solid rgba(0,0,0,0.1); }}
    .figure-vintage figcaption {{ color: #7a6e5a; font-family: Georgia, serif; font-style: italic; letter-spacing: 0.01em; }}
  </style>
</head>
<body>

<p class="preview-label">Figure — with caption</p>
<figure class="{style_class}">
  {img1}
  <figcaption style="text-align:{caption_align}">Sandro Botticelli, The Birth of Venus (detail), c. 1485</figcaption>
</figure>

<p class="preview-label" style="margin-top:2rem">Figure — without caption</p>
<figure class="{style_class}">
  {img2}
</figure>

<script src="/static/components.js?v=7" defer></script>
</body>
</html>"#
    );

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response())
}

// ── Cards fixture ────────────────────────────────────────────────────────────

async fn cards_fixture(state: &AppState) -> Result<Response, ApiError> {
    let def = find_component("cards").expect("cards is always in COMPONENTS");
    let theme = resolve_theme(&state.pool, None).await;
    let cfg = load_component_config(&state.pool, &theme, def).await?;

    let shape_def = find_component("shape").expect("shape is always in COMPONENTS");
    let shape_cfg = load_component_config(&state.pool, &theme, shape_def).await?;
    let shape = shape_cfg
        .get("preset")
        .map(|s| s.as_str())
        .unwrap_or("soft");
    let depth = cfg.get("depth").map(|s| s.as_str()).unwrap_or("subtle");
    let borders = cfg.get("borders").map(|s| s.as_str()).unwrap_or("hairline");

    let (radius, _, _) = shape_radii(shape);
    let shadow = match depth {
        "flat" => "none",
        "elevated" => "0 2px 8px rgb(0 0 0 / 12%)",
        _ => "0 1px 3px rgb(0 0 0 / 8%)",
    };
    let shadow_lg = match depth {
        "flat" => "none",
        "elevated" => "0 8px 24px rgb(0 0 0 / 18%)",
        _ => "0 4px 12px rgb(0 0 0 / 12%)",
    };
    let border = match borders {
        "none" => "none",
        "visible" => "1px solid #e5e5e5",
        _ => "1px solid rgba(0,0,0,0.06)",
    };

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Cards preview</title>
  <style>
    :root {{
      --radius: {radius}; --shadow: {shadow}; --shadow-lg: {shadow_lg};
      --card-border: {border}; --accent: #2563eb; --fg: #222; --muted: #666;
      --card-bg: #fff; --bg: #f5f5f5; --transition-fast: 0.15s ease;
    }}
    body {{ padding: 2rem; font-family: system-ui, sans-serif; background: var(--bg); margin: 0; }}
    .preview-label {{
      font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.08em;
      color: #999; margin-bottom: 0.75rem;
    }}
    .grid {{ display: grid; grid-template-columns: repeat(auto-fill, minmax(14rem, 1fr)); gap: 1rem; margin-bottom: 2rem; }}
    .card {{
      background: var(--card-bg); border: var(--card-border); border-radius: var(--radius);
      box-shadow: var(--shadow); overflow: hidden;
      transition: box-shadow var(--transition-fast), transform var(--transition-fast);
    }}
    .card:hover {{ box-shadow: var(--shadow-lg); transform: translateY(-2px); }}
    .card-cover {{ height: 8rem; display: flex; align-items: center; justify-content: center; color: #fff; font-weight: 600; }}
    .card-body {{ padding: 1rem; }}
    .card-body h3 {{ font-size: 0.95rem; margin: 0 0 0.25rem; color: var(--fg); }}
    .card-body p {{ font-size: 0.82rem; color: var(--muted); margin: 0; line-height: 1.5; }}
    .card-meta {{ font-size: 0.72rem; color: var(--muted); margin-top: 0.5rem; }}
    .tag {{ display: inline-block; font-size: 0.7rem; padding: 0.1rem 0.4rem;
            background: rgba(0,0,0,0.05); border-radius: 2px; margin-right: 0.25rem; }}
    .info {{ margin-top: 1.5rem; padding: 1rem; background: #fff; border-radius: var(--radius);
             border: var(--card-border); font-size: 0.82rem; color: #666; }}
    .info strong {{ color: #333; }}
  </style>
</head>
<body>
  <p class="preview-label">Post cards</p>
  <div class="grid">
    <div class="card">
      <div class="card-cover" style="background:linear-gradient(135deg,#667eea,#764ba2);">Post</div>
      <div class="card-body">
        <h3>Getting Started with Typst</h3>
        <p>An introduction to the modern typesetting system.</p>
        <div class="card-meta">Mar 28 &middot; 5 min &middot; <span class="tag">tutorial</span></div>
      </div>
    </div>
    <div class="card">
      <div class="card-cover" style="background:linear-gradient(135deg,#43e97b,#38f9d7);">Post</div>
      <div class="card-body">
        <h3>Building a Knowledge Base</h3>
        <p>How to organize wiki content into spaces and categories.</p>
        <div class="card-meta">Mar 21 &middot; 8 min &middot; <span class="tag">wiki</span></div>
      </div>
    </div>
    <div class="card">
      <div class="card-cover" style="background:linear-gradient(135deg,#f093fb,#f5576c);">Post</div>
      <div class="card-body">
        <h3>Theme Customization Guide</h3>
        <p>CSS variables, fonts, and visual overrides explained.</p>
        <div class="card-meta">Mar 14 &middot; 6 min &middot; <span class="tag">theming</span></div>
      </div>
    </div>
  </div>
  <div class="info">
    <strong>Shape:</strong> {shape}<br>
    <strong>Depth:</strong> {depth}<br>
    <strong>Borders:</strong> {borders}
  </div>
<script src="/static/components.js" defer></script>
</body>
</html>"#
    );

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response())
}

/// The saved settings of `name` for the default theme.
async fn saved_config(
    state: &AppState,
    name: &str,
) -> Result<HashMap<&'static str, String>, ApiError> {
    let def = find_component(name).expect("fixture components are in COMPONENTS");
    let theme = resolve_theme(&state.pool, None).await;
    load_component_config(&state.pool, &theme, def).await
}

fn html_response(html: String) -> Result<Response, ApiError> {
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response())
}

/// Shared page for the Shape and Buttons previews: a card, buttons, a field and
/// tags, drawn with the radius and button variables the build writes.
fn chrome_page(title: &str, root_vars: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{title}</title>
  <style>
    :root {{
      {root_vars}
      --accent: #2563eb; --fg: #222; --muted: #666; --border: #e5e5e5;
      --card-bg: #fff; --bg: #f5f5f5;
    }}
    body {{ padding: 2rem; font-family: system-ui, sans-serif; background: var(--bg); color: var(--fg); margin: 0; }}
    .card {{ max-width: 22rem; background: var(--card-bg); border: 1px solid var(--border);
             border-radius: var(--radius); padding: 1rem; margin-bottom: 1.5rem; }}
    .card h3 {{ margin: 0 0 0.25rem; font-size: 0.95rem; }}
    .card p {{ margin: 0; font-size: 0.82rem; color: var(--muted); }}
    .row {{ display: flex; flex-wrap: wrap; gap: 0.75rem; align-items: center; margin-bottom: 1.5rem; }}
    .btn {{ font: inherit; font-size: 0.85rem; padding: 0.45rem 1rem; cursor: pointer;
            border-radius: var(--radius-sm); border: var(--btn-border); box-shadow: var(--btn-shadow); }}
    .btn-primary {{ background: var(--accent); color: #fff; }}
    .btn-secondary {{ background: var(--card-bg); color: var(--fg); }}
    input {{ font: inherit; font-size: 0.85rem; padding: 0.45rem 0.6rem; border: 1px solid var(--border);
             border-radius: var(--radius-sm); }}
    .tag {{ font-size: 0.75rem; padding: 0.15rem 0.5rem; background: rgb(0 0 0 / 5%);
            border-radius: var(--radius-sm); }}
    .panel {{ max-width: 22rem; height: 4rem; background: var(--card-bg); border: 1px solid var(--border);
              border-radius: var(--radius-lg); }}
  </style>
</head>
<body>
  <div class="card"><h3>Getting Started with Typst</h3><p>An introduction to the modern typesetting system.</p></div>
  <div class="row">
    <button class="btn btn-primary" type="button">Subscribe</button>
    <button class="btn btn-secondary" type="button">Read more</button>
  </div>
  <div class="row">
    <input type="text" value="Search posts" aria-label="Search posts">
    <span class="tag">tutorial</span><span class="tag">wiki</span>
  </div>
  <div class="panel"></div>
<script src="/static/components.js" defer></script>
</body>
</html>"#
    )
}

/// Shape and Buttons preview: the saved Shape preset's corners and the saved
/// Buttons depth and border, on cards, buttons, fields, tags and panels.
async fn chrome_fixture(state: &AppState, title: &str) -> Result<Response, ApiError> {
    let shape = saved_config(state, "shape").await?;
    let buttons = saved_config(state, "buttons").await?;
    let (radius, radius_sm, radius_lg) = shape_radii(&shape["preset"]);
    let vars = format!(
        "--radius: {radius}; --radius-sm: {radius_sm}; --radius-lg: {radius_lg}; \
         --btn-shadow: {}; --btn-border: {};",
        button_shadow(&buttons["depth"]),
        chrome_border(&buttons["borders"]),
    );
    html_response(chrome_page(title, &vars))
}
