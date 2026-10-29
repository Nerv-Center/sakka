//! Held draft-share grants must respect credential revocation.

use super::*;
use axum::body::Bytes;

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: Arc<tokio::sync::Notify>,
}

impl tokio_stream::Stream for ObservedBody {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let result = self.rx.poll_recv(cx);
        if matches!(result, std::task::Poll::Ready(Some(_))) {
            self.started.notify_one();
        }
        result
    }
}

#[tokio::test]
async fn held_share_cannot_grant_draft_after_author_changes_password() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "held-share", "public").await;
    let (author_id, session) = create_test_user(
        &state.pool,
        "held-share-author",
        sakka_db::users::Role::User,
    )
    .await;
    let (target_id, _) = create_test_user(
        &state.pool,
        "held-share-target",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, author_id, "held-share", "author").await;
    seed_post(
        &state.pool,
        "held-share",
        "general",
        "private-draft",
        author_id,
        true,
        "private",
    )
    .await;
    let app = router(state.clone());

    let (tx, rx) = tokio::sync::mpsc::channel(2);
    let started = Arc::new(tokio::sync::Notify::new());
    tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let held_request = Request::builder()
        .method("POST")
        .uri("/spaces/held-share/general/posts/private-draft/shares")
        .header("content-type", "application/json")
        .header("cookie", format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held_request).await.unwrap() }
    });
    tokio::time::timeout(std::time::Duration::from_secs(2), started.notified())
        .await
        .expect("share request reached body extraction");

    let changed = app
        .clone()
        .oneshot(put_request(
            "/auth/password",
            Some(&session),
            serde_json::json!({
                "current": "test-password-xyz",
                "new": "Synthetic-New-Share-Password-3928!"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    let fresh = app
        .oneshot(post_request(
            "/spaces/held-share/general/posts/private-draft/shares",
            Some(&session),
            serde_json::json!({ "username": "held-share-target" }),
        ))
        .await
        .unwrap();
    assert_eq!(fresh.status(), StatusCode::UNAUTHORIZED);

    tx.send(Ok(Bytes::from_static(
        b"\"username\":\"held-share-target\"}",
    )))
    .await
    .unwrap();
    drop(tx);
    let response = held.await.unwrap();
    eprintln!(
        "held share status after password revocation: {}",
        response.status()
    );
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(
        !sakka_db::post_shares::is_shared_with(
            &state.pool,
            "held-share",
            "general",
            "private-draft",
            target_id,
        )
        .await
        .unwrap()
    );
}
