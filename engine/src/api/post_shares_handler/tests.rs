//! A held draft-share removal must not outlive the author's credential.

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use tower::ServiceExt;

#[tokio::test]
async fn revoked_author_session_cannot_remove_draft_reader() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "example", "public").await;
    let (author_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "share-removal-author",
        sakka_db::users::Role::Admin,
    )
    .await;
    let (reader_id, _) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "share-removal-reader",
        sakka_db::users::Role::User,
    )
    .await;
    sakka_db::posts::upsert(
        &state.pool,
        &sakka_db::posts::PostRow {
            space: "example".into(),
            category: "general".into(),
            slug: "confidential-draft".into(),
            title: "Confidential draft".into(),
            date: "2026-10-30".into(),
            summary: None,
            draft: true,
            sticky: false,
            visibility: sakka_content::content::post_visibility::PostVisibility::Private,
            publish_at: None,
            content_type: "post".into(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".into(),
            file_mtime: 1000,
            author_id: Some(author_id),
            license: None,
            cover: None,
        },
    )
    .await
    .unwrap();
    // The source file, so the reader shows the draft to its author.
    let category = tmp.path().join("content").join("example").join("general");
    std::fs::create_dir_all(&category).unwrap();
    std::fs::write(
        category.join("confidential-draft.typ"),
        "---\ntitle = \"Confidential draft\"\ndate = \"2026-10-30\"\ndraft = true\n\
         visibility = \"private\"\n---\n\nSynthetic body.\n",
    )
    .unwrap();
    sakka_db::post_shares::add(
        &state.pool,
        "example",
        "general",
        "confidential-draft",
        reader_id,
    )
    .await
    .unwrap();

    let app = crate::api::router(state.clone());
    let path = "/spaces/example/general/posts/confidential-draft/shares/share-removal-reader";
    let (started, resume) = crate::api::auth::credential_race_tests::install(
        "draft-share-remove",
        "share-removal-author",
    );
    let held = tokio::spawn({
        let app = app.clone();
        let session = session.clone();
        async move {
            app.oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(path)
                    .header(header::COOKIE, format!("sakka_session={session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
        }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("held share removal must pass route admission")
        .unwrap();
    sakka_db::users::update_password_by_id(&state.pool, author_id, "new-hash")
        .await
        .unwrap();
    resume.send(()).unwrap();
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::post_shares::is_shared_with(
            &state.pool,
            "example",
            "general",
            "confidential-draft",
            reader_id,
        )
        .await
        .unwrap()
    );
}
