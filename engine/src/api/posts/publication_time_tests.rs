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

/// A write that sets a publication time answers 400 for text the content
/// parser refuses and changes nothing. An empty time clears the schedule.
#[tokio::test]
async fn publish_time_writes_refuse_text_that_is_not_a_time_without_writes() {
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
    let refused = ["2000-01-01", "2000-01-01T00:00:00", "soon", " "];
    for publish_at in refused {
        let payload = serde_json::from_value(serde_json::json!({
            "title": "Bad", "slug": "bad", "body": "Body", "publish_at": publish_at,
        }))
        .unwrap();
        let result = create(
            State(state.clone()),
            Extension(user.clone()),
            Path(("docs".into(), "general".into())),
            Json(payload),
        )
        .await;
        assert_eq!(
            result.err().unwrap().0,
            axum::http::StatusCode::BAD_REQUEST,
            "{publish_at:?}"
        );
        assert!(!tmp.path().join("content/docs/general/bad.typ").exists());
    }
    let payload = serde_json::from_value(serde_json::json!({
        "title": "News", "slug": "news", "body": "Body", "publish_at": "",
    }))
    .unwrap();
    let _ = create(
        State(state.clone()),
        Extension(user.clone()),
        Path(("docs".into(), "general".into())),
        Json(payload),
    )
    .await
    .unwrap();
    let path = tmp.path().join("content/docs/general/news.typ");
    let (fm, _) = parse_frontmatter(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(fm.publish_at.is_none());
    let before = std::fs::read(&path).unwrap();
    for publish_at in refused {
        let payload =
            serde_json::from_value(serde_json::json!({"publish_at": publish_at})).unwrap();
        let result = update(
            State(state.clone()),
            Extension(user.clone()),
            Path(("docs".into(), "general".into(), "news".into())),
            Json(payload),
        )
        .await;
        assert_eq!(
            result.err().unwrap().0,
            axum::http::StatusCode::BAD_REQUEST,
            "{publish_at:?}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
}

/// The editor sends the stored time with every save, also when it schedules a
/// draft that has one.
#[tokio::test]
async fn scheduling_a_draft_for_its_stored_time_does_not_publish_it_now() {
    let tmp = tempfile::tempdir().unwrap();
    let state = tests::make_state(tmp.path()).await;
    tests::seed_space(&state, "docs").await;
    std::fs::create_dir_all(tmp.path().join("content/docs/general")).unwrap();
    let id = sakka_db::users::create(&state.pool, "writer", "hash", sakka_db::users::Role::User)
        .await
        .unwrap();
    sakka_db::permissions::set(&state.pool, id, "docs", "author")
        .await
        .unwrap();
    let user = AuthUser {
        id,
        username: "writer".into(),
        role: "user".into(),
    };
    const LATER: &str = "2999-01-01T00:00:00Z";
    const PASSED: &str = "2000-01-01T00:00:00Z";
    for (slug, stored, sent, kept) in [
        ("scheduled", LATER, Some(LATER), Some(LATER)),
        ("published", LATER, None, None),
        ("passed", PASSED, Some(PASSED), None),
    ] {
        let draft = serde_json::json!({
            "title": slug, "slug": slug, "body": "Body", "draft": true, "publish_at": stored,
        });
        let _ = create(
            State(state.clone()),
            Extension(user.clone()),
            Path(("docs".into(), "general".into())),
            Json(serde_json::from_value(draft).unwrap()),
        )
        .await
        .unwrap();
        let mut change = serde_json::json!({"draft": false});
        if let Some(sent) = sent {
            change["publish_at"] = sent.into();
        }
        let _ = update(
            State(state.clone()),
            Extension(user.clone()),
            Path(("docs".into(), "general".into(), slug.into())),
            Json(serde_json::from_value(change).unwrap()),
        )
        .await
        .unwrap();
        let path = tmp.path().join(format!("content/docs/general/{slug}.typ"));
        let (fm, _) = parse_frontmatter(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(!fm.draft, "{slug}");
        assert_eq!(fm.publish_at.as_deref(), kept, "{slug}");
    }
}
