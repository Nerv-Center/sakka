//! Post contributors regressions.
use super::*;

#[tokio::test]
async fn create_records_creator_as_contributor() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "author_c1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "docs", "author")
        .await
        .unwrap();

    // Seed the category directory so the create handler can write into it.
    std::fs::create_dir_all(tmp.path().join("content").join("docs").join("general")).unwrap();

    let auth_user = AuthUser {
        id: user_id,
        username: "author_c1".into(),
        role: "admin".into(),
    };
    let _ = create(
        State(state.clone()),
        Extension(auth_user),
        Path(("docs".into(), "general".into())),
        Json(CreatePost {
            title: "Hello".into(),
            slug: Some("hello".into()),
            body: "body".into(),
            ..Default::default()
        }),
    )
    .await
    .expect("create should succeed");

    let rows = sakka_db::post_contributors::list_for_post(&state.pool, "docs", "general", "hello")
        .await
        .unwrap();
    assert_eq!(rows.len(), 1, "exactly one contributor after create");
    assert!(
        rows[0].identity.starts_with("author_c1@"),
        "identity should be 'author_c1@<host>': got {}",
        rows[0].identity
    );
    assert_eq!(rows[0].user_id, Some(user_id));
    assert_eq!(rows[0].edit_count, 1);
}

#[tokio::test]
async fn update_increments_contributor_edit_count() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "author_u1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "docs", "author")
        .await
        .unwrap();

    create_post_on_disk(tmp.path(), "docs", "general", "hello");
    create_post_in_db(&state.pool, "docs", "general", "hello", user_id).await;
    // Seed an initial contributor row at edit_count=1 by calling the helper
    // directly — we're testing the update increment, not the create flow.
    sakka_db::post_contributors::record_edit(
        &state.pool,
        "docs",
        "general",
        "hello",
        "author_u1@localhost",
        Some(user_id),
        Some("author_u1"),
        1000,
    )
    .await
    .unwrap();

    let auth_user = AuthUser {
        id: user_id,
        username: "author_u1".into(),
        role: "admin".into(),
    };
    let _ = update(
        State(state.clone()),
        Extension(auth_user),
        Path(("docs".into(), "general".into(), "hello".into())),
        Json(UpdatePost {
            title: Some("Hello Updated".into()),
            ..Default::default()
        }),
    )
    .await
    .expect("update should succeed");

    let rows = sakka_db::post_contributors::list_for_post(&state.pool, "docs", "general", "hello")
        .await
        .unwrap();
    assert_eq!(rows.len(), 1, "still one contributor after update");
    assert_eq!(
        rows[0].edit_count, 2,
        "edit_count must increment from 1 to 2"
    );
}

#[tokio::test]
async fn update_by_different_user_adds_second_contributor_row() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state, "docs").await;

    let creator_id = sakka_db::users::create(
        &state.pool,
        "creator",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let editor_id = sakka_db::users::create(
        &state.pool,
        "editor",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, creator_id, "docs", "author")
        .await
        .unwrap();
    sakka_db::permissions::set(&state.pool, editor_id, "docs", "editor")
        .await
        .unwrap();

    create_post_on_disk(tmp.path(), "docs", "general", "hello");
    create_post_in_db(&state.pool, "docs", "general", "hello", creator_id).await;
    sakka_db::post_contributors::record_edit(
        &state.pool,
        "docs",
        "general",
        "hello",
        "creator@localhost",
        Some(creator_id),
        Some("creator"),
        1000,
    )
    .await
    .unwrap();

    let editor_auth = AuthUser {
        id: editor_id,
        username: "editor".into(),
        role: "admin".into(),
    };
    let _ = update(
        State(state.clone()),
        Extension(editor_auth),
        Path(("docs".into(), "general".into(), "hello".into())),
        Json(UpdatePost {
            title: Some("Edited".into()),
            ..Default::default()
        }),
    )
    .await
    .expect("update should succeed");

    let rows = sakka_db::post_contributors::list_for_post(&state.pool, "docs", "general", "hello")
        .await
        .unwrap();
    assert_eq!(rows.len(), 2, "two contributors: creator + editor");
    let identities: Vec<&str> = rows.iter().map(|r| r.identity.as_str()).collect();
    assert!(identities.contains(&"creator@localhost"));
    assert!(identities.contains(&"editor@localhost"));
}

/// Helper: inject a session token into the request headers so `get_one`
/// recognises the given user as the caller. The cached identity must have a
/// matching live database session, as it does in production.
pub(crate) async fn bearer_headers_for(
    state: &Arc<AppState>,
    user: &AuthUser,
    raw_token: &str,
) -> axum::http::HeaderMap {
    sakka_db::sessions::create(&state.pool, raw_token, user.id, 3600)
        .await
        .unwrap();
    let token_hash = auth::sha256_hex(raw_token);
    state.session_cache.insert(token_hash, user.clone()).await;
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        "authorization",
        format!("Bearer {raw_token}").parse().unwrap(),
    );
    headers
}

