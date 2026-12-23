//! Metadata storage, cleanup and rename behavior.

use super::*;
use crate::media::MediaRow;

fn row_for(filename: &str, is_private: bool, uploaded_by: Option<i64>) -> MediaRow {
    MediaRow {
        filename: filename.to_owned(),
        content_type: "image/png".to_owned(),
        size: 8,
        sha256: format!("sha256-{filename}"),
        uploaded_at: 1,
        uploaded_by,
        backend: "local".to_owned(),
        is_private,
        probe_json: None,
    }
}

async fn fixture(filename: &str, is_private: bool) -> (Pool, i64, MediaRow) {
    let pool = crate::test_support::pool().await;
    let owner = crate::users::create(&pool, "owner", "*", crate::users::Role::User)
        .await
        .unwrap();
    let row = row_for(filename, is_private, Some(owner));
    crate::media::upsert(&pool, &row).await.unwrap();
    (pool, owner, row)
}

async fn add_media(pool: &Pool, owner: i64, filename: &str, is_private: bool) -> MediaRow {
    let row = row_for(filename, is_private, Some(owner));
    crate::media::upsert(pool, &row).await.unwrap();
    row
}

async fn apply(
    pool: &Pool,
    filename: &str,
    patch: MetadataPatch,
    user_id: Option<i64>,
) -> MediaMetadata {
    let mut tx = crate::begin_write(pool).await.unwrap();
    let metadata = apply_in(&mut tx, filename, &patch, user_id).await.unwrap();
    tx.commit().await.unwrap();
    metadata
}

#[tokio::test]
async fn apply_then_get_round_trips() {
    let (pool, owner, _) = fixture("cat.png", false).await;
    apply(
        &pool,
        "cat.png",
        MetadataPatch {
            alt_text: Some(Some("A cat".into())),
            caption: Some(Some("On a wall".into())),
            focal: Some(Some(FocalPoint { x: 2500, y: 7500 })),
        },
        Some(owner),
    )
    .await;

    let metadata = get(&pool, "cat.png").await.unwrap().unwrap();
    assert_eq!(metadata.alt_text.as_deref(), Some("A cat"));
    assert_eq!(metadata.caption.as_deref(), Some("On a wall"));
    assert_eq!(metadata.focal, Some(FocalPoint { x: 2500, y: 7500 }));
    assert_eq!(metadata.updated_by, Some(owner));
}

