//! Which visibility a save of a post of the document store that is not public
//! stores and publishes.
use super::*;

/// A wider visibility comes only from a sender that asks for more than it knows.
#[tokio::test]
async fn a_save_stores_a_wider_visibility_only_when_its_sender_asks_for_it() {
    for (known, sent, working, expected) in [
        ("public", None, "public", "public"),
        ("public", None, "unlisted", "unlisted"),
        ("private", None, "public", "private"),
        ("members", None, "public", "private"),
        ("public", Some("public"), "private", "private"),
        ("private", Some("private"), "public", "private"),
        ("public", Some("unlisted"), "private", "private"),
        ("public", Some("unlisted"), "public", "unlisted"),
        ("public", Some("private"), "public", "private"),
        ("private", Some("public"), "private", "public"),
        ("private", Some("unlisted"), "public", "unlisted"),
        ("unlisted", Some("public"), "private", "public"),
    ] {
        for publishes in [false, true] {
            let case = format!("{known} {sent:?} {working} {publishes}");
            let tmp = TempDir::new().unwrap();
            let (state, owner, token, first) = withdrawn(&tmp, "public", working).await;
            let mut save = serde_json::json!({
                "title": "Edited", "draft": !publishes,
                "expected_state": {"draft": true, "publish_at": null, "visibility": known},
            });
            if let Some(sent) = sent {
                save["visibility"] = sent.into();
            }
            let response = quick_edit(&state, &token, save).await;
            assert_eq!(response.status(), StatusCode::OK, "{case}");
            assert_eq!(json(response).await["visibility"], expected, "{case}");
            let head = document(&state, owner, &first.post_id).await;
            assert_eq!(head.document.metadata.visibility, expected, "{case}");
            if publishes {
                assert_eq!(queued_visibility(&state).await, expected, "{case}");
            }
        }
    }
}

#[tokio::test]
async fn an_unknown_visibility_is_refused_also_when_the_sender_names_it_as_known() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = withdrawn(&tmp, "public", "public").await;
    let save = serde_json::json!({
        "title": "Edited", "draft": true, "visibility": "members",
        "expected_state": {"draft": true, "publish_at": null, "visibility": "members"},
    });
    let response = quick_edit(&state, &token, save).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let head = document(&state, owner, &first.post_id).await;
    assert_eq!(head.draft_revision, first.draft_revision);
}

/// The list shows the visibility of the working draft of a withdrawn post, and
/// its quick edit sends the draft state alone.
#[tokio::test]
async fn publishing_from_the_list_uses_the_visibility_of_the_draft() {
    for (live, working, sent, expected) in [
        ("private", "public", None, "public"),
        ("public", "private", None, "private"),
        ("public", "private", Some("unlisted"), "unlisted"),
    ] {
        let tmp = TempDir::new().unwrap();
        let (state, _, token, _) = withdrawn(&tmp, live, working).await;
        let mut save = serde_json::json!({"draft": false});
        if let Some(sent) = sent {
            save["visibility"] = sent.into();
        }
        let response = quick_edit(&state, &token, save).await;
        assert_eq!(response.status(), StatusCode::OK);
        let answer = json(response).await;
        assert_eq!(answer["visibility"], expected, "{live} {working}");
        let queued = queued_visibility(&state).await;
        assert_eq!(queued, expected, "{live} {working}");
    }
}

/// A time that the sender names counts as sent when it turns the draft off, also
/// when the post had that time before.
#[tokio::test]
async fn turning_the_draft_of_a_record_off_keeps_the_time_that_is_sent() {
    const PASSED: &str = "2026-01-01T00:00:00Z";
    for (sent, expected) in [(PASSED, Some(PASSED)), ("", None)] {
        let tmp = TempDir::new().unwrap();
        let (state, owner, token, first) = withdrawn(&tmp, "public", "public").await;
        let save = serde_json::json!({
            "draft": false, "publish_at": sent, "visibility": "public",
            "expected_state": {"draft": true, "publish_at": PASSED, "visibility": "public"},
        });
        let response = quick_edit(&state, &token, save).await;
        assert_eq!(response.status(), StatusCode::OK);
        let head = document(&state, owner, &first.post_id).await;
        assert_eq!(head.document.metadata.publish_at.as_deref(), expected);
    }
}
