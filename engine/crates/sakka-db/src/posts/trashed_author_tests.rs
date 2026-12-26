//! Authors kept for posts in the trash.

async fn trashed_post() -> (crate::Pool, crate::posts::PostRow, i64) {
    let pool = crate::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('game','Game')")
        .execute(&pool)
        .await
        .unwrap();
    crate::content_references::backfill(&pool).await.unwrap();
    crate::categories::insert(
        &pool,
        &crate::categories::CategoryRow {
            space: "game".into(),
            slug: "news".into(),
            name: "News".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
    let author = crate::users::create(&pool, "writer", "$2b$hash", crate::users::Role::User)
        .await
        .unwrap();
    let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(
        "---\ntitle='Hello'\ndate='2026-01-01'\n---\nBody",
    )
    .unwrap();
    let post = crate::posts::row_from_fm(
        "game",
        "news",
        "hello",
        &fm,
        std::path::Path::new("absent.typ"),
        Some(author),
    );
    crate::posts::upsert(&pool, &post).await.unwrap();
    crate::posts::trash(&pool, "game", "news", "hello")
        .await
        .unwrap();
    (pool, post, author)
}

async fn kept_authors(pool: &crate::Pool) -> i64 {
    sqlx::query_scalar(crate::sq(
        "SELECT COUNT(author_id) FROM trashed_post_authors",
    ))
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_post_restored_from_the_trash_gets_its_kept_author_back() {
    let (pool, post, author) = trashed_post().await;
    assert_eq!(kept_authors(&pool).await, 1);
    crate::posts::restore(
        &pool,
        &crate::posts::PostRow {
            author_id: None,
            ..post.clone()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        crate::posts::find_author_id(&pool, "game", "news", "hello")
            .await
            .unwrap(),
        Some(author)
    );
    assert_eq!(kept_authors(&pool).await, 0);
}

#[tokio::test]
async fn forgetting_a_trashed_post_drops_its_kept_author() {
    let (pool, _post, _author) = trashed_post().await;
    let mut tx = crate::content_references::begin_write(&pool).await.unwrap();
    crate::posts::forget_trashed_in(&mut tx, "game", "news", "hello")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(kept_authors(&pool).await, 0);
}

#[tokio::test]
async fn a_post_restored_after_its_author_was_deleted_has_no_author() {
    let (pool, post, author) = trashed_post().await;
    crate::users::delete(&pool, author).await.unwrap();
    assert_eq!(kept_authors(&pool).await, 0);
    crate::posts::restore(
        &pool,
        &crate::posts::PostRow {
            author_id: None,
            ..post.clone()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        crate::posts::find_author_id(&pool, "game", "news", "hello")
            .await
            .unwrap(),
        None
    );
}
