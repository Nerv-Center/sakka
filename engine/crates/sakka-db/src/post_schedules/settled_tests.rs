//! Which passed publication times stay in force when their author is refused.

use super::*;
use crate::test_support::{allow_write, cleanup, pool, reject_write};

const DUE: &str = "2020-01-01T00:00:00Z";
/// Spaces and whether the document store manages their posts: a managed post,
/// a file post outside a blog, and a file post in a blog.
const KINDS: [(&str, &str, bool); 3] = [
    ("managed", "blog", true),
    ("wiki", "wiki", false),
    ("files", "blog", false),
];
const AUTHORS: [&str; 3] = ["kept", "disabled", "removed"];

fn at(time: &str) -> jiff::Timestamp {
    time.parse().unwrap()
}

/// One due post by each author in each space of [`KINDS`]. Every author may
/// publish.
async fn fixture() -> Pool {
    let pool = pool().await;
    for (space, kind, _) in KINDS {
        sqlx::query(sq(
            "INSERT INTO spaces(slug,name,space_type,visibility) VALUES($1,$1,$2,'public')",
        ))
        .bind(space)
        .bind(kind)
        .execute(&pool)
        .await
        .unwrap();
    }
    for author in AUTHORS {
        let id = crate::users::create(&pool, author, "test", crate::users::Role::User)
            .await
            .unwrap();
        for (space, _, managed) in KINDS {
            crate::permissions::set(&pool, id, space, "author")
                .await
                .unwrap();
            post(&pool, space, author, id, DUE).await;
            if managed {
                reserve(&pool, space, author, id).await;
            }
        }
    }
    pool
}

async fn post(pool: &Pool, space: &str, slug: &str, author: i64, publish_at: &str) {
    sqlx::query(sq(
        "INSERT INTO posts(space,category,slug,title,date,file_mtime,author_id,publish_at) \
         VALUES($1,'general',$2,$2,'2020-01-01',0,$3,$4)",
    ))
    .bind(space)
    .bind(slug)
    .bind(author)
    .bind(publish_at)
    .execute(pool)
    .await
    .unwrap();
}

async fn reserve(pool: &Pool, space: &str, slug: &str, author: i64) {
    sqlx::query(sq("INSERT INTO post_document_heads(post_id,space,category,slug,owner_id,draft_revision,created_at) VALUES($1,$2,'general',$1,$3,1,0)"))
        .bind(slug)
        .bind(space)
        .bind(author)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(sq("INSERT INTO post_route_reservations(space,category,slug,post_id,category_key,slug_key) VALUES($1,'general',$2,$2,'general',$2)"))
        .bind(space)
        .bind(slug)
        .execute(pool)
        .await
        .unwrap();
}

