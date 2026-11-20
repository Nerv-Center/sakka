//! Post index and contributor synchronization regressions.
use super::*;
use crate::test_support::pool as test_database;
use tempfile::TempDir;

#[tokio::test]
async fn test_upsert_and_list() {
    let pool = test_database().await;

    let row_a = PostRow {
        space: "blog".to_string(),
        category: "general".to_string(),
        slug: "hello".to_string(),
        title: "Hello".to_string(),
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
        file_mtime: 1000,
        author_id: None,
        license: None,
        cover: None,
    };
    let row_b = PostRow {
        slug: "world".to_string(),
        title: "World".to_string(),
        date: "2026-02-01".to_string(),
        file_mtime: 2000,
        ..row_a.clone()
    };

    upsert(&pool, &row_a).await.unwrap();
    upsert(&pool, &row_b).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows.len(), 2);
    // Ordered by date DESC
    assert_eq!(rows[0].slug, "world");
    assert_eq!(rows[1].slug, "hello");
}

#[tokio::test]
async fn test_delete_removes_row() {
    let pool = test_database().await;

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "x".to_string(),
        title: "X".to_string(),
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
    assert_eq!(list_all(&pool, 1000, 0).await.unwrap().len(), 1);

    delete(&pool, "s", "c", "x").await.unwrap();
    assert!(list_all(&pool, 1000, 0).await.unwrap().is_empty());
}

#[tokio::test]
async fn test_list_tags() {
    let pool = test_database().await;

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "p".to_string(),
        title: "P".to_string(),
        date: "2026-01-01".to_string(),
        summary: None,
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".to_string(),
        parent_category: None,
        parent_slug: None,
        tags: r#"["rust","wasm","rust"]"#.to_string(),
        file_mtime: 1,
        author_id: None,
        license: None,
        cover: None,
    };
    upsert(&pool, &row).await.unwrap();

    let tags = list_tags(&pool).await.unwrap();
    // "rust" appears twice (deduped by GROUP BY on json_each values)
    // json_each returns one row per array element so "rust" appears twice
    // COUNT(*) counts rows, so rust=2, wasm=1
    assert_eq!(tags.len(), 2);
    let rust = tags.iter().find(|(t, _)| t == "rust").unwrap();
    let wasm = tags.iter().find(|(t, _)| t == "wasm").unwrap();
    assert_eq!(rust.1, 2);
    assert_eq!(wasm.1, 1);
}

// ── Field-value edge cases ─────────────────────────────────────────────────

/// SQL metacharacters in every text field must be stored and retrieved as-is.
/// Verifies parameterized queries prevent SQL injection attempts.
#[tokio::test]
async fn test_sql_injection_in_fields() {
    let pool = test_database().await;

    let row = PostRow {
        space: "'; DROP TABLE posts; --".to_string(),
        category: "c".to_string(),
        slug: "p".to_string(),
        title: "'; DROP TABLE posts; SELECT '1'='1".to_string(),
        date: "2026-01-01".to_string(),
        summary: Some("UNION SELECT * FROM posts WHERE '1'='1".to_string()),
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post'.to_string(); DROP TABLE posts; --".to_string(),
        parent_category: None,
        parent_slug: None,
        tags: r#"["tag'; DELETE FROM posts;--","normal"]"#.to_string(),
        file_mtime: 1,
        author_id: None,
        license: None,
        cover: None,
    };

    upsert(&pool, &row).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows.len(), 1, "table must survive injection attempts");
    assert_eq!(rows[0].title, "'; DROP TABLE posts; SELECT '1'='1");
    assert_eq!(
        rows[0].summary.as_deref(),
        Some("UNION SELECT * FROM posts WHERE '1'='1")
    );
}

/// Unicode including CJK, emoji, RTL, and combining characters must
/// round-trip through the DB without corruption.
#[tokio::test]
async fn test_unicode_in_fields() {
    let pool = test_database().await;

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "unicode".to_string(),
        title: "日本語 🦀 العربية Ünïcödë".to_string(),
        date: "2026-01-01".to_string(),
        summary: Some("한국어 \u{200f}RTL\u{200e} mixed".to_string()),
        draft: false,
        sticky: false,
        visibility: PostVisibility::Public,
        publish_at: None,
        content_type: "post".to_string(),
        parent_category: None,
        parent_slug: None,
        tags: r#"["rust🦀","日本語","한국어"]"#.to_string(),
        file_mtime: 1,
        author_id: None,
        license: None,
        cover: None,
    };

    upsert(&pool, &row).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "日本語 🦀 العربية Ünïcödë");
    assert_eq!(
        rows[0].summary.as_deref(),
        Some("한국어 \u{200f}RTL\u{200e} mixed")
    );
}

/// Optional fields (summary, publish_at, parent) must round-trip as None,
/// not as empty strings or the text "NULL".
#[tokio::test]
async fn test_none_fields_round_trip() {
    let pool = test_database().await;

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "x".to_string(),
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

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert!(
        rows[0].summary.is_none(),
        "summary must be None, not an empty string"
    );
    assert!(rows[0].publish_at.is_none());
    assert!(rows[0].parent_category.is_none());
    assert!(rows[0].parent_slug.is_none());
}

// ── Upsert / conflict behaviour ────────────────────────────────────────────

