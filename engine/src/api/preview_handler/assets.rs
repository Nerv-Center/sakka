//! Short-lived theme assets for opaque editor previews. Public builds omit
//! unassigned themes; a preview token grants only one requested theme.

use std::path::{Component, Path as FsPath};
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::api::ApiError;
use crate::api::access::SpaceRole;
use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::lookup_preview;

const MAX_ASSET_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct ThemeAssets {
    pub theme: String,
    pub base_url: String,
    pub directory: Arc<tempfile::TempDir>,
}

pub(super) async fn prepare_theme_assets(
    state: &AppState,
    user: &AuthUser,
    theme: &str,
    sources: Arc<crate::mutation_store::ReadGate>,
) -> Result<Option<ThemeAssets>, ApiError> {
    crate::api::validate_slug(theme)?;
    if !can_preview_theme(state, user, theme).await? {
        return Err(ApiError::forbidden("Theme preview is not available"));
    }
    Ok(Some(build_theme_assets(state, theme, sources).await?))
}

pub(super) async fn build_theme_assets(
    state: &AppState,
    theme: &str,
    sources: Arc<crate::mutation_store::ReadGate>,
) -> Result<ThemeAssets, ApiError> {
    crate::api::validate_slug(theme)?;
    let directory = tempfile::Builder::new()
        .prefix("sakka-theme-preview-")
        .tempdir()
        .map_err(|error| ApiError::internal(format!("Theme preview storage failed: {error}")))?;
    crate::builder::build_preview_theme_assets(
        &state.project_dir,
        &state.pool,
        theme,
        directory.path(),
        sources.clone(),
    )
    .await
    .map_err(|error| ApiError::internal(format!("Theme preview assets failed: {error}")))?;
    if !directory.path().join("static/themes").join(theme).is_dir() {
        return Err(ApiError::not_found("Theme preview assets are unavailable"));
    }
    let base_url = crate::site_config::load(&state.project_dir)
        .await
        .map_err(|error| {
            ApiError::internal(format!("Theme preview configuration failed: {error}"))
        })?
        .base_url;
    Ok(ThemeAssets {
        theme: theme.to_owned(),
        base_url,
        directory: Arc::new(directory),
    })
}

/// Change only a URL value that begins with this theme's local public path.
/// An external URL may contain the same path in its query or path; rewriting a
/// substring there would send the short-lived preview token to that host.
pub(super) fn rewrite_theme_url_value(value: &str, assets: &ThemeAssets, token: &str) -> String {
    let relative = format!("/static/themes/{}/", assets.theme);
    let configured = format!("{}{relative}", assets.base_url);
    let normalized = format!("{}{relative}", assets.base_url.trim_end_matches('/'));
    let replacement = format!("/api/preview/assets/{token}/{}/", assets.theme);
    for original in [&configured, &normalized, &relative] {
        if let Some(rest) = value.strip_prefix(original.as_str()) {
            return format!("{replacement}{rest}");
        }
    }
    value.to_owned()
}

/// Rewrite quoted URL values and CSS url(...) values as complete values. This
/// also handles local theme paths in JavaScript strings without touching an
/// external URL that merely contains the same path later in the string.
pub(super) fn rewrite_theme_urls(text: &str, assets: &ThemeAssets, token: &str) -> String {
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes
            .get(index..index + 4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"url("))
        {
            let start = index + 4;
            let mut end = start;
            let mut quote = None;
            while end < bytes.len() {
                if quote.is_some() && bytes[end] == b'\\' {
                    end = (end + 2).min(bytes.len());
                    continue;
                }
                if let Some(expected) = quote {
                    if bytes[end] == expected {
                        quote = None;
                    }
                } else if matches!(bytes[end], b'\'' | b'"') {
                    quote = Some(bytes[end]);
                } else if bytes[end] == b')' {
                    break;
                }
                end += 1;
            }
            if end < bytes.len() {
                let inner = &text[start..end];
                let trimmed_start = inner.trim_start();
                let leading = inner.len() - trimmed_start.len();
                let trimmed = trimmed_start.trim_end();
                let trailing = leading + trimmed.len();
                let rewritten = if trimmed.len() >= 2
                    && matches!(trimmed.as_bytes()[0], b'\'' | b'"')
                    && trimmed.as_bytes()[0] == trimmed.as_bytes()[trimmed.len() - 1]
                {
                    let quoted = &trimmed[1..trimmed.len() - 1];
                    format!(
                        "{}{}{}",
                        &trimmed[..1],
                        rewrite_theme_url_value(quoted, assets, token),
                        &trimmed[trimmed.len() - 1..]
                    )
                } else {
                    rewrite_theme_url_value(trimmed, assets, token)
                };
                output.push_str(&text[index..start]);
                output.push_str(&inner[..leading]);
                output.push_str(&rewritten);
                output.push_str(&inner[trailing..]);
                output.push(')');
                index = end + 1;
                continue;
            }
        }
        if matches!(bytes[index], b'\'' | b'"')
            && !(bytes[index] == b'\'' && index > 0 && bytes[index - 1].is_ascii_alphanumeric())
        {
            let quote = bytes[index];
            let mut end = index + 1;
            while end < bytes.len() {
                if bytes[end] == b'\\' {
                    end = (end + 2).min(bytes.len());
                    continue;
                }
                if bytes[end] == quote {
                    break;
                }
                end += 1;
            }
            if end < bytes.len() {
                output.push(quote as char);
                output.push_str(&rewrite_theme_url_value(
                    &text[index + 1..end],
                    assets,
                    token,
                ));
                output.push(quote as char);
                index = end + 1;
                continue;
            }
        }
        let ch = text[index..].chars().next().expect("valid UTF-8 text");
        output.push(ch);
        index += ch.len_utf8();
    }
    output
}

