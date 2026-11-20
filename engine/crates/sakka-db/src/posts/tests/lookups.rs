//! Author, title and metadata lookups, single and batched.
use super::*;

/// SQL metacharacters in frontmatter values must be stored correctly after
/// going through the full sync → TOML-parse → upsert pipeline.

#[tokio::test]
async fn test_find_author_id_returns_stored_value() {
    let pool = test_database().await;

    // Create a real user — author_id is a FK to users(id).
    let uid = crate::users::create(&pool, "post_author", "$2b$hash", crate::users::Role::User)
        .await
        .unwrap();

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "authored".to_string(),
        title: "T".to_string(),
        date: "2026-01-01".to_string(),
        summary: None,
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".to_string(),
        parent_category: None,
        parent_slug: None,
        tags: "[]".to_string(),
        file_mtime: 1,
        author_id: Some(uid),
        license: None,
        cover: None,
    };
    upsert(&pool, &row).await.unwrap();

    let id = find_author_id(&pool, "s", "c", "authored").await.unwrap();
    assert_eq!(id, Some(uid));
}

#[tokio::test]
async fn test_find_author_id_returns_none_for_anonymous() {
    let pool = test_database().await;

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "anon".to_string(),
        title: "T".to_string(),
        date: "2026-01-01".to_string(),
        summary: None,
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".to_string(),
        parent_category: None,
        parent_slug: None,
        tags: "[]".to_string(),
        file_mtime: 1,
        author_id: None,
        license: None,
        cover: None,
    };
    upsert(&pool, &row).await.unwrap();

    let id = find_author_id(&pool, "s", "c", "anon").await.unwrap();
    assert_eq!(id, None);
}

#[tokio::test]
async fn test_find_author_id_missing_post_returns_none() {
    let pool = test_database().await;
    let id = find_author_id(&pool, "s", "c", "nonexistent")
        .await
        .unwrap();
    assert_eq!(id, None);
}

// ── find_author_ids (batched) ──────────────────────────────────────────────

/// The batched lookup must agree with N individual `find_author_id` calls:
/// authored posts map to their id, anonymous (NULL author) and absent keys
/// are omitted from the map.  This locks the contract that lets the API
/// layer collapse a per-post N+1 into a single query.
#[tokio::test]
async fn test_find_author_ids_matches_per_post_lookup() {
    let pool = test_database().await;
    let alice = crate::users::create(&pool, "alice_b", "$2b$hash", crate::users::Role::User)
        .await
        .unwrap();
    let bob = crate::users::create(&pool, "bob_b", "$2b$hash", crate::users::Role::User)
        .await
        .unwrap();

    // Two authored posts (different authors), one anonymous post.
    let base = PostRow {
        space: "s".into(),
        category: "c".into(),
        slug: String::new(),
        title: "T".into(),
        date: "2026-01-01".into(),
        summary: None,
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".into(),
        parent_category: None,
        parent_slug: None,
        tags: "[]".into(),
        file_mtime: 1,
        author_id: None,
        license: None,
        cover: None,
    };
    upsert(
        &pool,
        &PostRow {
            slug: "p_alice".into(),
            author_id: Some(alice),
            ..base.clone()
        },
    )
    .await
    .unwrap();
    upsert(
        &pool,
        &PostRow {
            slug: "p_bob".into(),
            author_id: Some(bob),
            ..base.clone()
        },
    )
    .await
    .unwrap();
    upsert(
        &pool,
        &PostRow {
            slug: "p_anon".into(),
            author_id: None,
            ..base.clone()
        },
    )
    .await
    .unwrap();

    let keys = vec![
        ("s".to_string(), "c".to_string(), "p_alice".to_string()),
        ("s".to_string(), "c".to_string(), "p_bob".to_string()),
        ("s".to_string(), "c".to_string(), "p_anon".to_string()),
        ("s".to_string(), "c".to_string(), "p_missing".to_string()),
    ];
    let map = find_author_ids(&pool, &keys).await.unwrap();

    // Batched result equals the per-post result for every key.
    for (space, category, slug) in &keys {
        let single = find_author_id(&pool, space, category, slug).await.unwrap();
        assert_eq!(
            map.get(&(space.clone(), category.clone(), slug.clone()))
                .copied(),
            single
        );
    }
    assert_eq!(
        map.get(&("s".into(), "c".into(), "p_alice".into()))
            .copied(),
        Some(alice)
    );
    assert_eq!(
        map.get(&("s".into(), "c".into(), "p_bob".into())).copied(),
        Some(bob)
    );
    assert!(
        !map.contains_key(&("s".into(), "c".into(), "p_anon".into())),
        "NULL author omitted"
    );
    assert!(
        !map.contains_key(&("s".into(), "c".into(), "p_missing".into())),
        "absent post omitted"
    );
}

/// Empty input must not issue a query and must return an empty map.
#[tokio::test]
async fn test_find_author_ids_empty_input() {
    let pool = test_database().await;
    let map = find_author_ids(&pool, &[]).await.unwrap();
    assert!(map.is_empty());
}