async fn refuse(pool: &Pool) {
    set_disabled(pool, true).await;
    sqlx::query(
        "DELETE FROM space_permissions WHERE user_id=(SELECT id FROM users WHERE username='removed')",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn set_disabled(pool: &Pool, disabled: bool) {
    sqlx::query(sq("UPDATE users SET disabled=$1 WHERE username='disabled'"))
        .bind(disabled)
        .execute(pool)
        .await
        .unwrap();
}

/// The public posts of `space`. Reads from a source and from the database must
/// agree on each.
async fn public(pool: &Pool, space: &str) -> Vec<String> {
    let rows: Vec<(String, String)> = sqlx::query_as(sq(
        "SELECT slug,publish_at FROM posts WHERE space=$1 ORDER BY slug",
    ))
    .bind(space)
    .fetch_all(pool)
    .await
    .unwrap();
    let refused = refused_authors(pool).await.unwrap();
    let mut public = Vec::new();
    for (slug, publish_at) in rows {
        let row = crate::posts::find_post_metadata(pool, space, "general", &slug)
            .await
            .unwrap()
            .unwrap();
        let location = PostLocation {
            space: space.into(),
            category: "general".into(),
            slug: slug.clone(),
        };
        assert_eq!(
            row.refused,
            refused.refuses(&location, Some(&publish_at)),
            "{space}/{slug}"
        );
        if !row.is_unpublished() {
            public.push(slug);
        }
    }
    public
}

async fn record(pool: &Pool) -> Option<String> {
    crate::settings::get(pool, SETTLED).await.unwrap()
}

const ALL: [&str; 3] = ["disabled", "kept", "removed"];

async fn assert_first_start(pool: &Pool, when: &str) {
    assert_eq!(public(pool, "managed").await, ALL, "{when}");
    assert_eq!(public(pool, "wiki").await, ALL, "{when}");
    assert_eq!(public(pool, "files").await, ["kept"], "{when}");
}

#[tokio::test]
async fn the_first_start_keeps_public_what_may_have_been_public() {
    let pool = fixture().await;
    refuse(&pool).await;
    assert_first_start(&pool, "before the first start").await;
    assert_eq!(record(&pool).await, None);

    let now = dates::now();
    assert!(settle_first_start(&pool, now).await.unwrap());
    assert_first_start(&pool, "after the first start").await;
    let first = record(&pool).await;
    assert_eq!(
        first,
        Some(format!(
            "{}\nfiles/general/disabled\nfiles/general/removed\n",
            now.as_second()
        ))
    );
    cleanup(pool).await;
}

#[tokio::test]
async fn a_second_start_changes_nothing() {
    let pool = fixture().await;
    assert!(
        settle_first_start(&pool, at("2019-01-01T00:00:00Z"))
            .await
            .unwrap()
    );
    let first = record(&pool).await;
    refuse(&pool).await;
    assert!(!settle_first_start(&pool, dates::now()).await.unwrap());
    assert_eq!(record(&pool).await, first);
    for (space, _, _) in KINDS {
        assert_eq!(public(&pool, space).await, ["kept"], "{space}");
    }
    cleanup(pool).await;
}

#[tokio::test]
async fn a_first_start_that_stopped_part_way_runs_again() {
    let pool = fixture().await;
    refuse(&pool).await;
    reject_write(&pool, "settings", "INSERT").await;
    assert!(settle_first_start(&pool, dates::now()).await.is_err());
    assert_eq!(record(&pool).await, None);
    assert_first_start(&pool, "after the stop").await;

    allow_write(&pool, "settings", "INSERT").await;
    assert!(settle_first_start(&pool, dates::now()).await.unwrap());
    assert_first_start(&pool, "after the repeat").await;
    cleanup(pool).await;
}

#[tokio::test]
async fn two_servers_starting_together_settle_once() {
    let pool = fixture().await;
    let now = dates::now();
    let (one, two) = tokio::join!(
        settle_first_start(&pool, now),
        settle_first_start(&pool, now)
    );
    assert_ne!(one.unwrap(), two.unwrap());
    cleanup(pool).await;
}

#[tokio::test]
async fn a_time_settled_while_the_author_could_publish_stays_in_force() {
    let pool = fixture().await;
    settle_first_start(&pool, at("2019-01-01T00:00:00Z"))
        .await
        .unwrap();
    let settled = settle_due_posts(&pool, dates::now(), &[]).await.unwrap();
    assert_eq!(settled, SettledPosts::default());
    refuse(&pool).await;
    for (space, _, _) in KINDS {
        assert_eq!(public(&pool, space).await, ALL, "{space}");
    }
    let settled = settle_due_posts(&pool, dates::now(), &[]).await.unwrap();
    assert_eq!(settled, SettledPosts::default());
    cleanup(pool).await;
}

/// The same tick settles the times of the other authors, and a refused post
/// that cannot be made a draft stays off the site.
#[tokio::test]
async fn a_time_that_passed_for_a_refused_author_is_not_settled() {
    let pool = fixture().await;
    settle_first_start(&pool, at("2019-01-01T00:00:00Z"))
        .await
        .unwrap();
    refuse(&pool).await;
    let mut held = 6;
    for _ in 0..2 {
        let settled = settle_due_posts(&pool, dates::now(), &[]).await.unwrap();
        assert_eq!(settled, SettledPosts { withdrawn: 0, held });
        for (space, _, _) in KINDS {
            assert_eq!(public(&pool, space).await, ["kept"], "{space}");
        }
        held = 0;
    }
    set_disabled(&pool, false).await;
    settle_due_posts(&pool, dates::now(), &[]).await.unwrap();
    for (space, _, _) in KINDS {
        assert_eq!(public(&pool, space).await, ["disabled", "kept"], "{space}");
    }
    cleanup(pool).await;
}

#[tokio::test]
async fn a_clock_set_back_changes_nothing() {
    let pool = fixture().await;
    refuse(&pool).await;
    settle_first_start(&pool, dates::now()).await.unwrap();
    let before = record(&pool).await;
    settle_due_posts(&pool, at("2019-01-01T00:00:00Z"), &[])
        .await
        .unwrap();
    assert_eq!(record(&pool).await, before);
    assert_first_start(&pool, "after the clock was set back").await;
    cleanup(pool).await;
}
