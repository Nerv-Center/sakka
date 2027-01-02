//! API modules, route registration and shared host utility entry points.

use crate::serve::AppState;
#[cfg(test)]
use axum::{Router, http::StatusCode, response::IntoResponse};
use std::sync::Arc;

#[cfg(test)]
mod private_space_authority_tests;

mod errors;
mod mutation;
mod network_boundary;
mod request_auth;
mod request_policy;
mod web_config;
pub(crate) mod web_host;
pub use errors::ApiError;
pub use network_boundary::ClientIp;
#[cfg(test)]
pub(crate) use network_boundary::apply_global_limits;
use network_boundary::{AUTH_BURST, RealClientIp, WRITE_BURST, effective_burst};
#[cfg(test)]
use network_boundary::{DEV_MODE_BURST, is_local_bypass};
pub(crate) use network_boundary::{RequestOrigin, names_this_machine, request_origin};
#[cfg(test)]
pub(crate) use network_boundary::{
    local_peer, local_router, origin_from, origin_unknown, router_from,
};
use request_auth::unauthorized_response;
pub(super) use request_auth::{bearer_token, presented_credential_hash};
pub(crate) use request_policy::require_admin;
pub(crate) use request_policy::{
    begin_content_write, begin_content_write_for_spaces, require_any_space_writer,
    require_content_creator, require_owner_or_admin, require_space_admin, require_space_write,
};
#[cfg(test)]
mod rate_limit_burst_tests;

pub mod access;
pub mod addons;
pub mod api_tokens_handler;
pub mod audit_handler;
pub mod auth;
pub mod auth_core;
mod auth_quota;
pub mod baitai_admin_handler;
#[cfg(feature = "serve")]
pub mod baitai_client;
pub mod baitai_control_handler;
pub mod baitai_handler;
pub mod baitai_submit;
pub mod build_handler;
pub mod bundles;
pub mod categories;
pub mod client_ip;
pub mod components;
pub mod crawlers_handler;
mod csrf;
mod encoding_handler;
pub mod firewall_handler;
pub mod git_handler;
pub mod git_remotes_handler;
pub(crate) mod health_handler;
pub mod home_portal;
pub mod honeypot_handler;
#[cfg(feature = "serve")]
pub(crate) mod hub_jobs;
mod instance_token;
pub mod investigations;
pub mod invitations_handler;
pub mod layout;
pub mod lib_handler;
pub mod logs_handler;
pub mod lsp;
pub mod media;
pub mod media_cap_handler;
pub mod media_config;
pub mod oidc;
pub mod operator_access;
pub mod packages;
pub mod pages_handler;
pub mod pagination;
pub mod password_handler;
pub mod permissions_handler;
mod policy;
pub mod post_access_handler;
pub mod post_contributors_handler;
pub mod post_documents;
pub mod post_shares_handler;
pub mod posts;
pub mod preview_handler;
pub mod profile_handler;
pub mod remix_handler;
pub mod responses;
mod rest_of_body;
mod routes;
pub mod section_types;
pub mod settings;
pub mod settings_manifest;
pub mod settings_scoped;
pub mod snippets;
pub mod space_customization_policy_handler;
pub mod space_invite_policy_handler;
pub mod space_navigation;
pub mod space_pages;
pub mod space_portals;
pub mod space_role_handler;
pub mod spaces;
pub mod stats;
pub mod table_sources;
pub mod tag_lists;
pub mod tags;
pub mod theme_assignments_handler;
pub mod theme_configs_handler;
pub mod themes;
pub mod totp_handler;
pub mod trash;
pub mod upload_allowance_handler;
pub mod user_profile_handler;
pub mod users_handler;
pub mod webauthn_handler;
pub(crate) mod write_authority;
pub(crate) use routes::protected_router;
#[cfg(test)]
pub use routes::router;
pub(crate) use web_config::{
    REQUEST_TIMEOUT, ROUTE_TIMEOUT, STORAGE_ROUTE_TIMEOUT, UPLOAD_ROUTE_TIMEOUT, general_limit,
    route_timeout,
};
mod schema_export;

type ApiState = Arc<AppState>;

async fn space_remote(pool: &sakka_db::Pool, space: &str) -> Option<String> {
    match sakka_db::spaces::get(pool, space).await {
        Ok(row) => row.and_then(|row| row.git_remote),
        Err(error) => {
            tracing::warn!(%space, %error, "could not look up the space mirror");
            None
        }
    }
}

/// Submit mirror work before answering. The worker takes its own project lease.
pub(crate) async fn commit_for_space(
    state: &AppState,
    space_slug: &str,
    changed_files: Vec<String>,
    message: String,
) {
    if let Some(codename) = space_remote(&state.pool, space_slug).await {
        state
            .commit_queue
            .commit_to_codename_fire_and_forget(codename, changed_files, message);
    }
}

/// Upgrades and fixtures need the mirror to be ready before they continue.
pub(crate) async fn commit_to_space(
    pool: &sakka_db::Pool,
    queue: &sakka_git::CommitQueue,
    space_slug: &str,
    changed_files: Vec<String>,
    message: String,
) {
    if let Some(codename) = space_remote(pool, space_slug).await {
        queue
            .commit_to_codename(codename, changed_files, message)
            .await;
    }
}

