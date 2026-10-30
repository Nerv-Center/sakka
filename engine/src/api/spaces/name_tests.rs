//! Space names through the API. A rename through the space settings PATCH or
//! PUT /api/spaces/{slug} must keep at least one character that is not white
//! space, as creation does, and a refused rename changes nothing.

use super::*;
use axum::http::StatusCode;
use tempfile::TempDir;

/// Names that are empty once surrounding white space is removed.
const BLANK: [&str; 3] = ["", "   ", "\t\n"];

async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
    let pool = sakka_db::test_support::pool().await;
    Arc::new(crate::serve::test_app_state(tmp, pool).await)
}

/// A system admin and the space `docs` (named "Docs") they created.
async fn admin_with_space(state: &Arc<AppState>) -> AuthUser {
    let id = sakka_db::users::create(
        &state.pool,
        "admin",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let admin = AuthUser {
        id,
        username: "admin".into(),
        role: "admin".into(),
    };
    let Json(space) = create(
        State(state.clone()),
        Extension(admin.clone()),
        creation_headers(&state.pool, id).await,
        Json(serde_json::from_value(serde_json::json!({ "name": "Docs" })).unwrap()),
    )
    .await
    .unwrap();
    assert_eq!(space.slug, "docs");
    admin
}

async fn stored_name(state: &AppState) -> String {
    sakka_db::spaces::get(&state.pool, "docs")
        .await
        .unwrap()
        .unwrap()
        .name
}

fn rename(body: serde_json::Value) -> Json<UpdateSpace> {
    Json(serde_json::from_value(body).unwrap())
}

#[tokio::test]
async fn space_settings_refuse_a_blank_name() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin = admin_with_space(&state).await;
    let patch = |name: &str| {
        let mut body = serde_json::Map::new();
        body.insert("name".into(), serde_json::json!(name));
        Json(body)
    };

    let mut accepted = Vec::new();
    for name in BLANK {
        match crate::api::settings_scoped::patch_space_settings(
            State(state.clone()),
            Extension(admin.clone()),
            Path("docs".into()),
            patch(name),
        )
        .await
        {
            Ok(_) => accepted.push(name),
            Err(error) => {
                assert_eq!(error.0, StatusCode::BAD_REQUEST, "{name:?}");
                assert_eq!(error.1, "'name': Space name must not be empty");
            }
        }
    }
    assert!(accepted.is_empty(), "space settings accepted {accepted:?}");
    assert_eq!(stored_name(&state).await, "Docs");

    let Json(response) = crate::api::settings_scoped::patch_space_settings(
        State(state.clone()),
        Extension(admin.clone()),
        Path("docs".into()),
        patch("Handbook"),
    )
    .await
    .unwrap();
    assert_eq!(response.settings.values["name"], "Handbook");
    assert_eq!(stored_name(&state).await, "Handbook");
}

#[tokio::test]
async fn space_update_refuses_a_blank_name() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin = admin_with_space(&state).await;

    let mut accepted = Vec::new();
    for name in BLANK {
        match update(
            State(state.clone()),
            Extension(admin.clone()),
            Path("docs".into()),
            // The theme in the same request shows that nothing is written.
            rename(serde_json::json!({ "name": name, "theme": "dusk" })),
        )
        .await
        {
            Ok(_) => accepted.push(name),
            Err(error) => {
                assert_eq!(error.0, StatusCode::BAD_REQUEST, "{name:?}");
                assert_eq!(error.1, "Space name must not be empty");
            }
        }
    }
    assert!(accepted.is_empty(), "space update accepted {accepted:?}");
    assert_eq!(stored_name(&state).await, "Docs");
    assert_eq!(resolve_space_theme(&state.pool, "docs").await, None);

    let Json(info) = update(
        State(state.clone()),
        Extension(admin.clone()),
        Path("docs".into()),
        rename(serde_json::json!({ "name": "Handbook" })),
    )
    .await
    .unwrap();
    assert_eq!(info.name, "Handbook");
    assert_eq!(stored_name(&state).await, "Handbook");
}
