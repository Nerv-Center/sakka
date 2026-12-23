//! A file post whose publication time has passed stays out of every read of
//! the database while its author may not publish it. No scheduler runs here,
//! so each check covers the time between the publication time and its next
//! tick.

use crate::test_support::{cleanup, pool};
use crate::{Pool, sq};
use std::collections::BTreeSet;

#[cfg(feature = "sqlite")]
const ONE_TAG: &str = "json_array($1)";
#[cfg(feature = "postgres")]
const ONE_TAG: &str = "ARRAY[CAST($1 AS TEXT)]";

const PAST: &str = "2020-01-01T00:00:00Z";
/// Posts anyone may read: a due post of an author in good standing, a due post
/// with no stored author, and a post of the disabled account that never had a
/// publication time.
const SHOWN: [&str; 3] = ["due-kept", "due-unowned", "plain-disabled"];
/// Due posts of an account that is disabled and of one that lost its role.
const REFUSED: [&str; 2] = ["due-disabled", "due-removed"];

struct Desk {
    pool: Pool,
    disabled: i64,
    removed: i64,
    viewer: i64,
}

async fn account(pool: &Pool, name: &str) -> i64 {
    let id = crate::users::create(pool, name, "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(pool, id, "desk", "author")
        .await
        .unwrap();
    id
}

async fn post(pool: &Pool, slug: &str, author: Option<i64>, publish_at: Option<&str>) {
    let sql = format!(
        "INSERT INTO posts(space,category,slug,title,date,content_type,file_mtime,author_id,publish_at,tags) \
         VALUES('desk','general',$1,$1,'2026-01-01','blog',0,$2,$3,{ONE_TAG})"
    );
    sqlx::query(sq(&sql))
        .bind(slug)
        .bind(author)
        .bind(publish_at)
        .execute(pool)
        .await
        .unwrap();
}

/// The public space `desk` after one author's account was disabled and another
/// author was removed from the space. `viewer` holds a role in the space.
async fn desk() -> Desk {
    let pool = pool().await;
    for slug in ["desk", "other"] {
        sqlx::query(sq(
            "INSERT INTO spaces(slug,name,space_type,visibility) VALUES($1,$1,'blog','public')",
        ))
        .bind(slug)
        .execute(&pool)
        .await
        .unwrap();
    }
    let kept = account(&pool, "kept").await;
    let disabled = account(&pool, "disabled").await;
    let removed = account(&pool, "removed").await;
    let viewer = account(&pool, "viewer").await;
    post(&pool, "due-kept", Some(kept), Some(PAST)).await;
    post(&pool, "due-unowned", None, Some(PAST)).await;
    post(&pool, "due-disabled", Some(disabled), Some(PAST)).await;
    post(&pool, "due-removed", Some(removed), Some(PAST)).await;
    post(&pool, "plain-disabled", Some(disabled), None).await;
    sqlx::query(sq("UPDATE users SET disabled = TRUE WHERE id = $1"))
        .bind(disabled)
        .execute(&pool)
        .await
        .unwrap();
    crate::permissions::delete(&pool, removed, "desk")
        .await
        .unwrap();
    Desk {
        pool,
        disabled,
        removed,
        viewer,
    }
}

fn set<'a>(slugs: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    slugs.into_iter().map(str::to_owned).collect()
}

fn slugs(rows: Vec<crate::posts::PostRow>) -> BTreeSet<String> {
    rows.into_iter().map(|row| row.slug).collect()
}

#[tokio::test]
async fn the_public_feed_and_tags_leave_out_refused_due_posts() {
    let desk = desk().await;
    let feed = crate::posts::list_public(&desk.pool, 100, 0).await.unwrap();
    assert_eq!(slugs(feed), set(SHOWN));
    let tags: BTreeSet<String> = crate::posts::list_tags_public(&desk.pool)
        .await
        .unwrap()
        .into_iter()
        .map(|(tag, _)| tag)
        .collect();
    assert_eq!(tags, set(SHOWN));
    cleanup(desk.pool).await;
}

#[tokio::test]
async fn member_lists_leave_out_refused_due_posts() {
    use crate::post_documents::{DocumentReader, ManagementPost, list_management_posts};
    let desk = desk().await;
    let (pool, viewer) = (&desk.pool, desk.viewer);
    let readable = crate::posts::list_readable(pool, viewer, 100, 0)
        .await
        .unwrap();
    assert_eq!(slugs(readable), set(SHOWN));
    let in_space = crate::posts::list_discoverable_in_space(pool, "desk", viewer, 100, 0)
        .await
        .unwrap();
    assert_eq!(slugs(in_space), set(SHOWN));
    for space in [None, Some("desk")] {
        let managed: BTreeSet<String> =
            list_management_posts(pool, &DocumentReader::new(viewer), space, 100, 0)
                .await
                .unwrap()
                .into_iter()
                .map(|post| match post {
                    ManagementPost::Legacy(row) => row.slug,
                    ManagementPost::Managed(summary) => summary.location.slug,
                })
                .collect();
        assert_eq!(managed, set(SHOWN), "{space:?}");
    }
    cleanup(desk.pool).await;
}

/// The author keeps seeing their own post, as the author of a draft does.
#[tokio::test]
async fn a_removed_author_still_lists_their_own_due_post() {
    let desk = desk().await;
    let own = crate::posts::list_discoverable_in_space(&desk.pool, "desk", desk.removed, 100, 0)
        .await
        .unwrap();
    assert_eq!(slugs(own), set(SHOWN.into_iter().chain(["due-removed"])));
    cleanup(desk.pool).await;
}

