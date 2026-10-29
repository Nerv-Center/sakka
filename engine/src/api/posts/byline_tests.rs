//! Authored credit is persisted through the normal permission-checked post API.
use super::tests::{create, update};
use super::*;

#[tokio::test]
async fn byline_create_edit_and_clear_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let state = tests::make_state(tmp.path()).await;
    tests::seed_space(&state, "docs").await;
    std::fs::create_dir_all(tmp.path().join("content/docs/general")).unwrap();
    let id = sakka_db::users::create(&state.pool, "writer", "hash", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    sakka_db::permissions::set(&state.pool, id, "docs", "space-admin")
        .await
        .unwrap();
    let user = AuthUser {
        id,
        username: "writer".into(),
        role: "admin".into(),
    };
    let payload = serde_json::from_value(serde_json::json!({"title":"News", "slug":"news", "body":"Body", "byline":"  Shanghai Alice  "})).unwrap();
    let Json(info) = create(
        State(state.clone()),
        Extension(user.clone()),
        Path(("docs".into(), "general".into())),
        Json(payload),
    )
    .await
    .unwrap();
    assert_eq!(
        serde_json::to_value(info).unwrap()["byline"],
        "Shanghai Alice"
    );
    let path = tmp.path().join("content/docs/general/news.typ");
    for byline in ["ZUN", ""] {
        let payload = serde_json::from_value(serde_json::json!({"byline":byline})).unwrap();
        let _ = update(
            State(state.clone()),
            Extension(user.clone()),
            Path(("docs".into(), "general".into(), "news".into())),
            Json(payload),
        )
        .await
        .unwrap();
        let (fm, _) = parse_frontmatter(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(fm.byline.as_deref().unwrap_or_default(), byline);
    }
    let before = std::fs::read(&path).unwrap();
    let payload = serde_json::from_value(serde_json::json!({"byline":"x".repeat(201)})).unwrap();
    let result = update(
        State(state),
        Extension(user),
        Path(("docs".into(), "general".into(), "news".into())),
        Json(payload),
    )
    .await;
    assert_eq!(result.err().unwrap().0, axum::http::StatusCode::BAD_REQUEST);
    assert_eq!(std::fs::read(path).unwrap(), before);
}