#[tokio::test]
async fn patch_leaves_unnamed_fields() {
    let (pool, owner, _) = fixture("patch.png", false).await;
    apply(
        &pool,
        "patch.png",
        MetadataPatch {
            alt_text: Some(Some("A cat".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;
    apply(
        &pool,
        "patch.png",
        MetadataPatch {
            caption: Some(Some("On a wall".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;

    let metadata = get(&pool, "patch.png").await.unwrap().unwrap();
    assert_eq!(metadata.alt_text.as_deref(), Some("A cat"));
    assert_eq!(metadata.caption.as_deref(), Some("On a wall"));
}

#[tokio::test]
async fn text_is_trimmed() {
    let (pool, owner, _) = fixture("trim.png", false).await;
    apply(
        &pool,
        "trim.png",
        MetadataPatch {
            alt_text: Some(Some("  A cat  ".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;

    assert_eq!(
        get(&pool, "trim.png")
            .await
            .unwrap()
            .unwrap()
            .alt_text
            .as_deref(),
        Some("A cat")
    );
}

#[tokio::test]
async fn empty_text_clears() {
    let (pool, owner, _) = fixture("empty.png", false).await;
    apply(
        &pool,
        "empty.png",
        MetadataPatch {
            alt_text: Some(Some("A cat".into())),
            caption: Some(Some("On a wall".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;
    apply(
        &pool,
        "empty.png",
        MetadataPatch {
            alt_text: Some(Some("   ".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;

    let metadata = get(&pool, "empty.png").await.unwrap().unwrap();
    assert_eq!(metadata.alt_text, None);
    assert_eq!(metadata.caption.as_deref(), Some("On a wall"));
}

#[tokio::test]
async fn all_unset_removes_the_row() {
    let (pool, owner, _) = fixture("clear.png", false).await;
    apply(
        &pool,
        "clear.png",
        MetadataPatch {
            alt_text: Some(Some("A cat".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;
    let cleared = apply(
        &pool,
        "clear.png",
        MetadataPatch {
            alt_text: Some(None),
            ..Default::default()
        },
        Some(owner),
    )
    .await;

    assert_eq!(cleared.alt_text, None);
    assert_eq!(cleared.caption, None);
    assert_eq!(cleared.focal, None);
    assert_eq!(get(&pool, "clear.png").await.unwrap(), None);
}

#[tokio::test]
async fn focal_point_out_of_range_is_refused() {
    let (pool, owner, _) = fixture("focal-range.png", false).await;
    add_media(&pool, owner, "focal-one-sided.png", false).await;
    assert_eq!(FocalPoint::new(10_001, 0), None);
    assert_eq!(FocalPoint::new(0, 10_001), None);
    assert_eq!(
        FocalPoint::new(10_000, 10_000),
        Some(FocalPoint {
            x: 10_000,
            y: 10_000
        })
    );

    let out_of_range = sqlx::query(crate::sq(
        "INSERT INTO media_metadata (filename, focal_x, focal_y, updated_at)
         VALUES ($1, 10001, 0, 1)",
    ))
    .bind("focal-range.png")
    .execute(&pool)
    .await;
    assert!(out_of_range.is_err());

    let one_sided = sqlx::query(crate::sq(
        "INSERT INTO media_metadata (filename, focal_x, focal_y, updated_at)
         VALUES ($1, 5, NULL, 1)",
    ))
    .bind("focal-one-sided.png")
    .execute(&pool)
    .await;
    assert!(one_sided.is_err());
}

#[tokio::test]
async fn deleting_media_deletes_metadata() {
    let (pool, owner, _) = fixture("delete.png", false).await;
    apply(
        &pool,
        "delete.png",
        MetadataPatch {
            alt_text: Some(Some("A cat".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;

    crate::media::delete(&pool, "delete.png").await.unwrap();
    assert_eq!(get(&pool, "delete.png").await.unwrap(), None);
}

#[tokio::test]
async fn apply_for_a_missing_file_fails() {
    let pool = crate::test_support::pool().await;
    let owner = crate::users::create(&pool, "owner", "*", crate::users::Role::User)
        .await
        .unwrap();
    let mut tx = crate::begin_write(&pool).await.unwrap();
    let result = apply_in(
        &mut tx,
        "missing.png",
        &MetadataPatch {
            alt_text: Some(Some("A cat".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn get_many_returns_only_files_with_metadata() {
    let (pool, owner, _) = fixture("one.png", false).await;
    add_media(&pool, owner, "two.png", false).await;
    add_media(&pool, owner, "three.png", false).await;
    apply(
        &pool,
        "one.png",
        MetadataPatch {
            alt_text: Some(Some("One".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;
    apply(
        &pool,
        "two.png",
        MetadataPatch {
            caption: Some(Some("Two".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;

    let names = vec!["one.png".into(), "two.png".into(), "three.png".into()];
    let metadata = get_many(&pool, &names).await.unwrap();
    assert_eq!(metadata.len(), 2);
    assert!(metadata.contains_key("one.png"));
    assert!(metadata.contains_key("two.png"));
    assert!(!metadata.contains_key("three.png"));
}

#[tokio::test]
async fn rename_row_carries_metadata() {
    let (pool, owner, _) = fixture("a/x.png", false).await;
    apply(
        &pool,
        "a/x.png",
        MetadataPatch {
            alt_text: Some(Some("A cat".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;
    let new_row = row_for("a/y.png", false, Some(owner));
    let mut tx = pool.begin().await.unwrap();
    crate::media::rename::rename_row(&mut tx, "a/x.png", &new_row)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        get(&pool, "a/y.png")
            .await
            .unwrap()
            .unwrap()
            .alt_text
            .as_deref(),
        Some("A cat")
    );
    assert_eq!(get(&pool, "a/x.png").await.unwrap(), None);
    assert!(
        crate::media::find(&pool, "a/x.png")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn rename_row_to_the_same_name_keeps_the_row() {
    let (pool, owner, _) = fixture("x.png", false).await;
    apply(
        &pool,
        "x.png",
        MetadataPatch {
            alt_text: Some(Some("A cat".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;
    let same_row = row_for("x.png", false, Some(owner));
    let mut tx = pool.begin().await.unwrap();
    crate::media::rename::rename_row(&mut tx, "x.png", &same_row)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert!(crate::media::find(&pool, "x.png").await.unwrap().is_some());
    assert_eq!(
        get(&pool, "x.png")
            .await
            .unwrap()
            .unwrap()
            .alt_text
            .as_deref(),
        Some("A cat")
    );
}

#[tokio::test]
async fn move_rows_carries_metadata() {
    let (pool, owner, _) = fixture("a/x.png", false).await;
    apply(
        &pool,
        "a/x.png",
        MetadataPatch {
            alt_text: Some(Some("A cat".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;
    let moves = vec![("a/x.png".to_owned(), row_for("b/x.png", false, Some(owner)))];
    crate::media::move_rows(&pool, &moves).await.unwrap();

    assert_eq!(
        get(&pool, "b/x.png")
            .await
            .unwrap()
            .unwrap()
            .alt_text
            .as_deref(),
        Some("A cat")
    );
}

#[tokio::test]
async fn for_render_reports_storage_and_privacy() {
    let (pool, owner, _) = fixture("private.png", true).await;
    add_media(&pool, owner, "public.png", false).await;
    add_media(&pool, owner, "caption-only.png", false).await;
    apply(
        &pool,
        "private.png",
        MetadataPatch {
            alt_text: Some(Some("Private cat".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;
    apply(
        &pool,
        "public.png",
        MetadataPatch {
            focal: Some(Some(FocalPoint { x: 100, y: 200 })),
            ..Default::default()
        },
        Some(owner),
    )
    .await;
    apply(
        &pool,
        "caption-only.png",
        MetadataPatch {
            caption: Some(Some("Only a caption".into())),
            ..Default::default()
        },
        Some(owner),
    )
    .await;

    add_media(&pool, owner, "plain.png", false).await;
    sqlx::query("UPDATE media SET backend = 'cold' WHERE filename = 'plain.png'")
        .execute(&pool)
        .await
        .unwrap();

    let described = for_render(&pool).await.unwrap();
    assert_eq!(described.len(), 2);
    let facts = for_render_all(&pool).await.unwrap();
    assert_eq!(facts.len(), 4);
    for (filename, file) in described {
        assert_eq!(file, facts[&filename], "{filename}");
    }
    assert_eq!(
        facts.get("private.png").map(|facts| facts.is_private),
        Some(true)
    );
    assert_eq!(
        facts.get("public.png").map(|facts| facts.is_private),
        Some(false)
    );
    assert_eq!(facts["caption-only.png"].alt_text, None);
    assert_eq!(facts["plain.png"].backend, "cold");
    assert_eq!(facts["plain.png"].focal, None);

    let named = ["plain.png".to_owned(), "missing.png".to_owned()];
    let some = for_render_many(&pool, &named).await.unwrap();
    assert_eq!(
        some,
        HashMap::from([("plain.png".to_owned(), facts["plain.png"].clone())])
    );
}
