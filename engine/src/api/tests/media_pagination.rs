//! A space's media listing must not depend on uploads in other spaces.

use crate::api::{auth::AuthUser, media, posts::tests};
use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};

#[tokio::test]
async fn space_media_keeps_older_files_after_500_uploads_elsewhere() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test Site\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    let state = tests::make_state(tmp.path()).await;
    tests::create_public_space_in_db(&state.pool, "target").await;
    tests::create_public_space_in_db(&state.pool, "other").await;
    let user_id = sakka_db::users::create(
        &state.pool,
        "media-pager",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    let mut tx = state.pool.begin().await.unwrap();
    for index in 0..501 {
        let filename = if index == 0 {
            "target/older.png".into()
        } else {
            format!("other/newer-{index:03}.png")
        };
        sakka_db::media::upsert(
            &mut *tx,
            &sakka_db::media::MediaRow {
                filename,
                content_type: "image/png".into(),
                size: 1,
                sha256: "test".into(),
                uploaded_at: index,
                uploaded_by: Some(user_id),
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    let Json(entries) = media::list_for_space(
        State(state.clone()),
        Extension(AuthUser {
            id: user_id,
            username: "media-pager".into(),
            role: "user".into(),
        }),
        Path("target".into()),
        Query(Default::default()),
    )
    .await
    .unwrap();
    let value = serde_json::to_value(entries).unwrap();
    let entries = value.as_array().unwrap();
    assert_eq!(
        entries.len(),
        1,
        "500 newer uploads in another space must not remove the target's media"
    );
    assert_eq!(entries[0]["filename"], "target/older.png");
}

#[tokio::test]
async fn admin_media_applies_space_and_backend_before_pagination() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    let state = tests::make_state(tmp.path()).await;
    tests::create_public_space_in_db(&state.pool, "target").await;
    for (index, filename, backend) in [
        (1, "target/older.png", "local"),
        (2, "target/newer.png", "other"),
        (3, "elsewhere/newest.png", "local"),
    ] {
        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: filename.into(),
                content_type: "image/png".into(),
                size: 1,
                sha256: "test".into(),
                uploaded_at: index,
                uploaded_by: None,
                backend: backend.into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();
    }
    let Json(rows) = media::list_admin(
        State(state),
        Extension(AuthUser {
            id: 0,
            username: "listing-test-admin".into(),
            role: "admin".into(),
        }),
        Query(media::AdminMediaQuery {
            uploader: None,
            post: None,
            space: Some("target".into()),
            backend: Some("local".into()),
            limit: Some(1),
            offset: Some(0),
        }),
    )
    .await
    .unwrap();
    assert_eq!(
        rows.len(),
        1,
        "unrelated newer uploads must not consume the requested page"
    );
    assert_eq!(rows[0].filename, "target/older.png");
}

#[tokio::test]
async fn space_media_prefix_and_privacy_are_exact_before_limit() {
    let pool = sakka_db::test_support::pool().await;
    for (index, filename, private) in [
        (1, "my_space/public.png", false),
        (2, "my_space/private.png", true),
        (3, "myXspace/wildcard.png", false),
        (4, "MY_SPACE/case.png", false),
    ] {
        sakka_db::media::upsert(
            &pool,
            &sakka_db::media::MediaRow {
                filename: filename.into(),
                content_type: "image/png".into(),
                size: 1,
                sha256: "test".into(),
                uploaded_at: index,
                uploaded_by: None,
                backend: "local".into(),
                is_private: private,
                probe_json: None,
            },
        )
        .await
        .unwrap();
    }
    let rows = sakka_db::media::list_in_space(&pool, "my_space", false, 1)
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].filename, "my_space/public.png");
    let rows = sakka_db::media::list_in_space(&pool, "my_space", true, 1)
        .await
        .unwrap();
    assert_eq!(rows[0].filename, "my_space/private.png");
}

#[tokio::test]
async fn space_media_does_not_publish_provisional_upload_urls() {
    let pool = sakka_db::test_support::pool().await;
    let row = sakka_db::media::MediaRow {
        filename: "target/pending.png".into(),
        content_type: "image/png".into(),
        size: 1,
        sha256: "test".into(),
        uploaded_at: 1,
        uploaded_by: None,
        backend: "local".into(),
        is_private: false,
        probe_json: None,
    };
    let (claim, _) = sakka_db::media::uploads::reserve(&pool, &row, None, true)
        .await
        .unwrap()
        .unwrap();
    assert!(
        sakka_db::media::list_in_space(&pool, "target", true, 10)
            .await
            .unwrap()
            .is_empty(),
        "provisional uploads must not be offered as readable media"
    );
    sakka_db::media::uploads::reject(claim, None, &row.filename)
        .await
        .unwrap();
}

#[tokio::test]
async fn admin_can_remove_pending_media_without_receiving_its_storage_url() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    let state = tests::make_state(tmp.path()).await;
    tests::create_public_space_in_db(&state.pool, "target").await;
    let row = sakka_db::media::MediaRow {
        filename: "target/pending.png".into(),
        content_type: "image/png".into(),
        size: 1,
        sha256: "test".into(),
        uploaded_at: 1,
        uploaded_by: None,
        backend: "remote".into(),
        is_private: false,
        probe_json: None,
    };
    let (claim, _) = sakka_db::media::uploads::reserve(&state.pool, &row, None, true)
        .await
        .unwrap()
        .unwrap();
    let Json(rows) = media::list_admin(
        State(state),
        Extension(AuthUser {
            id: 0,
            username: "listing-test-admin".into(),
            role: "admin".into(),
        }),
        Query(media::AdminMediaQuery {
            uploader: None,
            post: None,
            space: Some("target".into()),
            backend: None,
            limit: None,
            offset: None,
        }),
    )
    .await
    .unwrap();
    assert_eq!(
        rows.len(),
        1,
        "keep the existing delete action available for recovery"
    );
    assert_eq!(rows[0].url, "/media/target/pending.png");
    sakka_db::media::uploads::reject(claim, None, &row.filename)
        .await
        .unwrap();
}

#[tokio::test]
async fn admin_media_filters_uploader_and_shared_scope_before_offset() {
    let pool = sakka_db::test_support::pool().await;
    let user = sakka_db::users::create(&pool, "uploader", "unused", sakka_db::users::Role::User)
        .await
        .unwrap();
    for (index, filename, uploader) in [
        (1, "a.png", Some(user)),
        (2, "b.png", Some(user)),
        (3, "elsewhere/c.png", Some(user)),
        (4, "d.png", None),
    ] {
        sakka_db::media::upsert(
            &pool,
            &sakka_db::media::MediaRow {
                filename: filename.into(),
                content_type: "image/png".into(),
                size: 1,
                sha256: "test".into(),
                uploaded_at: index,
                uploaded_by: uploader,
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();
    }
    let rows = sakka_db::media::list_filtered(&pool, Some(user), Some("shared"), None, 1, 1)
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].row.filename, "a.png");
    assert_eq!(rows[0].uploaded_by_name.as_deref(), Some("uploader"));
}
