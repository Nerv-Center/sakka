//! Which file posts the scheduler publishes by removing their time.

use super::*;
use crate::test_support::{cleanup, pool};

#[tokio::test]
async fn an_authored_post_outside_a_blog_keeps_its_time() {
    let pool = pool().await;
    let author = crate::users::create(&pool, "author", "test", crate::users::Role::User)
        .await
        .unwrap();
    for kind in ["blog", "wiki"] {
        sqlx::query(sq(
            "INSERT INTO spaces(slug,name,space_type) VALUES($1,$1,$1)",
        ))
        .bind(kind)
        .execute(&pool)
        .await
        .unwrap();
        for (slug, author) in [("owned", Some(author)), ("unowned", None)] {
            sqlx::query(sq(
                "INSERT INTO posts(space,category,slug,title,date,file_mtime,author_id) \
                 VALUES($1,'general',$2,$2,'2026-10-27',0,$3)",
            ))
            .bind(kind)
            .bind(slug)
            .bind(author)
            .execute(&pool)
            .await
            .unwrap();
        }
    }
    let mut tx = crate::begin_write(&pool).await.unwrap();
    for (space, slug, expected) in [
        ("blog", "owned", true),
        ("blog", "unowned", true),
        ("wiki", "owned", false),
        ("wiki", "unowned", true),
        ("wiki", "not-indexed", true),
    ] {
        let publishes = scheduler_publishes(&mut tx, space, "general", slug)
            .await
            .unwrap();
        assert_eq!(publishes, expected, "{space}/{slug}");
    }
    drop(tx);
    cleanup(pool).await;
}
