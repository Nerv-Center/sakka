//! Write-only secret endpoint tests.

use super::*;

// ── instance secrets (write-only) ─────────────────────────────────

#[tokio::test]
async fn put_instance_secret_sets_value_and_masks_it_in_response() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let resp = put_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state.clone()),
        Extension(admin_auth()),
        Path("security.abuseipdb_key".to_string()),
        Json(SecretBody {
            value: "sk-super-secret".to_string(),
        }),
    )
    .await
    .unwrap();

    assert!(resp.0.secrets_set.as_ref().unwrap()["security.abuseipdb_key"]);
    assert!(
        resp.0.values.get("security.abuseipdb_key").is_none(),
        "the secret value must never appear in `values`"
    );

    let stored = sakka_db::settings::get(&state.pool, "security.abuseipdb_key")
        .await
        .unwrap();
    assert_eq!(
        stored.as_deref(),
        Some("sk-super-secret"),
        "the raw KV row must equal the PUT input value exactly"
    );
}

#[tokio::test]
async fn delete_instance_secret_clears_value_and_kv_row() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "sk-to-delete")
        .await
        .unwrap();

    let resp = delete_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state.clone()),
        Extension(admin_auth()),
        Path("security.abuseipdb_key".to_string()),
    )
    .await
    .unwrap();

    assert!(!resp.0.secrets_set.as_ref().unwrap()["security.abuseipdb_key"]);
    assert!(
        sakka_db::settings::get(&state.pool, "security.abuseipdb_key")
            .await
            .unwrap()
            .is_none(),
        "the KV row must be gone after DELETE",
    );
}

#[tokio::test]
async fn put_instance_secret_non_secret_key_rejected_with_400() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let err = put_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state),
        Extension(admin_auth()),
        Path("site.title".to_string()),
        Json(SecretBody {
            value: "nope".to_string(),
        }),
    )
    .await
    .unwrap_err();

    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert!(err.1.contains("not a secret"), "{}", err.1);
}

#[tokio::test]
async fn put_instance_secret_unknown_key_404() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let err = put_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state),
        Extension(admin_auth()),
        Path("not.a.real.key".to_string()),
        Json(SecretBody {
            value: "x".to_string(),
        }),
    )
    .await
    .unwrap_err();

    assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn put_instance_secret_internal_key_rejected_with_400() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    // crawler.canary_secret is Secret + Internal: server-managed, never
    // admin-settable through any API, PUT included.
    let err = put_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state),
        Extension(admin_auth()),
        Path("crawler.canary_secret".to_string()),
        Json(SecretBody {
            value: "x".to_string(),
        }),
    )
    .await
    .unwrap_err();

    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert!(err.1.contains("not settable"), "{}", err.1);
}

/// DELETE shares `ensure_settable_secret` with PUT — one pass over the
/// same three key classes (non-secret, unknown, internal) confirms the
/// gate applies uniformly rather than only being wired up for PUT.
#[tokio::test]
async fn delete_instance_secret_non_secret_unknown_and_internal_keys_rejected() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let err = delete_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state.clone()),
        Extension(admin_auth()),
        Path("site.title".to_string()),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);

    let err = delete_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state.clone()),
        Extension(admin_auth()),
        Path("not.a.real.key".to_string()),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);

    let err = delete_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state),
        Extension(admin_auth()),
        Path("crawler.canary_secret".to_string()),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