/// INSERT OR REPLACE must update all columns, not create a duplicate row.
#[tokio::test]
async fn test_upsert_replaces_on_pk_conflict() {
    let pool = test_database().await;

    // Create real users — author_id is a FK to users(id).
    let original_uid = crate::users::create(
        &pool,
        "original_author",
        "$2b$hash",
        crate::users::Role::User,
    )
    .await
    .unwrap();
    let other_uid =
        crate::users::create(&pool, "other_author", "$2b$hash", crate::users::Role::User)
            .await
            .unwrap();

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "x".to_string(),
        title: "Original".to_string(),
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
        author_id: Some(original_uid),
        license: None,
        cover: None,
    };
    upsert(&pool, &row).await.unwrap();

    let updated = PostRow {
        title: "Updated".to_string(),
        draft: true,
        file_mtime: 2,
        author_id: Some(other_uid), // should be ignored — original author preserved
        ..row
    };
    upsert(&pool, &updated).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows.len(), 1, "must not create duplicate row on conflict");
    assert_eq!(rows[0].title, "Updated");
    assert!(rows[0].draft);
    assert_eq!(rows[0].file_mtime, 2);
    // author_id must not be overwritten on update
    assert_eq!(
        rows[0].author_id,
        Some(original_uid),
        "original author must be preserved on upsert"
    );
}

/// Deleting a row that doesn't exist must succeed silently.
#[tokio::test]
async fn test_delete_nonexistent_is_noop() {
    let pool = test_database().await;
    delete(&pool, "ghost", "phantom", "missing").await.unwrap();
    assert!(list_all(&pool, 1000, 0).await.unwrap().is_empty());
}

// ── list_all ordering ──────────────────────────────────────────────────────

#[tokio::test]
async fn test_list_all_ordered_by_date_desc() {
    let pool = test_database().await;

    for (slug, date) in [
        ("oldest", "2026-01-01"),
        ("newest", "2026-03-01"),
        ("middle", "2026-02-01"),
    ] {
        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: slug.to_string(),
            title: slug.to_uppercase(),
            date: date.to_string(),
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
    }

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows[0].slug, "newest");
    assert_eq!(rows[1].slug, "middle");
    assert_eq!(rows[2].slug, "oldest");
}

// ── list_tags edge cases ───────────────────────────────────────────────────

/// Posts with an empty tags array must not contribute any entries.
#[tokio::test]
async fn test_list_tags_empty_array_contributes_nothing() {
    let pool = test_database().await;

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "untagged".to_string(),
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

    assert!(list_tags(&pool).await.unwrap().is_empty());
}

/// Tags containing unicode, quotes, and special characters must be
/// serialized as valid JSON and round-trip correctly through list_tags.
/// This verifies the invariant maintained by `serde_json::to_string`.
#[tokio::test]
async fn test_list_tags_special_chars_round_trip() {
    let pool = test_database().await;

    let special_tags = vec![
        "rust🦀".to_string(),
        "c++".to_string(),
        "tag with spaces".to_string(),
        "日本語".to_string(),
        r#"tag"with"quotes"#.to_string(),
    ];

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "special".to_string(),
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
        tags: serde_json::to_string(&special_tags).unwrap(),
        file_mtime: 1,
        author_id: None,
        license: None,
        cover: None,
    };
    upsert(&pool, &row).await.unwrap();

    let tags = list_tags(&pool).await.unwrap();
    assert_eq!(tags.len(), 5);
    let names: Vec<&str> = tags.iter().map(|(t, _)| t.as_str()).collect();
    // ORDER BY value — alphabetical
    assert!(names.contains(&"c++"));
    assert!(names.contains(&"rust🦀"));
    assert!(names.contains(&"日本語"));
    assert!(names.contains(&"tag with spaces"));
    assert!(names.contains(&r#"tag"with"quotes"#));
}

// ── Pagination ───────────────────────────────────────────────────────────

#[tokio::test]
async fn test_list_all_pagination() {
    let pool = test_database().await;

    for i in 0..5 {
        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: format!("p{i}"),
            title: format!("Post {i}"),
            date: format!("2026-01-0{}", i + 1),
            summary: None,
            draft: false,
            sticky: false,
            visibility: PostVisibility::Public,
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: i,
            author_id: None,
            license: None,
            cover: None,
        };
        upsert(&pool, &row).await.unwrap();
    }

    let page1 = list_all(&pool, 2, 0).await.unwrap();
    assert_eq!(page1.len(), 2);

    let page2 = list_all(&pool, 2, 2).await.unwrap();
    assert_eq!(page2.len(), 2);

    let page3 = list_all(&pool, 2, 4).await.unwrap();
    assert_eq!(page3.len(), 1);

    let beyond = list_all(&pool, 10, 100).await.unwrap();
    assert!(beyond.is_empty());
}

// ── Cover field ──────────────────────────────────────────────────────────

#[tokio::test]
async fn test_cover_field_round_trip() {
    let pool = test_database().await;

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "covered".to_string(),
        title: "Covered".to_string(),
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
        cover: Some("hero.jpg".to_string()),
    };
    upsert(&pool, &row).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows[0].cover.as_deref(), Some("hero.jpg"));
}

#[tokio::test]
async fn test_cover_field_none_round_trip() {
    let pool = test_database().await;

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "nocov".to_string(),
        title: "No Cover".to_string(),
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

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert!(
        rows[0].cover.is_none(),
        "cover must be None, not empty string"
    );
}

#[tokio::test]
async fn test_cover_field_updated_on_upsert() {
    let pool = test_database().await;

    let row = PostRow {
        space: "s".to_string(),
        category: "c".to_string(),
        slug: "x".to_string(),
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

    let updated = PostRow {
        cover: Some("new-cover.png".to_string()),
        file_mtime: 2,
        ..row
    };
    upsert(&pool, &updated).await.unwrap();

    let rows = list_all(&pool, 1000, 0).await.unwrap();
    assert_eq!(rows[0].cover.as_deref(), Some("new-cover.png"));
}

mod frontmatter;
#[cfg(feature = "sqlite")]
mod fts;
mod lookups;
mod parents;
mod sync_from_dir;
