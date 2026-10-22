//! Per-space ownership and sharing checks for lightweight lists and backlinks.

use super::*;

// -----------------------------------------------------------------------
// RBAC enforcement tests — list_lightweight
// Pattern-setting tests for the locked RBAC model (2026-05-21).
// -----------------------------------------------------------------------

/// Helper: write a .typ file with draft=true, owned by user_id in DB.
async fn create_draft_with_author(
    state: &Arc<AppState>,
    space: &str,
    category: &str,
    slug: &str,
    title: &str,
    user_id: i64,
) {
    let dir = state.project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\nBody."),
    ).unwrap();
    sakka_db::posts::upsert(
        &state.pool,
        &sakka_db::posts::PostRow {
            space: space.into(),
            category: category.into(),
            slug: slug.into(),
            title: title.into(),
            date: "2026-01-01".into(),
            summary: None,
            draft: true,
            sticky: false,
            visibility: PostVisibility::Private,
            publish_at: None,
            content_type: "note".into(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".into(),
            file_mtime: 0,
            author_id: Some(user_id),
            license: None,
            cover: None,
        },
    )
    .await
    .unwrap();
}

/// Helper: write a published .typ file, owned by user_id in DB.
async fn create_published_with_author(
    state: &Arc<AppState>,
    space: &str,
    category: &str,
    slug: &str,
    title: &str,
    user_id: i64,
) {
    let dir = state.project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!(
            "---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\n---\nBody."
        ),
    )
    .unwrap();
    sakka_db::posts::upsert(
        &state.pool,
        &sakka_db::posts::PostRow {
            space: space.into(),
            category: category.into(),
            slug: slug.into(),
            title: title.into(),
            date: "2026-01-01".into(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: PostVisibility::Public,
            publish_at: None,
            content_type: "note".into(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".into(),
            file_mtime: 0,
            author_id: Some(user_id),
            license: None,
            cover: None,
        },
    )
    .await
    .unwrap();
}

/// Helper: create a user in the DB.
async fn make_user(pool: &sakka_db::Pool, username: &str) -> i64 {
    sakka_db::users::create(
        pool,
        username,
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap()
}

/// rbac_light_1: Any authenticated user on a public space → succeeds,
/// returns only non-draft posts.
#[tokio::test]
async fn rbac_light_public_space_returns_published_only() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "pub-space", "public").await;

    let author_id = make_user(&state.pool, "author").await;
    create_published_with_author(
        &state,
        "pub-space",
        "general",
        "pub-post",
        "Published",
        author_id,
    )
    .await;
    create_draft_with_author(
        &state,
        "pub-space",
        "general",
        "my-draft",
        "Draft",
        author_id,
    )
    .await;

    // A different user (no space role) queries the public space.
    let other_id = make_user(&state.pool, "other").await;
    let user = AuthUser {
        id: other_id,
        username: "other".into(),
        role: "author".into(),
    };
    let Json(posts) = list_lightweight(
        State(state.clone()),
        Extension(user),
        Path("pub-space".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("public space should succeed");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(
        slugs.contains(&"pub-post"),
        "published post must appear: {slugs:?}"
    );
    assert!(
        !slugs.contains(&"my-draft"),
        "other user must not see author's draft: {slugs:?}"
    );
}

/// rbac_light_3: User with `reader` role on a private space → succeeds,
/// sees published posts but NOT other users' drafts.
#[tokio::test]
async fn rbac_light_private_space_reader_sees_published_not_others_drafts() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "gated", "private").await;

    let author_id = make_user(&state.pool, "the-author").await;
    let reader_id = make_user(&state.pool, "reader-user").await;
    grant_space_role(&state.pool, reader_id, "gated", "reader").await;

    create_published_with_author(
        &state,
        "gated",
        "notes",
        "pub-gated",
        "Published",
        author_id,
    )
    .await;
    create_draft_with_author(
        &state,
        "gated",
        "notes",
        "draft-gated",
        "Secret Draft",
        author_id,
    )
    .await;

    let user = AuthUser {
        id: reader_id,
        username: "reader-user".into(),
        role: "author".into(),
    };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(user),
        Path("gated".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("reader in private space should succeed");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(
        slugs.contains(&"pub-gated"),
        "published post must appear: {slugs:?}"
    );
    assert!(
        !slugs.contains(&"draft-gated"),
        "reader must not see author's draft: {slugs:?}"
    );
}

/// rbac_light_4: Author of a draft sees their own draft.
#[tokio::test]
async fn rbac_light_author_sees_own_draft() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "my-space", "public").await;

    let author_id = make_user(&state.pool, "the-writer").await;
    create_draft_with_author(
        &state,
        "my-space",
        "gen",
        "own-draft",
        "My Draft",
        author_id,
    )
    .await;

    let user = AuthUser {
        id: author_id,
        username: "the-writer".into(),
        role: "author".into(),
    };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(user),
        Path("my-space".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("author should see own drafts");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(
        slugs.contains(&"own-draft"),
        "author must see their own draft: {slugs:?}"
    );
}