/// `security.mac_config` moved off `Secret` onto `AdminPrivate` (see
/// `settings_manifest.rs`) — it's a policy document an admin must be able
/// to read back, not a write-only credential, so the JSON-shape check
/// that used to run here moved into the manifest's own `validate` hook,
/// reachable through the ordinary `PATCH /settings/instance` path
/// instead (see `patch_instance_settings_mac_config_round_trips_and_rejects_invalid_json`
/// below). PUT/DELETE through the secrets endpoints are no longer valid
/// for this key at all: `ensure_settable_secret` rejects any non-`Secret`
/// key uniformly, the same as it always has for e.g. `site.title`.
#[tokio::test]
async fn put_and_delete_instance_secret_reject_mac_config_as_not_a_secret() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let err = put_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state.clone()),
        Extension(admin_auth()),
        Path("security.mac_config".to_string()),
        Json(SecretBody {
            value: "{}".to_string(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert!(err.1.contains("not a secret"), "{}", err.1);

    let err = delete_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state.clone()),
        Extension(admin_auth()),
        Path("security.mac_config".to_string()),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    assert!(err.1.contains("not a secret"), "{}", err.1);

    assert!(
        sakka_db::settings::get(&state.pool, "security.mac_config")
            .await
            .unwrap()
            .is_none(),
        "a rejected PUT must not persist anything",
    );
}

/// Security invariant: walks the *entire* serialized response (not just
/// the known `values` field) so a future field added to `ScopeSettings`
/// that accidentally echoes request state would still be caught.
#[tokio::test]
async fn put_instance_secret_value_never_appears_anywhere_in_serialized_response() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let secret_value = "sk-canary-9f3a7c21-must-not-leak";

    let resp = put_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state),
        Extension(admin_auth()),
        Path("security.abuseipdb_key".to_string()),
        Json(SecretBody {
            value: secret_value.to_string(),
        }),
    )
    .await
    .unwrap();

    let serialized = serde_json::to_value(&resp.0).unwrap();
    let stringified = serde_json::to_string(&serialized).unwrap();
    assert!(
        !stringified.contains(secret_value),
        "the secret value must never appear anywhere in the serialized response: {stringified}"
    );
}

#[tokio::test]
async fn put_instance_secret_audits_the_write_without_leaking_the_value() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    let auth_user = real_admin_auth(&state).await;
    let admin_id = auth_user.id;
    let secret_value = "sk-audit-leak-check";

    let _ = put_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, auth_user.id).await,
        State(state.clone()),
        Extension(auth_user),
        Path("security.abuseipdb_key".to_string()),
        Json(SecretBody {
            value: secret_value.to_string(),
        }),
    )
    .await
    .unwrap();

    let log = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
    let entry = log.iter().find(|e| {
        e.action == sakka_db::audit::actions::SETTINGS_UPDATE && e.user_id == Some(admin_id)
    });
    assert!(
        entry.is_some(),
        "PUT must write a settings.update audit entry for the acting admin"
    );
    let entry = entry.unwrap();
    // Key names are public manifest constants, not secrets — recording
    // which key rotated improves incident attribution ("which secret
    // rotated") without disclosing the value itself.
    assert_eq!(entry.resource_type.as_deref(), Some("setting"));
    assert_eq!(entry.resource_id.as_deref(), Some("security.abuseipdb_key"));

    // Belt-and-suspenders: nothing on the row, in any field, carries the
    // secret — not just the detail/resource_id fields a narrower check
    // might think to look at.
    let row_debug = format!("{:?}", entry);
    assert!(
        !row_debug.contains(secret_value),
        "audit row must never contain the secret value: {row_debug}"
    );
}

#[tokio::test]
async fn delete_instance_secret_audits_the_write() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "sk-to-delete")
        .await
        .unwrap();
    let auth_user = real_admin_auth(&state).await;
    let admin_id = auth_user.id;

    let _ = delete_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, auth_user.id).await,
        State(state.clone()),
        Extension(auth_user),
        Path("security.abuseipdb_key".to_string()),
    )
    .await
    .unwrap();

    let log = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
    let entry = log.iter().find(|e| {
        e.action == sakka_db::audit::actions::SETTINGS_UPDATE && e.user_id == Some(admin_id)
    });
    assert!(
        entry.is_some(),
        "DELETE must write a settings.update audit entry for the acting admin"
    );
    let entry = entry.unwrap();
    assert_eq!(entry.resource_type.as_deref(), Some("setting"));
    assert_eq!(
        entry.resource_id.as_deref(),
        Some("security.abuseipdb_key"),
        "DELETE must record which key was cleared, for incident attribution"
    );
}