#[tokio::test]
async fn post_metadata_marks_refused_due_posts_unpublished() {
    let desk = desk().await;
    let keys: Vec<(String, String, String)> = SHOWN
        .iter()
        .chain(&REFUSED)
        .map(|slug| ("desk".into(), "general".into(), (*slug).to_owned()))
        .collect();
    let many = crate::posts::find_post_metadata_many(&desk.pool, &keys)
        .await
        .unwrap();
    for key in &keys {
        let refused = REFUSED.contains(&key.2.as_str());
        assert_eq!(many[key].is_unpublished(), refused, "{}", key.2);
        let one = crate::posts::find_post_metadata(&desk.pool, &key.0, &key.1, &key.2)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(one.is_unpublished(), refused, "{}", key.2);
        let mut conn = desk.pool.acquire().await.unwrap();
        let state = crate::investigations::post_state_in(&mut conn, &key.0, &key.1, &key.2)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(state.3, refused, "{}", key.2);
    }
    cleanup(desk.pool).await;
}

/// Another space's destination search does not offer a refused post, and the
/// author of one sees it there as not published.
#[tokio::test]
async fn destination_search_does_not_offer_refused_due_posts() {
    let desk = desk().await;
    crate::content_references::backfill(&desk.pool)
        .await
        .unwrap();
    let owner = async |slug: &str| {
        crate::content_references::at_address(&desk.pool, "space", "", "", slug)
            .await
            .unwrap()
            .unwrap()
            .key
    };
    let (home, other) = (owner("desk").await, owner("other").await);
    let search = async |current: &str, viewer: i64| {
        crate::destinations::search(
            &desk.pool,
            current,
            viewer,
            crate::destinations::Search {
                selected_owner: &home,
                kind: "post",
                query: "",
                cursor: "",
                key: "",
                limit: 100,
            },
        )
        .await
        .unwrap()
    };
    for current in [&other, &home] {
        let found: BTreeSet<String> = search(current, desk.viewer)
            .await
            .into_iter()
            .map(|row| row.slug)
            .collect();
        assert_eq!(found, set(SHOWN));
    }
    let own = search(&home, desk.removed).await;
    let row = own.iter().find(|row| row.slug == "due-removed").unwrap();
    assert_eq!(row.published, 0);
    let row = own.iter().find(|row| row.slug == "due-kept").unwrap();
    assert_eq!(row.published, 1);
    cleanup(desk.pool).await;
}

/// The SQL refuses exactly the authors the scheduler refuses, whatever role
/// they hold.
#[tokio::test]
async fn the_sql_refuses_the_authors_the_scheduler_refuses() {
    use crate::post_schedules::{
        LegacyAuthority, is_author_refused, legacy_authority, refused_authors,
        refused_authors_in_space,
    };
    let desk = desk().await;
    let pool = &desk.pool;
    for role in ["reader", "author", "editor", "space-admin", "admin", "typo"] {
        let author = account(pool, &format!("role-{role}")).await;
        sqlx::query(sq(
            "UPDATE space_permissions SET role = $1 WHERE user_id = $2",
        ))
        .bind(role)
        .bind(author)
        .execute(pool)
        .await
        .unwrap();
        post(pool, &format!("role-{role}"), Some(author), Some(PAST)).await;
    }
    let mut scheduler = BTreeSet::new();
    let rows = crate::posts::list_all(pool, 100, 0).await.unwrap();
    assert_eq!(rows.len(), 11);
    for row in rows {
        let mut tx = crate::content_references::begin_write(pool).await.unwrap();
        let authority = legacy_authority(&mut tx, "desk", "general", &row.slug)
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        let refused = authority == LegacyAuthority::Refuse;
        assert_eq!(
            is_author_refused(pool, "desk", "general", &row.slug)
                .await
                .unwrap(),
            refused,
            "{}",
            row.slug
        );
        if refused {
            scheduler.insert(row.slug);
        }
    }
    let all: BTreeSet<String> = refused_authors(pool)
        .await
        .unwrap()
        .into_iter()
        .map(|post| post.slug)
        .collect();
    assert_eq!(all, scheduler);
    let in_space = refused_authors_in_space(pool, "desk").await.unwrap();
    assert_eq!(in_space.len(), scheduler.len());
    assert!(
        refused_authors_in_space(pool, "other")
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        !is_author_refused(pool, "desk", "general", "missing")
            .await
            .unwrap()
    );
    cleanup(desk.pool).await;
}

/// A post the document store manages was admitted when it was published, so
/// its author's later refusal does not hide it, as in a site build.
#[tokio::test]
async fn a_managed_address_is_not_refused() {
    let desk = desk().await;
    sqlx::query(sq("INSERT INTO post_document_heads(post_id,space,category,slug,owner_id,draft_revision,created_at) VALUES('managed','desk','general','due-disabled',$1,1,0)"))
        .bind(desk.disabled)
        .execute(&desk.pool)
        .await
        .unwrap();
    sqlx::query(sq("INSERT INTO post_route_reservations(space,category,slug,post_id,category_key,slug_key) VALUES('desk','general','due-disabled','managed','general','due-disabled')"))
        .execute(&desk.pool)
        .await
        .unwrap();
    let feed = crate::posts::list_public(&desk.pool, 100, 0).await.unwrap();
    assert_eq!(slugs(feed), set(SHOWN.into_iter().chain(["due-disabled"])));
    cleanup(desk.pool).await;
}