/// rbac_light_5: Another user (editor role in space) must NOT see
/// an unshared draft even with editor per-space role.
#[tokio::test]
async fn rbac_light_editor_cannot_see_other_users_unshared_draft() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "collab", "private").await;

    let author_id = make_user(&state.pool, "author-x").await;
    let editor_id = make_user(&state.pool, "editor-y").await;
    grant_space_role(&state.pool, author_id, "collab", "author").await;
    grant_space_role(&state.pool, editor_id, "collab", "editor").await;

    create_draft_with_author(
        &state,
        "collab",
        "notes",
        "secret-draft",
        "Secret",
        author_id,
    )
    .await;

    let user = AuthUser {
        id: editor_id,
        username: "editor-y".into(),
        role: "author".into(),
    };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(user),
        Path("collab".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("editor in private space should succeed");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(
        !slugs.contains(&"secret-draft"),
        "editor must NOT see another user's unshared draft: {slugs:?}"
    );
}

/// rbac_light_6: User with whom a draft is shared → sees that draft.
#[tokio::test]
async fn rbac_light_shared_draft_visible_to_shared_user() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "share-space", "public").await;

    let author_id = make_user(&state.pool, "sharer").await;
    let friend_id = make_user(&state.pool, "friend").await;

    create_draft_with_author(
        &state,
        "share-space",
        "notes",
        "shared-draft",
        "Shared Draft",
        author_id,
    )
    .await;

    // Share the draft with the friend.
    sakka_db::post_shares::add(
        &state.pool,
        "share-space",
        "notes",
        "shared-draft",
        friend_id,
    )
    .await
    .unwrap();

    let user = AuthUser {
        id: friend_id,
        username: "friend".into(),
        role: "author".into(),
    };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(user),
        Path("share-space".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("shared user should succeed");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(
        slugs.contains(&"shared-draft"),
        "user with explicit share must see the draft: {slugs:?}"
    );
}

/// rbac_light_8: System admin WITH reader per-space role → succeeds,
/// but sees only their own drafts (NOT other users' drafts).
#[tokio::test]
async fn rbac_light_system_admin_with_space_role_sees_own_drafts_not_others() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "admin-space", "private").await;

    let author_id = make_user(&state.pool, "regular-author").await;
    let admin_id = make_user(&state.pool, "admin-with-role").await;
    grant_space_role(&state.pool, admin_id, "admin-space", "reader").await;

    create_draft_with_author(
        &state,
        "admin-space",
        "notes",
        "other-draft",
        "Other Draft",
        author_id,
    )
    .await;

    let admin = AuthUser {
        id: admin_id,
        username: "admin-with-role".into(),
        role: "admin".into(),
    };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(admin),
        Path("admin-space".into()),
        Query(ListLightParams { limit: None }),
    )
    .await
    .expect("admin with space role should access private space");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(
        !slugs.contains(&"other-draft"),
        "system admin must NOT see other users' drafts: {slugs:?}"
    );
}

// -----------------------------------------------------------------------
// RBAC enforcement tests — list_backlinks
// -----------------------------------------------------------------------

