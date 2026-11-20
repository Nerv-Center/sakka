//! Publication metadata validation and exact roundtrips through authenticated writes.
use super::tests::{create, update};
use super::*;

#[tokio::test]
async fn publication_time_create_update_and_reject_invalid_without_writes() {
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
    let timestamp = "2026-10-09T07:00:53.123+09:00";
    let payload = serde_json::from_value(
        serde_json::json!({"title":"News", "slug":"news", "body":"Body", "date":timestamp}),
    )
    .unwrap();
    let Json(info) = create(
        State(state.clone()),
        Extension(user.clone()),
        Path(("docs".into(), "general".into())),
        Json(payload),
    )
    .await
    .unwrap();
    assert_eq!(info.date, timestamp);
    let path = tmp.path().join("content/docs/general/news.typ");
    let before = std::fs::read(&path).unwrap();
    for invalid in ["2026-02-30", "2026-10-09T07:00", "</pubDate><script>", ""] {
        let payload = serde_json::from_value(serde_json::json!({"date":invalid})).unwrap();
        let result = update(
            State(state.clone()),
            Extension(user.clone()),
            Path(("docs".into(), "general".into(), "news".into())),
            Json(payload),
        )
        .await;
        assert_eq!(result.err().unwrap().0, axum::http::StatusCode::BAD_REQUEST);
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
    for date in [timestamp, "2026-10-09", "2026-10-09T00:01:42Z"] {
        let payload =
            serde_json::from_value(serde_json::json!({"date":date,"summary":"Edited"})).unwrap();
        let _ = update(
            State(state.clone()),
            Extension(user.clone()),
            Path(("docs".into(), "general".into(), "news".into())),
            Json(payload),
        )
        .await
        .unwrap();
        let (fm, _) = parse_frontmatter(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(fm.date, date);
        assert!(fm.publish_at.is_none());
    }
    let payload = serde_json::from_value(
        serde_json::json!({"title":"Bad", "body":"Body", "date":"2026-10-09T07:00"}),
    )
    .unwrap();
    let result = create(
        State(state),
        Extension(user),
        Path(("docs".into(), "general".into())),
        Json(payload),
    )
    .await;
    assert_eq!(result.err().unwrap().0, axum::http::StatusCode::BAD_REQUEST);
    assert!(!tmp.path().join("content/docs/general/bad.typ").exists());
}

#[test]
fn indexed_far_future_publish_at_is_future() {
    assert!(is_future_publish_at(Some("9999-12-31T00:00:00Z")));
    assert!(is_future_publish_at(Some("9999-12-31T23:59:60.5-23:59")));
    assert!(!is_future_publish_at(Some("2000-01-01T00:00:00Z")));
    assert!(!is_future_publish_at(Some("garbage")));
    assert!(!is_future_publish_at(None));
}