/// Exercise the chunk boundary: more keys than the 300-per-query chunk
/// size must still resolve every authored post correctly.
#[tokio::test]
async fn test_find_author_ids_spans_multiple_chunks() {
    let pool = test_database().await;
    let uid = crate::users::create(&pool, "chunk_author", "$2b$hash", crate::users::Role::User)
        .await
        .unwrap();
    let base = PostRow {
        space: "s".into(),
        category: "c".into(),
        slug: String::new(),
        title: "T".into(),
        date: "2026-01-01".into(),
        summary: None,
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".into(),
        parent_category: None,
        parent_slug: None,
        tags: "[]".into(),
        file_mtime: 1,
        author_id: Some(uid),
        license: None,
        cover: None,
    };
    let mut keys = Vec::new();
    for i in 0..701 {
        let slug = format!("post-{i}");
        upsert(
            &pool,
            &PostRow {
                slug: slug.clone(),
                ..base.clone()
            },
        )
        .await
        .unwrap();
        keys.push(("s".to_string(), "c".to_string(), slug));
    }
    let map = find_author_ids(&pool, &keys).await.unwrap();
    assert_eq!(map.len(), 701);
    assert!(map.values().all(|&id| id == uid));
}

// ── find_titles (batched) ──────────────────────────────────────────────────

/// The batched title lookup must agree with N individual `find_title`
/// calls: existing posts map to their title, absent keys are omitted.
#[tokio::test]
async fn test_find_titles_matches_per_post_lookup() {
    let pool = test_database().await;
    let base = PostRow {
        space: "s".into(),
        category: "c".into(),
        slug: String::new(),
        title: String::new(),
        date: "2026-01-01".into(),
        summary: None,
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".into(),
        parent_category: None,
        parent_slug: None,
        tags: "[]".into(),
        file_mtime: 1,
        author_id: None,
        license: None,
        cover: None,
    };
    upsert(
        &pool,
        &PostRow {
            slug: "one".into(),
            title: "First".into(),
            ..base.clone()
        },
    )
    .await
    .unwrap();
    upsert(
        &pool,
        &PostRow {
            slug: "two".into(),
            title: "Second".into(),
            ..base.clone()
        },
    )
    .await
    .unwrap();

    let keys = vec![
        ("s".to_string(), "c".to_string(), "one".to_string()),
        ("s".to_string(), "c".to_string(), "two".to_string()),
        ("s".to_string(), "c".to_string(), "missing".to_string()),
    ];
    let map = find_titles(&pool, &keys).await.unwrap();

    assert_eq!(map.len(), 2);
    for (space, category, slug) in &keys {
        let single = find_title(&pool, space, category, slug).await.unwrap();
        assert_eq!(
            map.get(&(space.clone(), category.clone(), slug.clone()))
                .cloned(),
            single
        );
    }
    assert_eq!(
        map.get(&("s".into(), "c".into(), "one".into()))
            .map(String::as_str),
        Some("First")
    );
    assert!(!map.contains_key(&("s".into(), "c".into(), "missing".into())));
}

#[tokio::test]
async fn test_find_titles_empty_input() {
    let pool = test_database().await;
    assert!(find_titles(&pool, &[]).await.unwrap().is_empty());
}

// ── find_post_metadata_many (batched) ──────────────────────────────────────

/// The batched metadata lookup must agree with N individual
/// `find_post_metadata` calls: existing posts map to their visibility /
/// draft / author_id, absent keys are omitted.
#[tokio::test]
async fn test_find_post_metadata_many_matches_per_post() {
    let pool = test_database().await;
    let uid = crate::users::create(&pool, "meta_author", "$2b$hash", crate::users::Role::User)
        .await
        .unwrap();
    let base = PostRow {
        space: "s".into(),
        category: "c".into(),
        slug: String::new(),
        title: "T".into(),
        date: "2026-01-01".into(),
        summary: None,
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".into(),
        parent_category: None,
        parent_slug: None,
        tags: "[]".into(),
        file_mtime: 1,
        author_id: None,
        license: None,
        cover: None,
    };
    upsert(
        &pool,
        &PostRow {
            slug: "pub".into(),
            visibility: PostVisibility::Public,
            draft: false,
            author_id: Some(uid),
            ..base.clone()
        },
    )
    .await
    .unwrap();
    upsert(
        &pool,
        &PostRow {
            slug: "draft".into(),
            visibility: PostVisibility::Private,
            draft: true,
            author_id: None,
            ..base.clone()
        },
    )
    .await
    .unwrap();

    let keys = vec![
        ("s".to_string(), "c".to_string(), "pub".to_string()),
        ("s".to_string(), "c".to_string(), "draft".to_string()),
        ("s".to_string(), "c".to_string(), "gone".to_string()),
    ];
    let map = find_post_metadata_many(&pool, &keys).await.unwrap();

    assert_eq!(map.len(), 2);
    for (space, category, slug) in &keys {
        let single = find_post_metadata(&pool, space, category, slug)
            .await
            .unwrap();
        let batched = map.get(&(space.clone(), category.clone(), slug.clone()));
        assert_eq!(
            batched.map(|m| (m.visibility.clone(), m.draft, m.author_id)),
            single.map(|m| (m.visibility, m.draft, m.author_id))
        );
    }
    let draft = map.get(&("s".into(), "c".into(), "draft".into())).unwrap();
    assert!(
        draft.draft && draft.visibility == PostVisibility::Private && draft.author_id.is_none()
    );
    assert!(!map.contains_key(&("s".into(), "c".into(), "gone".into())));
}

#[tokio::test]
async fn test_find_post_metadata_many_empty_input() {
    let pool = test_database().await;
    assert!(
        find_post_metadata_many(&pool, &[])
            .await
            .unwrap()
            .is_empty()
    );
}
