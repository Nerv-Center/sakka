//! A space's accent color through the API: every write path refuses a value
//! that is not a hex color with one plain message and keeps the stored accent.

use super::*;
use axum::http::StatusCode;
use tempfile::TempDir;

const REFUSED: &str = "Accent color must be a hex color like #21bc6b";

async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
    let pool = sakka_db::test_support::pool().await;
    Arc::new(crate::serve::test_app_state(tmp, pool).await)
}

async fn admin(state: &AppState) -> AuthUser {
    let id = sakka_db::users::create(
        &state.pool,
        "admin",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    AuthUser {
        id,
        username: "admin".into(),
        role: "admin".into(),
    }
}

/// Create the space `docs` with the accent `#21bc6b`.
async fn space_with_accent(state: &Arc<AppState>, admin: &AuthUser) {
    let Json(space) = create(
        State(state.clone()),
        Extension(admin.clone()),
        creation_headers(&state.pool, admin.id).await,
        Json(
            serde_json::from_value(
                serde_json::json!({ "name": "Docs", "accent_color": "#21bc6b" }),
            )
            .unwrap(),
        ),
    )
    .await
    .unwrap();
    assert_eq!(space.accent_color.as_deref(), Some("#21bc6b"));
}

async fn stored_accent(state: &AppState) -> Option<String> {
    sakka_db::spaces::get(&state.pool, "docs")
        .await
        .unwrap()
        .unwrap()
        .accent_color
}

fn accent_patch(accent: &str) -> Json<serde_json::Map<String, serde_json::Value>> {
    let mut body = serde_json::Map::new();
    body.insert("accent_color".into(), serde_json::json!(accent));
    Json(body)
}

fn accent_update(accent: &str) -> Json<UpdateSpace> {
    Json(serde_json::from_value(serde_json::json!({ "accent_color": accent })).unwrap())
}

#[tokio::test]
async fn space_settings_refuse_an_accent_that_is_not_a_hex_color() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin = admin(&state).await;
    space_with_accent(&state, &admin).await;

    let Err(error) = crate::api::settings_scoped::patch_space_settings(
        State(state.clone()),
        Extension(admin.clone()),
        Path("docs".into()),
        accent_patch("bluish"),
    )
    .await
    else {
        panic!("space settings accepted the accent \"bluish\"");
    };
    assert_eq!(error.0, StatusCode::BAD_REQUEST);
    assert_eq!(error.1, format!("'accent_color': {REFUSED}"));
    assert_eq!(stored_accent(&state).await.as_deref(), Some("#21bc6b"));

    let Json(response) = crate::api::settings_scoped::patch_space_settings(
        State(state.clone()),
        Extension(admin.clone()),
        Path("docs".into()),
        accent_patch("#123456"),
    )
    .await
    .unwrap();
    assert_eq!(response.settings.values["accent_color"], "#123456");
    assert_eq!(stored_accent(&state).await.as_deref(), Some("#123456"));
}

#[tokio::test]
async fn space_update_refuses_an_accent_that_is_not_a_hex_color() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin = admin(&state).await;
    space_with_accent(&state, &admin).await;

    let Err(error) = update(
        State(state.clone()),
        Extension(admin.clone()),
        Path("docs".into()),
        accent_update("bluish"),
    )
    .await
    else {
        panic!("space update accepted the accent \"bluish\"");
    };
    assert_eq!(error.0, StatusCode::BAD_REQUEST);
    assert_eq!(error.1, REFUSED);
    assert_eq!(stored_accent(&state).await.as_deref(), Some("#21bc6b"));

    let Json(info) = update(
        State(state.clone()),
        Extension(admin.clone()),
        Path("docs".into()),
        accent_update("#abc"),
    )
    .await
    .unwrap();
    assert_eq!(info.accent_color.as_deref(), Some("#abc"));
    assert_eq!(stored_accent(&state).await.as_deref(), Some("#abc"));
}

#[tokio::test]
async fn space_create_refuses_an_accent_that_is_not_a_hex_color() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let admin = admin(&state).await;

    let Err(error) = create(
        State(state.clone()),
        Extension(admin.clone()),
        creation_headers(&state.pool, admin.id).await,
        Json(
            serde_json::from_value(serde_json::json!({ "name": "Docs", "accent_color": "bluish" }))
                .unwrap(),
        ),
    )
    .await
    else {
        panic!("space create accepted the accent \"bluish\"");
    };
    assert_eq!(error.0, StatusCode::BAD_REQUEST);
    assert_eq!(error.1, REFUSED);
    assert!(!sakka_db::spaces::exists(&state.pool, "docs").await.unwrap());
}
