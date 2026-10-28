//! `PATCH /api/settings/instance` refuses values the settings manifest
//! rejects: a 400 that names the key, and nothing stored.

use super::*;

/// PATCH one instance key as an admin and return the rejection.
async fn patch_rejected(state: &Arc<AppState>, key: &str, value: serde_json::Value) -> ApiError {
    match patch_instance_settings(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state.clone()),
        Extension(admin_auth()),
        Json(patch_body(&[(key, value.clone())])),
    )
    .await
    {
        Ok(_) => panic!("PATCH {key} = {value} was accepted; expected a 400"),
        Err(err) => err,
    }
}

/// Self-registered accounts are always regular users, so the old
/// `default_role` setting is gone: writing it is refused like any other
/// unknown key.
#[tokio::test]
async fn patch_refuses_the_removed_default_role_setting() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let err = patch_rejected(&state, "default_role", serde_json::json!("admin")).await;

    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert!(
        err.1.contains("unknown setting 'default_role'"),
        "{}",
        err.1
    );
}

const NOT_ABSOLUTE: &str = "must be an absolute URL that starts with http:// or https://";

/// The base URL prefixes every absolute link in feeds, sitemaps and social
/// cards, and startup takes the passkey relying party from it. A value that
/// is not an absolute http(s) URL with a host name, or that would break the
/// links built from it, is refused with a message the settings row shows,
/// and sakka.toml keeps its old value.
#[tokio::test]
async fn patch_refuses_a_base_url_that_is_not_an_absolute_http_url() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let before = SiteConfig::load(&state.project_dir).unwrap().base_url;

    for (value, message) in [
        ("htp//not a url", NOT_ABSOLUTE),
        ("example.com", NOT_ABSOLUTE),
        ("ftp://example.com", NOT_ABSOLUTE),
        ("http://", NOT_ABSOLUTE),
        (" https://example.com", "must not contain spaces"),
        // Startup refuses an IP-address host: passkeys need a domain.
        (
            "http://192.168.1.20:4700",
            "must use a host name, not an IP address",
        ),
        (
            "http://[::1]:4700",
            "must use a host name, not an IP address",
        ),
        // One trailing slash is dropped first; a second one would still
        // double the slash in every link built from the value.
        ("https://example.com//", "must not end with a slash"),
        (
            "https://example.com?page=2",
            "must not contain a user name, query or fragment",
        ),
        (
            "https://admin:secret@example.com",
            "must not contain a user name, query or fragment",
        ),
    ] {
        let err = patch_rejected(&state, "base_url", serde_json::json!(value)).await;
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST, "{value:?}");
        assert_eq!(err.1, format!("'base_url': {message}"), "{value:?}");
    }
    assert_eq!(
        SiteConfig::load(&state.project_dir).unwrap().base_url,
        before,
        "a refused value must not reach sakka.toml"
    );
}

/// One trailing slash is accepted: it is dropped before the URL is checked,
/// and sakka.toml stores the URL without it, because every consumer appends
/// "/path" to the value.
#[tokio::test]
async fn patch_stores_a_base_url_without_its_trailing_slash() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    for (sent, stored) in [
        ("https://example.com/", "https://example.com"),
        ("https://example.com/blog/", "https://example.com/blog"),
    ] {
        let resp = patch_instance(&state, &[("base_url", serde_json::json!(sent))]).await;
        assert_eq!(
            resp.settings.values["base_url"],
            serde_json::json!(stored),
            "{sent:?}"
        );
        let toml = std::fs::read_to_string(state.project_dir.join("sakka.toml")).unwrap();
        assert!(
            toml.contains(&format!(
                "base_url = \"{stored}\"
"
            )),
            "{sent:?}: sakka.toml must store {stored:?}:
{toml}"
        );
    }
}

/// Empty stays allowed: it is the scaffold's own value and means "not set",
/// with root-relative links and startup falling back to localhost for
/// passkeys and CORS. Absolute URLs with a port or a path still save.
#[tokio::test]
async fn patch_accepts_an_empty_or_absolute_base_url() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    for value in [
        "https://example.com",
        "http://localhost:4700",
        "https://example.com/blog",
        "",
    ] {
        let resp = patch_instance(&state, &[("base_url", serde_json::json!(value))]).await;
        assert_eq!(
            resp.settings.values["base_url"],
            serde_json::json!(value),
            "{value:?}"
        );
        assert_eq!(
            SiteConfig::load(&state.project_dir).unwrap().base_url,
            value
        );
    }
}

/// Invite links stay valid for 1 to 8760 hours (one year). Zero and
/// anything above a year are refused and the stored lifetime is kept; both
/// ends of the range save.
#[tokio::test]
async fn patch_bounds_invite_lifetime_to_one_hour_through_one_year() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    for value in [0, 8761] {
        let err = patch_rejected(&state, "invite_ttl_hours", serde_json::json!(value)).await;
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST, "{value}");
        assert_eq!(
            err.1, "'invite_ttl_hours': expected uint (1..=8760)",
            "{value}"
        );
    }
    assert_eq!(
        sakka_db::settings::invite_ttl_hours(&state.pool)
            .await
            .unwrap(),
        72,
        "a refused value must not be stored"
    );

    for value in [1, 8760] {
        let resp = patch_instance(&state, &[("invite_ttl_hours", serde_json::json!(value))]).await;
        assert_eq!(
            resp.settings.values["invite_ttl_hours"],
            serde_json::json!(value)
        );
    }
}

/// Every build loads the site default and homepage themes from `themes/`,
/// so a theme setting naming a theme without a folder is refused and the
/// stored value stays. An empty value still means unset.
#[tokio::test]
async fn patch_refuses_a_theme_setting_naming_a_missing_theme() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    std::fs::create_dir_all(state.project_dir.join("themes/harbour")).unwrap();

    for key in ["site.default_theme", "site.homepage_theme"] {
        patch_instance(&state, &[(key, serde_json::json!("harbour"))]).await;

        let err = patch_rejected(&state, key, serde_json::json!("missing")).await;
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST, "{key}");
        assert!(
            err.1.contains("Theme 'missing' does not exist"),
            "{key}: {}",
            err.1
        );
        assert_eq!(
            sakka_db::settings::get(&state.pool, key)
                .await
                .unwrap()
                .as_deref(),
            Some("harbour"),
            "{key} kept its value"
        );

        patch_instance(&state, &[(key, serde_json::json!(""))]).await;
        assert_eq!(
            sakka_db::settings::get(&state.pool, key)
                .await
                .unwrap()
                .as_deref(),
            Some(""),
            "{key} cleared"
        );
    }
}
