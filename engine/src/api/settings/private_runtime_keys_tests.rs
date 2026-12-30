use super::tests_support::bearer_for;
use super::*;
use crate::api::settings_scoped::{SecretBody, patch_instance_settings, put_instance_secret};
use axum::extract::Path;
use axum::http::HeaderMap;

/// Seed through the real scoped write paths — `patch_instance_settings`
/// for the plain runtime key, `put_instance_secret` for the true secret
/// — rather than poking the KV store directly, so this module proves
/// `get_settings`' filtering holds for values written the way an admin
/// actually writes them (the production replacements for the deleted
/// `UpdateSettings`/`update_settings`).
async fn seeded_state(tmp: &std::path::Path) -> Arc<AppState> {
    let state = crate::api::posts::tests::make_state(tmp).await;
    std::fs::write(
        state.project_dir.join("sakka.toml"),
        br#"
title = "Test"
base_url = "http://localhost"
"#,
    )
    .unwrap();

    let mut patch = serde_json::Map::new();
    patch.insert("registration_open".to_string(), serde_json::json!(false));
    let _ = patch_instance_settings(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        axum::extract::State(state.clone()),
        Extension(operator_auth(&state).await),
        Json(patch),
    )
    .await
    .unwrap();
    let _ = put_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        axum::extract::State(state.clone()),
        Extension(operator_auth(&state).await),
        Path("security.abuseipdb_key".to_string()),
        Json(SecretBody {
            value: "s3cret".to_string(),
        }),
    )
    .await
    .unwrap();

    state
}