async fn can_preview_theme(
    state: &AppState,
    user: &AuthUser,
    theme: &str,
) -> Result<bool, ApiError> {
    if user.role == "admin" {
        return Ok(true);
    }
    let permissions = sakka_db::permissions::list_for_user(&state.pool, user.id).await?;
    for permission in permissions {
        let Some(role) = SpaceRole::from_str(&permission.role) else {
            continue;
        };
        // A space role grants access only to the theme actually used by that
        // space. A space-admin may customize their space, but that does not
        // grant access to every unpublished theme's preview assets.
        let scope = format!("space.{}", permission.space_slug);
        if role.at_least(SpaceRole::Author)
            && crate::site_themes::scope_theme(&state.pool, &state.project_dir, &scope)
                .await
                .ok()
                .as_deref()
                == Some(theme)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Serve one file from the theme named by a live preview token.
pub async fn get_preview_asset(
    State(state): State<Arc<AppState>>,
    Path((token, theme, path)): Path<(String, String, String)>,
) -> Response {
    let Some(entry) = lookup_preview(&state, &token).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(assets) = entry.assets else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if assets.theme != theme || path.len() > 1024 {
        return StatusCode::NOT_FOUND.into_response();
    }
    let relative = FsPath::new(&path);
    if !relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let file = assets
        .directory
        .path()
        .join("static/themes")
        .join(&theme)
        .join(relative);
    let Ok(metadata) = tokio::fs::symlink_metadata(&file).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return StatusCode::NOT_FOUND.into_response();
    }
    if metadata.len() > MAX_ASSET_BYTES {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    let Ok(bytes) = tokio::fs::read(&file).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let bytes = if matches!(
        file.extension().and_then(|ext| ext.to_str()),
        Some("css" | "js")
    ) {
        match String::from_utf8(bytes) {
            Ok(text) => rewrite_theme_urls(&text, &assets, &token).into_bytes(),
            Err(error) => error.into_bytes(),
        }
    } else {
        bytes
    };
    let content_type = mime_guess::from_path(&file).first_or_octet_stream();
    (
        [
            (header::CONTENT_TYPE, content_type.as_ref()),
            (header::CACHE_CONTROL, "no-store"),
            (
                axum::http::HeaderName::from_static("referrer-policy"),
                "no-referrer",
            ),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; sandbox; object-src 'none'",
            ),
        ],
        bytes,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn space_admin_cannot_preview_an_unassigned_theme() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = \"Preview test\"\nbase_url = \"http://localhost\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(tmp.path().join("themes/assigned")).unwrap();
        std::fs::create_dir_all(tmp.path().join("themes/unpublished")).unwrap();

        let pool = sakka_db::test_support::pool().await;
        let user_id = sakka_db::users::create(
            &pool,
            "space-admin",
            "unused-password-hash",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&pool, user_id, "owned-space", "space-admin")
            .await
            .unwrap();
        sakka_db::theme_assignments::set(&pool, "space.owned-space", "assigned")
            .await
            .unwrap();
        // No instance token in development mode: only the request without a
        // credential acts as the administrator, not an account that signed in.
        let mut state = crate::serve::test_app_state(tmp.path(), pool).await;
        state.api_token_hash = None;
        state.dev_mode = true;
        let user = AuthUser {
            id: user_id,
            role: "user".into(),
            username: "space-admin".into(),
        };

        assert!(can_preview_theme(&state, &user, "assigned").await.unwrap());
        assert!(
            !can_preview_theme(&state, &user, "unpublished")
                .await
                .unwrap(),
            "space customization must not expose another theme's private assets"
        );
    }

    #[test]
    fn rewrite_keeps_external_urls_even_with_embedded_local_paths() {
        let assets = ThemeAssets {
            theme: "unpublished".into(),
            base_url: "https://site.example".into(),
            directory: Arc::new(tempfile::TempDir::new().unwrap()),
        };
        let html = r#"<img src="https://attacker.invalid/?next='/static/themes/unpublished/image.svg'">
<link href="/static/themes/unpublished/style.css">
<script src="https://site.example/static/themes/unpublished/theme.js"></script>"#;
        let rewritten = rewrite_theme_urls(html, &assets, "proof-token");
        assert!(
            rewritten
                .contains("https://attacker.invalid/?next='/static/themes/unpublished/image.svg'")
        );
        assert!(!rewritten.contains("attacker.invalid/api/preview"));
        assert!(
            rewritten.contains("href=\"/api/preview/assets/proof-token/unpublished/style.css\"")
        );
        assert!(rewritten.contains("src=\"/api/preview/assets/proof-token/unpublished/theme.js\""));

        let css = ".local{background:url(/static/themes/unpublished/image.svg)}
            .remote{background:url(https://attacker.invalid/static/themes/unpublished/image.svg)}";
        let rewritten = rewrite_theme_urls(css, &assets, "proof-token");
        assert!(rewritten.contains("url(/api/preview/assets/proof-token/unpublished/image.svg)"));
        assert!(
            rewritten.contains("url(https://attacker.invalid/static/themes/unpublished/image.svg)")
        );
    }
}