#[tokio::test]
async fn post_info_includes_last_editor_after_edit() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;
    std::fs::create_dir_all(tmp.path().join("content").join("docs").join("general")).unwrap();

    let user_id = sakka_db::users::create(
        &state.pool,
        "author_le1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "docs", "author")
        .await
        .unwrap();
    sakka_db::users::set_public_contributions(&state.pool, user_id, true)
        .await
        .unwrap();

    let auth_user = AuthUser {
        id: user_id,
        username: "author_le1".into(),
        role: "admin".into(),
    };
    let _ = create(
        State(state.clone()),
        Extension(auth_user.clone()),
        Path(("docs".into(), "general".into())),
        Json(CreatePost {
            title: "Hello".into(),
            slug: Some("le-post".into()),
            body: "body".into(),
            ..Default::default()
        }),
    )
    .await
    .expect("create should succeed");

    // The post is a draft by default; inject a session so `get_one`
    // recognises the caller as the author.
    let headers = bearer_headers_for(&state, &auth_user, "le1-session-token").await;
    let res = read_one(
        State(state.clone()),
        Path(("docs".into(), "general".into(), "le-post".into())),
        headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        axum::extract::Query(PostAccessQuery::default()),
    )
    .await
    .expect("get_one should succeed for own post");

    let last_editor = res
        .0
        .info
        .last_editor
        .as_ref()
        .expect("last_editor should be populated for an opted-in contributor");
    assert!(last_editor.identity.starts_with("author_le1@"));
    assert_eq!(last_editor.user_id, Some(user_id));
    assert!(last_editor.is_local, "local user should have is_local=true");
}

#[tokio::test]
async fn post_info_last_editor_is_null_when_only_editor_opted_out() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;
    std::fs::create_dir_all(tmp.path().join("content").join("docs").join("general")).unwrap();

    let user_id = sakka_db::users::create(
        &state.pool,
        "author_le2",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "docs", "author")
        .await
        .unwrap();
    // public_contributions defaults to false — do NOT opt in.

    let auth_user = AuthUser {
        id: user_id,
        username: "author_le2".into(),
        role: "admin".into(),
    };
    let _ = create(
        State(state.clone()),
        Extension(auth_user.clone()),
        Path(("docs".into(), "general".into())),
        Json(CreatePost {
            title: "Hello".into(),
            slug: Some("le2-post".into()),
            body: "body".into(),
            ..Default::default()
        }),
    )
    .await
    .expect("create should succeed");

    let headers = bearer_headers_for(&state, &auth_user, "le2-session-token").await;
    let res = read_one(
        State(state.clone()),
        Path(("docs".into(), "general".into(), "le2-post".into())),
        headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        axum::extract::Query(PostAccessQuery::default()),
    )
    .await
    .expect("get_one should succeed for own post");

    assert!(
        res.0.info.last_editor.is_none(),
        "opt-out editor must not surface on PostInfo"
    );
}

#[tokio::test]
async fn post_info_last_editor_picks_git_only_when_top_is_opted_out() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "author_le3",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "docs", "author")
        .await
        .unwrap();
    // Opt OUT — user's edits should be filtered.

    create_post_on_disk(tmp.path(), "docs", "general", "le3");
    create_post_in_db(&state.pool, "docs", "general", "le3", user_id).await;

    // The opted-out local user is the MOST recent (last_seen=2000).
    sakka_db::post_contributors::record_edit(
        &state.pool,
        "docs",
        "general",
        "le3",
        "author_le3@localhost",
        Some(user_id),
        Some("author_le3"),
        2000,
    )
    .await
    .unwrap();
    // A git-only contributor is OLDER (last_seen=1000) but visible by default.
    sakka_db::post_contributors::record_edit_from_git(
        &state.pool,
        "docs",
        "general",
        "le3",
        "bob@external.com",
        Some("Bob"),
        1000,
        1000,
        1,
    )
    .await
    .unwrap();

    let auth_user = AuthUser {
        id: user_id,
        username: "author_le3".into(),
        role: "admin".into(),
    };
    let _ = auth_user; // silence unused warning — get_one reads the public post anonymously.
    let headers = axum::http::HeaderMap::new();
    let res = read_one(
        State(state.clone()),
        Path(("docs".into(), "general".into(), "le3".into())),
        headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        axum::extract::Query(PostAccessQuery::default()),
    )
    .await
    .expect("get_one should succeed");

    // The most recent contributor (opted-out local user) is filtered;
    // the next one (git-only bob) is visible.
    let last_editor = res
        .0
        .info
        .last_editor
        .as_ref()
        .expect("git-only contributor should surface as fallback");
    assert_eq!(last_editor.identity, "bob@external.com");
    assert!(!last_editor.is_local);
}