/// rbac_backlinks_2: Public space, draft linker is author's own → author sees it.
#[tokio::test]
async fn rbac_backlinks_author_sees_own_draft_linker() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "bl-pub", "public").await;

    let author_id = make_user(&state.pool, "bl-author").await;

    create_note_on_disk(
        tmp.path(),
        "bl-pub",
        "gen",
        "target",
        "Target",
        "The target note.",
    );
    create_draft_with_author(
        &state,
        "bl-pub",
        "gen",
        "draft-linker",
        "Draft Linker",
        author_id,
    )
    .await;
    // Also write the draft file with a wikilink to target
    {
        let dir = state.project_dir.join("content").join("bl-pub").join("gen");
        std::fs::write(
            dir.join("draft-linker.typ"),
            "---\ntitle = \"Draft Linker\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\nLinks to [[target]].",
        ).unwrap();
    }

    let user = AuthUser {
        id: author_id,
        username: "bl-author".into(),
        role: "author".into(),
    };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(user),
        Path(("bl-pub".into(), "target".into())),
    )
    .await
    .expect("author should see own draft linker in backlinks");

    let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
    assert!(
        slugs.contains(&"draft-linker"),
        "author must see their own draft in backlinks: {slugs:?}"
    );
}

/// rbac_backlinks_3: Public space, draft linker is NOT shared → other user
/// does not see it in backlinks.
#[tokio::test]
async fn rbac_backlinks_other_user_cannot_see_unshared_draft_linker() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "bl-pub2", "public").await;

    let author_id = make_user(&state.pool, "bl-author2").await;
    let reader_id = make_user(&state.pool, "bl-reader").await;

    create_note_on_disk(
        tmp.path(),
        "bl-pub2",
        "gen",
        "target3",
        "Target 3",
        "Target note.",
    );
    create_draft_with_author(
        &state,
        "bl-pub2",
        "gen",
        "hidden-draft",
        "Hidden Draft",
        author_id,
    )
    .await;
    {
        let dir = state
            .project_dir
            .join("content")
            .join("bl-pub2")
            .join("gen");
        std::fs::write(
            dir.join("hidden-draft.typ"),
            "---\ntitle = \"Hidden Draft\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\nLinks to [[target3]].",
        ).unwrap();
    }

    let user = AuthUser {
        id: reader_id,
        username: "bl-reader".into(),
        role: "author".into(),
    };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(user),
        Path(("bl-pub2".into(), "target3".into())),
    )
    .await
    .expect("public space should be accessible");

    let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
    assert!(
        !slugs.contains(&"hidden-draft"),
        "other user must not see unshared draft in backlinks: {slugs:?}"
    );
}

/// rbac_backlinks_4: Draft shared with user → user sees it in backlinks.
#[tokio::test]
async fn rbac_backlinks_shared_draft_linker_visible() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "bl-share", "public").await;

    let author_id = make_user(&state.pool, "bl-sharer").await;
    let friend_id = make_user(&state.pool, "bl-friend").await;

    create_note_on_disk(
        tmp.path(),
        "bl-share",
        "gen",
        "target4",
        "Target 4",
        "Target note.",
    );
    create_draft_with_author(
        &state,
        "bl-share",
        "gen",
        "shared-draft-link",
        "Shared Draft Link",
        author_id,
    )
    .await;
    {
        let dir = state
            .project_dir
            .join("content")
            .join("bl-share")
            .join("gen");
        std::fs::write(
            dir.join("shared-draft-link.typ"),
            "---\ntitle = \"Shared Draft Link\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\nLinks to [[target4]].",
        ).unwrap();
    }
    sakka_db::post_shares::add(
        &state.pool,
        "bl-share",
        "gen",
        "shared-draft-link",
        friend_id,
    )
    .await
    .unwrap();

    let user = AuthUser {
        id: friend_id,
        username: "bl-friend".into(),
        role: "author".into(),
    };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(user),
        Path(("bl-share".into(), "target4".into())),
    )
    .await
    .expect("public space accessible");

    let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
    assert!(
        slugs.contains(&"shared-draft-link"),
        "user with share must see draft linker in backlinks: {slugs:?}"
    );
}