/// Build the federation-style identity for a local user.  The host part is
/// lowercased per RFC-ish normalization; the local part (username) is kept
/// case-sensitive.  An empty/whitespace-only host falls back to "localhost".
pub(crate) fn local_identity(username: &str, host: &str) -> String {
    let trimmed = host.trim();
    let h = if trimmed.is_empty() {
        "localhost".to_string()
    } else {
        trimmed.to_lowercase()
    };
    format!("{}@{}", username, h)
}

/// Validate that a string is a plausible media filename (e.g. `photo.jpg`
/// or `space/photo.jpg`).  Rejects empty strings, path traversal, null
/// bytes, and values that lack a file extension — which catches emoji,
/// random unicode, and other non-path data that would produce broken
/// `/media/…` URLs and potential injection vectors.
///
/// Delegates the character-level check to
/// `settings_manifest::is_safe_media_filename` — the settings manifest's
/// `cover`/`cover_video` (space scope) validate hook needs the identical
/// check, and that module is deliberately dependency-free (no axum/
/// `ApiError`), so the pure predicate lives there and this is a thin
/// `ApiError`-flavored wrapper around it rather than two independently
/// -maintained copies of a path-traversal check.
pub(crate) fn validate_media_filename(s: &str) -> Result<(), ApiError> {
    if !settings_manifest::is_safe_media_filename(s) {
        return Err(ApiError::bad_request(format!(
            "Invalid media filename: '{s}'"
        )));
    }
    Ok(())
}

/// A card/section style key is a CSS class fragment and a TOML key — restrict to
/// a safe identifier so it can't break either surface or escape the theme dir.
/// Used for both `[cards.<key>]` and `[sections.<key>]`.
pub(crate) fn validate_style_key(s: &str) -> Result<(), ApiError> {
    if s.is_empty()
        || s.len() > 64
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ApiError::bad_request(format!("Invalid style key: '{s}'")));
    }
    Ok(())
}

/// Reject path segments that could escape the content directory, and on
/// Windows the ones that would open a device or another entry.
pub(crate) fn validate_slug(s: &str) -> Result<(), ApiError> {
    use sakka_content::identifier::{RESERVED_NAME, is_device_name, is_file_name};
    if is_file_name(s) {
        return Ok(());
    }
    Err(ApiError::bad_request(if is_device_name(s) {
        RESERVED_NAME.to_owned()
    } else {
        format!("Invalid path segment: '{s}'")
    }))
}

/// The longest name of a new theme, theme file, font or library module, in
/// bytes. A file system stores [`sakka_content::identifier::MAX_FILE_NAME_LEN`];
/// the rest is for the extensions added to a name.
const MAX_NEW_FILE_NAME_LEN: usize = 200;

/// Refuse a name for a new theme, theme file, font or library module that
/// Windows would open as something else, or that is too long to store with an
/// extension. Themes and modules are copied between systems, so this holds on
/// every host.
pub(crate) fn validate_new_file_name(s: &str) -> Result<(), ApiError> {
    use sakka_content::identifier::{RESERVED_NAME, is_device_name, is_windows_alias};
    if s.len() > MAX_NEW_FILE_NAME_LEN {
        return Err(ApiError::bad_request("Name is too long"));
    }
    validate_slug(s)?;
    if is_device_name(s) {
        return Err(ApiError::bad_request(RESERVED_NAME));
    }
    if is_windows_alias(s) {
        return Err(ApiError::bad_request(format!(
            "Invalid path segment: '{s}'"
        )));
    }
    Ok(())
}

/// Refuse a slug the site build would reject. Every write that sets or
/// changes an address calls this; requests naming an address that already
/// exists keep [`validate_slug`], so content stored before this check can
/// still be edited, renamed and deleted.
pub(crate) fn validate_new_slug(s: &str) -> Result<(), ApiError> {
    validate_new_address_part("Slug", s)
}

/// [`validate_new_slug`] for any part of a new address, named in the error:
/// "Category must be at most 96 characters".
pub(crate) fn validate_new_address_part(part: &'static str, s: &str) -> Result<(), ApiError> {
    use sakka_content::identifier::{AddressError, check_address_part};
    validate_slug(s)?;
    check_address_part(s)
        .map_err(|error| ApiError::bad_request(AddressError { part, error }.to_string()))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod admin_read_auth_tests;
#[cfg(test)]
mod admission_attacks;
#[cfg(test)]
mod audit_lock_order_tests;
#[cfg(test)]
mod audit_write_tests;
#[cfg(test)]
mod auth_enforcement;
#[cfg(test)]
mod backlink_security_test;
#[cfg(test)]
mod capability_matrix_test;
#[cfg(test)]
mod captured_worlds;
#[cfg(test)]
mod confidentiality_tests;
#[cfg(test)]
mod content_write_revocation_tests;
#[cfg(test)]
mod cookie_tossing_tests;
#[cfg(test)]
mod csrf_http_tests;
#[cfg(test)]
mod editor_read_auth_tests;
#[cfg(test)]
mod job_authority_attacks;
#[cfg(test)]
mod password_revocation_tests;
#[cfg(test)]
mod path_names;
#[cfg(test)]
mod rbac_http_test;
#[cfg(test)]
mod read_access_walk;
#[cfg(test)]
mod resource_bounds;
#[cfg(test)]
mod route_class_attacks;
#[cfg(test)]
mod write_after_revocation;

#[cfg(test)]
mod local_identity_tests;

#[cfg(test)]
mod crawler_http_tests;

#[cfg(test)]
mod crawler_observation_tests;

#[cfg(test)]
mod encoding_http_tests;
