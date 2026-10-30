use std::sync::Arc;

use axum::http::HeaderMap;

use crate::api::auth::AuthUser;
use crate::serve::AppState;

pub(crate) fn admin_auth() -> AuthUser {
    AuthUser {
        id: 1,
        username: "admin".to_string(),
        role: "admin".to_string(),
    }
}

pub(crate) async fn admin_state(tmp: &std::path::Path) -> Arc<AppState> {
    let state = crate::api::posts::tests::make_state(tmp).await;
    std::fs::write(
        state.project_dir.join("sakka.toml"),
        br#"
title = "Test"
base_url = "http://localhost"
"#,
    )
    .unwrap();
    state
}

/// A current operator credential for direct import-handler tests.
pub(crate) async fn import_headers(state: &Arc<AppState>) -> HeaderMap {
    let headers = crate::api::settings_scoped::test_headers_for(state, 1).await;
    sakka_db::operators::grant(&state.pool, 1).await.unwrap();
    headers
}

/// Bearer-auth `HeaderMap` for a freshly-created user + session — what
/// the legacy `GET /settings` handler needs to resolve `try_extract_auth`
/// to a real caller (it reads the `Authorization` header directly,
/// unlike the scoped settings handlers above, which take an
/// already-resolved `Extension<AuthUser>`).
pub(crate) async fn bearer_for(
    state: &Arc<AppState>,
    name: &str,
    role: sakka_db::users::Role,
) -> HeaderMap {
    let user_id = sakka_db::users::create(
        &state.pool,
        name,
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        role,
    )
    .await
    .unwrap();
    let token = format!("test-session-{name}");
    sakka_db::sessions::create(&state.pool, &token, user_id, 3600)
        .await
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    headers
}
