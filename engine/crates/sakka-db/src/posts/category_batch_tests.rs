//! Bounded category-record carries preserve identities while making progress.

use super::category_record_tests::{assert_head, create, fixture, trash};
use crate::post_documents::DocumentError;
use crate::posts::{
    CarryBatch, active_heads_in_category_page_in, carry_category_records_batch_in,
    managed_slugs_among_in, managed_slugs_in_category_in,
};
use crate::publications::posts::tests::public_output_tests::publish;
use crate::{Pool, sq};

async fn carry_batch(p: &Pool, limit: i64) -> Result<CarryBatch, DocumentError> {
    let mut tx = crate::content_references::begin_write(p).await.unwrap();
    let result =
        carry_category_records_batch_in(&mut tx, "news", "articles", "general", limit).await;
    match result {
        Ok(batch) => {
            tx.commit().await.unwrap();
            Ok(batch)
        }
        Err(error) => Err(error),
    }
}

#[tokio::test]
async fn batch_carry_moves_at_most_the_limit_and_reports_done() {
    let (p, a, entry) = fixture().await;
    let mut posts = vec![entry];
    for slug in ["b", "c", "d", "e"] {
        let post = create(&p, &a, slug).await;
        publish(&p, &a, &post.post_id, &post.draft_revision, slug).await;
        posts.push(post);
    }
    for post in &posts {
        trash(&p, &a, post).await;
    }

    assert_eq!(
        carry_batch(&p, 2).await.unwrap(),
        CarryBatch::Carried { done: false }
    );
    let heads: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM post_document_heads WHERE space='news' AND category='general'",
    ))
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(heads, 2);

    assert_eq!(
        carry_batch(&p, 2).await.unwrap(),
        CarryBatch::Carried { done: false }
    );

    let mut calls = 2;
    loop {
        calls += 1;
        let result = carry_batch(&p, 2).await.unwrap();
        assert!(calls <= 10, "carry did not finish in ten calls");
        if result == (CarryBatch::Carried { done: true }) {
            break;
        }
        assert_eq!(result, CarryBatch::Carried { done: false });
    }

    for post in &posts {
        assert_head(&p, &post.post_id, "general").await;
    }
    for table in [
        "post_document_heads",
        "post_published_sources",
        "post_route_reservations",
    ] {
        let count: i64 = match table {
            "post_document_heads" => {
                sqlx::query_scalar(sq("SELECT COUNT(*) FROM post_document_heads
                 WHERE space='news' AND category='articles'"))
                .fetch_one(&p)
                .await
                .unwrap()
            }
            "post_published_sources" => {
                sqlx::query_scalar(sq("SELECT COUNT(*) FROM post_published_sources
                 WHERE space='news' AND category='articles'"))
                .fetch_one(&p)
                .await
                .unwrap()
            }
            "post_route_reservations" => {
                sqlx::query_scalar(sq("SELECT COUNT(*) FROM post_route_reservations
                 WHERE space='news' AND category='articles'"))
                .fetch_one(&p)
                .await
                .unwrap()
            }
            _ => unreachable!(),
        };
        assert_eq!(count, 0, "rows remain in {table}");
    }
    crate::test_support::cleanup(p).await;
}

#[tokio::test]
async fn batch_carry_reports_a_collision_before_changing_the_batch() {
    let (p, a, entry) = fixture().await;
    let second = create(&p, &a, "second").await;
    publish(&p, &a, &second.post_id, &second.draft_revision, "second").await;
    trash(&p, &a, &entry).await;
    trash(&p, &a, &second).await;
    sqlx::query(sq(
        "INSERT INTO posts(space,category,slug,title,date,file_mtime)
         VALUES('news','general','second','Second','2026-11-13',0)",
    ))
    .execute(&p)
    .await
    .unwrap();

    assert_eq!(
        carry_batch(&p, 2).await.unwrap(),
        CarryBatch::Collision {
            slug: "second".into()
        }
    );
    assert_head(&p, &entry.post_id, "articles").await;
    assert_head(&p, &second.post_id, "articles").await;
    crate::test_support::cleanup(p).await;
}

#[tokio::test]
async fn batch_carry_waits_for_publishing() {
    let (p, a, first) = fixture().await;
    crate::publications::posts::enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();

    assert!(matches!(
        carry_batch(&p, 2).await,
        Err(DocumentError::PublishingInProgress)
    ));
    assert_head(&p, &first.post_id, "articles").await;
    crate::test_support::cleanup(p).await;
}

#[tokio::test]
async fn managed_slugs_hold_tombstones_and_reservations_but_only_active_heads_are_here() {
    let (p, a, entry) = fixture().await;
    let gone = create(&p, &a, "gone").await;
    publish(&p, &a, &gone.post_id, &gone.draft_revision, "gone").await;
    trash(&p, &a, &gone).await;
    let other = create(&p, &a, "other").await;
    sqlx::query(sq("INSERT INTO post_route_reservations
         (space,category,slug,post_id,category_key,slug_key)
         VALUES('news','articles','held',$1,'articles','held')"))
    .bind(&other.post_id)
    .execute(&p)
    .await
    .unwrap();

    let mut tx = crate::content_references::begin_write(&p).await.unwrap();
    let managed = managed_slugs_in_category_in(&mut tx, "news", "articles")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert!(managed.holds(&entry.location.slug));
    assert!(managed.active_here(&entry.location.slug));
    assert!(managed.holds("gone"));
    assert!(!managed.active_here("gone"));
    assert!(managed.holds("held"));
    assert!(!managed.active_here("held"));
    assert!(managed.holds("Entry"));
    assert!(!managed.active_here("Entry"));
    assert!(!managed.holds("missing"));
    crate::test_support::cleanup(p).await;
}

#[tokio::test]
async fn managed_slugs_among_reads_only_the_given_slugs() {
    let (p, a, first) = fixture().await;
    let second = create(&p, &a, "second").await;
    sqlx::query(sq("INSERT INTO post_route_reservations
         (space,category,slug,post_id,category_key,slug_key)
         VALUES('news','articles','held',$1,'articles','held')"))
    .bind(&second.post_id)
    .execute(&p)
    .await
    .unwrap();

    let mut tx = crate::content_references::begin_write(&p).await.unwrap();
    let managed = managed_slugs_among_in(&mut tx, "news", "articles", &["entry".into()])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert!(managed.holds(&first.location.slug));
    assert!(managed.active_here(&first.location.slug));
    assert!(!managed.holds(&second.location.slug));
    assert!(!managed.active_here(&second.location.slug));
    assert!(!managed.holds("held"));
    assert!(!managed.active_here("held"));
    crate::test_support::cleanup(p).await;
}

#[tokio::test]
async fn active_heads_page_leaves_out_and_limits() {
    let (p, a, _) = fixture().await;
    for slug in ["a", "b", "c", "d", "e"] {
        create(&p, &a, slug).await;
    }
    sqlx::query(sq("UPDATE post_document_heads SET deleted_at=1
         WHERE space='news' AND category='articles' AND slug='e'"))
    .execute(&p)
    .await
    .unwrap();

    let mut tx = crate::content_references::begin_write(&p).await.unwrap();
    let page = active_heads_in_category_page_in(&mut tx, "news", "articles", &["b".into()], 2)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(page, vec!["a".to_owned(), "c".to_owned()]);
    crate::test_support::cleanup(p).await;
}