#[tokio::test]
async fn anon_and_non_admin_do_not_see_private_keys() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = seeded_state(tmp.path()).await;

    let anon = get_settings(
        axum::extract::State(state.clone()),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    assert!(
        !anon.0.runtime_settings.contains_key("registration_open"),
        "anon must not see registration policy"
    );

    let headers = bearer_for(&state, "plain-user", sakka_db::users::Role::User).await;
    let user = get_settings(
        axum::extract::State(state),
        headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    assert!(
        !user.0.runtime_settings.contains_key("registration_open"),
        "non-admin must not see registration policy"
    );
}

#[tokio::test]
async fn admin_sees_private_keys_but_never_secrets() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = seeded_state(tmp.path()).await;

    let headers = bearer_for(&state, "the-admin", sakka_db::users::Role::Admin).await;
    let resp = get_settings(
        axum::extract::State(state),
        headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();

    assert_eq!(
        resp.0
            .runtime_settings
            .get("registration_open")
            .map(String::as_str),
        Some("false"),
        "admin must read the registration policy back",
    );
    assert!(
        !resp
            .0
            .runtime_settings
            .contains_key("security.abuseipdb_key"),
        "secrets stay write-only even for admins"
    );
}

/// `security.mac_config` regression, public-strip side: moving this key
/// off `Secret` onto `AdminPrivate` (so an admin can finally read the
/// policy back — see `settings_scoped.rs`'s `http_tests` module,
/// `admin_reads_reflect_a_stored_custom_mac_config_not_defaults`) must
/// not also make it visible to anonymous or non-admin callers. The
/// runtime settings map gets exactly the same treatment as
/// `registration_open` above — present for an admin, absent for everyone else.
#[tokio::test]
async fn anon_and_non_admin_do_not_see_mac_config() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    std::fs::write(
        state.project_dir.join("sakka.toml"),
        br#"
title = "Test"
base_url = "http://localhost"
"#,
    )
    .unwrap();

    let mut patch = serde_json::Map::new();
    patch.insert(
        "security.mac_config".to_string(),
        serde_json::json!(r#"{"roles":{"admin":{"wan":{"allowed":true,"mfa":"required"}}}}"#),
    );
    let _ = patch_instance_settings(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        axum::extract::State(state.clone()),
        Extension(operator_auth(&state).await),
        Json(patch),
    )
    .await
    .unwrap();

    let anon = get_settings(
        axum::extract::State(state.clone()),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    assert!(
        !anon.0.runtime_settings.contains_key("security.mac_config"),
        "anon must not see the MAC access-control policy"
    );

    let headers = bearer_for(&state, "plain-user-mac", sakka_db::users::Role::User).await;
    let user = get_settings(
        axum::extract::State(state),
        headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    assert!(
        !user.0.runtime_settings.contains_key("security.mac_config"),
        "non-admin must not see the MAC access-control policy"
    );
}

/// Firewall posture regression: `security.ip_reputation_enabled`,
/// `security.ip_reputation_threshold`, `security.block_tor`,
/// `security.block_vpn`, `security.crowdsec_url` (the internal CrowdSec
/// LAPI endpoint), and `geoip.mmdb_path`/`geoip.blocked_countries`/
/// `geoip.allowed_countries` used to fall through `filter_secret_keys`
/// unfiltered — an anonymous `GET /api/settings` disclosed which
/// firewall layers are armed, at what threshold, and the GeoIP
/// database's host filesystem path (the same leak class
/// `project_root_uri_tests` pins for the project directory). Same
/// treatment as `registration_open`/`security.mac_config` above: present
/// for an admin (the DashboardTab/AutomatedTab/IntegrationsSettings
/// pages read them back through this exact endpoint), absent for
/// anon/non-admin.
#[tokio::test]
async fn anon_and_non_admin_do_not_see_reputation_or_geoip_posture() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    std::fs::write(
        state.project_dir.join("sakka.toml"),
        br#"
title = "Test"
base_url = "http://localhost"
"#,
    )
    .unwrap();

    let mut patch = serde_json::Map::new();
    patch.insert(
        "security.ip_reputation_enabled".to_string(),
        serde_json::json!(true),
    );
    patch.insert(
        "security.ip_reputation_threshold".to_string(),
        serde_json::json!(80),
    );
    patch.insert(
        "security.crowdsec_url".to_string(),
        serde_json::json!("http://crowdsec.internal:8080"),
    );
    patch.insert("security.block_tor".to_string(), serde_json::json!(true));
    patch.insert("security.block_vpn".to_string(), serde_json::json!(true));
    patch.insert(
        "geoip.mmdb_path".to_string(),
        serde_json::json!("/var/lib/sakka/GeoLite2-Country.mmdb"),
    );
    patch.insert(
        "geoip.blocked_countries".to_string(),
        serde_json::json!("RU,CN"),
    );
    patch.insert(
        "geoip.allowed_countries".to_string(),
        serde_json::json!("US,CA"),
    );
    let _ = patch_instance_settings(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        axum::extract::State(state.clone()),
        Extension(operator_auth(&state).await),
        Json(patch),
    )
    .await
    .unwrap();

    const ADDED_KEYS: &[&str] = &[
        "security.ip_reputation_enabled",
        "security.ip_reputation_threshold",
        "security.block_tor",
        "security.block_vpn",
        "security.crowdsec_url",
        "geoip.mmdb_path",
        "geoip.blocked_countries",
        "geoip.allowed_countries",
    ];

    let anon = get_settings(
        axum::extract::State(state.clone()),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    for key in ADDED_KEYS {
        assert!(
            !anon.0.runtime_settings.contains_key(*key),
            "anon must not see firewall posture key '{key}'"
        );
    }

    let headers = bearer_for(&state, "plain-user-reputation", sakka_db::users::Role::User).await;
    let user = get_settings(
        axum::extract::State(state.clone()),
        headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    for key in ADDED_KEYS {
        assert!(
            !user.0.runtime_settings.contains_key(*key),
            "non-admin must not see firewall posture key '{key}'"
        );
    }

    let admin_headers =
        bearer_for(&state, "the-admin-reputation", sakka_db::users::Role::Admin).await;
    let admin = get_settings(
        axum::extract::State(state),
        admin_headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    assert_eq!(
        admin
            .0
            .runtime_settings
            .get("security.ip_reputation_enabled")
            .map(String::as_str),
        Some("true"),
        "admin must read the reputation master switch back"
    );
    assert_eq!(
        admin
            .0
            .runtime_settings
            .get("security.ip_reputation_threshold")
            .map(String::as_str),
        Some("80"),
        "admin must read the reputation threshold back"
    );
    assert_eq!(
        admin
            .0
            .runtime_settings
            .get("security.crowdsec_url")
            .map(String::as_str),
        Some("http://crowdsec.internal:8080"),
        "admin must read the CrowdSec LAPI URL back"
    );
    assert_eq!(
        admin
            .0
            .runtime_settings
            .get("security.block_tor")
            .map(String::as_str),
        Some("true"),
        "admin must read the Tor-blocking flag back"
    );
    assert_eq!(
        admin
            .0
            .runtime_settings
            .get("security.block_vpn")
            .map(String::as_str),
        Some("true"),
        "admin must read the VPN-blocking flag back"
    );
    assert_eq!(
        admin
            .0
            .runtime_settings
            .get("geoip.mmdb_path")
            .map(String::as_str),
        Some("/var/lib/sakka/GeoLite2-Country.mmdb"),
        "admin must read the GeoIP database path back"
    );
    assert_eq!(
        admin
            .0
            .runtime_settings
            .get("geoip.blocked_countries")
            .map(String::as_str),
        Some("RU,CN"),
        "admin must read the blocked-countries list back"
    );
    assert_eq!(
        admin
            .0
            .runtime_settings
            .get("geoip.allowed_countries")
            .map(String::as_str),
        Some("US,CA"),
        "admin must read the allowed-countries list back"
    );
}

/// In dev mode every request already acts as the __dev__ admin on the
/// write paths, so the anonymous read path returns the operational keys
/// too (the settings UI must echo what it can write) — secrets stay
/// stripped regardless.
#[tokio::test]
async fn dev_mode_anon_reads_private_keys_but_never_secrets() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut app = crate::serve::test_app_state(tmp.path(), pool).await;
    app.dev_mode = true;
    let state = Arc::new(app);
    std::fs::write(
        state.project_dir.join("sakka.toml"),
        br#"
title = "Test"
base_url = "http://localhost"
"#,
    )
    .unwrap();

    let mut patch = serde_json::Map::new();
    patch.insert("registration_open".to_string(), serde_json::json!(true));
    let _ = patch_instance_settings(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        axum::extract::State(state.clone()),
        Extension(operator_auth(&state).await),
        Json(patch),
    )
    .await
    .unwrap();
    let _ = put_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        axum::extract::State(state.clone()),
        Extension(operator_auth(&state).await),
        Path("security.abuseipdb_key".to_string()),
        Json(SecretBody {
            value: "s3cret".to_string(),
        }),
    )
    .await
    .unwrap();

    let resp = get_settings(
        axum::extract::State(state),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    assert_eq!(
        resp.0
            .runtime_settings
            .get("registration_open")
            .map(String::as_str),
        Some("true"),
        "dev mode: anonymous (== __dev__ admin) reads the policy back",
    );
    assert!(
        !resp
            .0
            .runtime_settings
            .contains_key("security.abuseipdb_key"),
        "secrets stay stripped even in dev mode"
    );
}

/// On a server without an instance token, only the request without a credential
/// acts as the administrator. An account that signed in reads what it reads on
/// any other server.
#[tokio::test]
async fn a_signed_in_account_reads_no_admin_settings_on_a_server_without_a_token() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(tmp.path().join("themes/unpublished")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::settings::set(&pool, "registration_open", "true")
        .await
        .unwrap();
    let mut app = crate::serve::test_app_state(tmp.path(), pool).await;
    app.api_token_hash = None;
    app.dev_mode = true;
    let state = Arc::new(app);
    let signed_in = bearer_for(&state, "plain-user", sakka_db::users::Role::User).await;
    for (headers, admin) in [(HeaderMap::new(), true), (signed_in, false)] {
        let Json(reply) = get_settings(
            axum::extract::State(state.clone()),
            headers,
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        )
        .await
        .unwrap();
        let private = reply.runtime_settings.contains_key("registration_open");
        assert_eq!(private, admin, "runtime settings");
        assert_eq!(!reply.themes.is_empty(), admin, "themes");
        assert_eq!(reply.project_root_uri.is_some(), admin, "project path");
    }
}

/// `dev_mode` must never widen the settings read path on its
/// own. With a real API
/// token configured (so this is NOT the tokenless local-dev UX) and dev mode
/// still switched on, anonymous callers used to receive the configured
/// private operational keys. Only an authenticated admin (role admin,
/// id != 0) may see them. Secret provider keys stay filtered for everyone.
#[tokio::test]
async fn dev_mode_alone_never_discloses_private_runtime_keys() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut app = crate::serve::test_app_state(tmp.path(), pool).await;
    std::fs::write(
        app.project_dir.join("sakka.toml"),
        br#"
title = "Test"
base_url = "http://localhost"
"#,
    )
    .unwrap();
    // The leak scenario: a token IS configured, but dev_mode is still on.
    app.dev_mode = true;
    app.api_token_hash = Some("deadbeefcafebabe0123456789abcdef".to_string());
    let state = Arc::new(app);

    // Seed the keys through the real admin write paths.
    let mut patch = serde_json::Map::new();
    patch.insert("registration_open".to_string(), serde_json::json!(true));
    patch.insert(
        "security.mac_config".to_string(),
        serde_json::json!(r#"{"roles":{"admin":{"wan":{"allowed":true,"mfa":"required"}}}}"#),
    );
    let _ = patch_instance_settings(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        axum::extract::State(state.clone()),
        Extension(operator_auth(&state).await),
        Json(patch),
    )
    .await
    .unwrap();
    let _ = put_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        axum::extract::State(state.clone()),
        Extension(operator_auth(&state).await),
        Path("security.abuseipdb_key".to_string()),
        Json(SecretBody {
            value: "s3cret".to_string(),
        }),
    )
    .await
    .unwrap();

    // Anonymous caller with dev_mode on and a token configured: nothing.
    let anon = get_settings(
        axum::extract::State(state.clone()),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    assert!(
        anon.0.runtime_settings.is_empty(),
        "dev_mode leaked runtime settings to an anonymous caller despite a configured API token"
    );

    // An authenticated admin (id != 0) still reads the private keys back.
    let headers = bearer_for(&state, "fc-admin", sakka_db::users::Role::Admin).await;
    let admin = get_settings(
        axum::extract::State(state.clone()),
        headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();
    assert_eq!(
        admin
            .0
            .runtime_settings
            .get("registration_open")
            .map(String::as_str),
        Some("true"),
        "admin must still read the registration policy back"
    );
    assert!(
        admin.0.runtime_settings.contains_key("security.mac_config"),
        "admin must still read the MAC policy back"
    );
    assert!(
        !admin
            .0
            .runtime_settings
            .contains_key("security.abuseipdb_key"),
        "secrets stay write-only even for admins"
    );
}

async fn operator_auth(state: &Arc<AppState>) -> crate::api::auth::AuthUser {
    let id = match sakka_db::users::find_by_username(&state.pool, "fixture-operator")
        .await
        .unwrap()
    {
        Some(user) => user.id,
        None => sakka_db::users::create(
            &state.pool,
            "fixture-operator",
            "test-hash",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap(),
    };
    sakka_db::operators::grant(&state.pool, id).await.unwrap();
    crate::api::auth::AuthUser {
        id,
        username: "fixture-operator".into(),
        role: "admin".into(),
    }
}
