//! The account that set the time of a post counts like its author: when either
//! loses access before the time, the post is blocked.

use super::*;

const NEW: &str = "2998-01-01T00:00:00Z";

/// [`desk`] with a second author, who set the time of `post`.
async fn scheduled_by_another(publish_at: &str) -> (Pool, i64, i64) {
    let (pool, author) = desk("blog", publish_at).await;
    let scheduler = crate::users::create(&pool, "scheduler", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&pool, scheduler, "desk", "author")
        .await
        .unwrap();
    record(&pool, Some(scheduler)).await;
    (pool, author, scheduler)
}

async fn record(pool: &Pool, user: Option<i64>) {
    let mut tx = crate::begin_write(pool).await.unwrap();
    set_scheduled_by_in(&mut tx, &location("general", "post"), user)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn scheduled_by(pool: &Pool) -> Option<i64> {
    sqlx::query_scalar("SELECT scheduled_by FROM posts")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn is_blocked(pool: &Pool) -> bool {
    refused_schedules(pool).await.unwrap() != RefusedSchedules::default()
}

#[tokio::test]
async fn a_post_is_blocked_when_either_account_loses_access() {
    for by_author in [false, true] {
        for loss in LOSSES {
            let (pool, author, scheduler) = scheduled_by_another(LATER).await;
            let user = if by_author { author } else { scheduler };
            lose(&pool, user, loss).await;
            assert!(is_blocked(&pool).await, "{loss:?}, author: {by_author}");
            if !matches!(loss, Loss::Deleted) {
                give_back(&pool, user).await;
                assert!(is_blocked(&pool).await, "{loss:?}: access back");
            } else if !by_author {
                assert_eq!(scheduled_by(&pool).await, None);
            }

            crate::posts::upsert(&pool, &row("post", NEW, None))
                .await
                .unwrap();
            assert!(!is_blocked(&pool).await, "{loss:?}: new time");
            cleanup(pool).await;
        }
    }
}

/// A post that is public already stays so. A role lost in another space changes nothing.
#[tokio::test]
async fn only_a_time_to_come_in_the_space_is_blocked() {
    for loss in LOSSES {
        let (pool, _, scheduler) = scheduled_by_another(PAST).await;
        lose(&pool, scheduler, loss).await;
        assert!(is_public(&pool).await, "{loss:?}");
        cleanup(pool).await;
    }
    let (pool, _, scheduler) = scheduled_by_another(LATER).await;
    crate::permissions::set(&pool, scheduler, "other", "author")
        .await
        .unwrap();
    crate::permissions::delete(&pool, scheduler, "other")
        .await
        .unwrap();
    assert!(!is_blocked(&pool).await);
    cleanup(pool).await;
}

/// The account belongs to one time: a save that keeps the time keeps it, and
/// another time, or none, drops it.
#[tokio::test]
async fn the_account_is_kept_as_long_as_the_time() {
    let (pool, _, scheduler) = scheduled_by_another(LATER).await;
    let mut edited = row("post", LATER, None);
    edited.title = "Edited".into();
    crate::posts::upsert(&pool, &edited).await.unwrap();
    assert_eq!(scheduled_by(&pool).await, Some(scheduler));
    for time in [NEW, ""] {
        record(&pool, Some(scheduler)).await;
        crate::posts::upsert(&pool, &row("post", time, None))
            .await
            .unwrap();
        assert_eq!(scheduled_by(&pool).await, None, "{time:?}");
    }
    cleanup(pool).await;
}

/// A draft waits for no time. The mark of a blocked post stays, and an open
/// investigation of the post ends like with every other edit.
#[tokio::test]
async fn a_draft_names_no_account() {
    for by_scheduler in [false, true] {
        let (pool, _, scheduler) = scheduled_by_another(LATER).await;
        lose(&pool, scheduler, Loss::Disabled).await;
        assert_eq!(scheduled_by(&pool).await, Some(scheduler));
        let revision =
            "SELECT revision FROM investigation_versions WHERE key='post:desk/general/post'";
        let before: i64 = sqlx::query_scalar(revision).fetch_one(&pool).await.unwrap();
        if by_scheduler {
            let mut tx = crate::begin_write(&pool).await.unwrap();
            block_file_post(&mut tx, "desk", "general", "post")
                .await
                .unwrap();
            tx.commit().await.unwrap();
        } else {
            let mut draft = row("post", LATER, None);
            draft.draft = true;
            crate::posts::upsert(&pool, &draft).await.unwrap();
        }
        assert_eq!(
            scheduled_by(&pool).await,
            None,
            "by the scheduler: {by_scheduler}"
        );
        assert!(is_blocked(&pool).await);
        let after: i64 = sqlx::query_scalar(revision).fetch_one(&pool).await.unwrap();
        assert!(after > before, "by the scheduler: {by_scheduler}");
        cleanup(pool).await;
    }
}

#[tokio::test]
async fn the_account_follows_the_post_to_a_new_address() {
    let (pool, _, scheduler) = scheduled_by_another(LATER).await;
    let renamed = row("renamed", LATER, None);
    crate::posts::relocate(&pool, "desk", "general", "post", &renamed)
        .await
        .unwrap();
    crate::posts::rename_category(&pool, "desk", "general", "news")
        .await
        .unwrap();
    crate::posts::move_category_posts(&pool, "desk", "news", "desk", "archive")
        .await
        .unwrap();
    assert_eq!(scheduled_by(&pool).await, Some(scheduler));
    lose(&pool, scheduler, Loss::Disabled).await;
    let refused = refused_schedules(&pool).await.unwrap();
    assert!(refused.refuses(&location("archive", "renamed"), Some(LATER)));
    cleanup(pool).await;
}

/// The account loses access before the post is in the trash, there, or after
/// the restore.
#[tokio::test]
async fn the_trash_keeps_the_account() {
    for loss in LOSSES {
        for step in 0..3 {
            let (pool, _, scheduler) = scheduled_by_another(LATER).await;
            if step == 0 {
                lose(&pool, scheduler, loss).await;
            }
            crate::posts::trash(&pool, "desk", "general", "post")
                .await
                .unwrap();
            if step == 1 {
                lose(&pool, scheduler, loss).await;
            }
            crate::posts::restore(&pool, &row("post", LATER, None))
                .await
                .unwrap();
            if step == 2 {
                assert_eq!(scheduled_by(&pool).await, Some(scheduler));
                lose(&pool, scheduler, loss).await;
            }
            assert!(is_blocked(&pool).await, "{loss:?}, step {step}");
            cleanup(pool).await;
        }
    }
}

/// Deleting the account that set a time changes nothing in a post that is
/// public already, so an open investigation of it goes on.
#[tokio::test]
async fn a_deleted_account_does_not_end_an_investigation() {
    let (pool, _, scheduler) = scheduled_by_another(PAST).await;
    let revision = "SELECT revision FROM investigation_versions WHERE key='post:desk/general/post'";
    let before: i64 = sqlx::query_scalar(revision).fetch_one(&pool).await.unwrap();
    lose(&pool, scheduler, Loss::Deleted).await;
    assert_eq!(scheduled_by(&pool).await, None);
    let after: i64 = sqlx::query_scalar(revision).fetch_one(&pool).await.unwrap();
    assert_eq!(after, before);
    cleanup(pool).await;
}

/// A schedule of the new editor ends with the access of the owner of the post,
/// or of the account that asked for it.
#[tokio::test]
async fn an_editor_schedule_is_blocked_when_either_account_loses_access() {
    for by_owner in [false, true] {
        for loss in LOSSES {
            let (pool, owner, scheduler) = scheduled_by_another(LATER).await;
            let post = uuid::Uuid::new_v4().to_string();
            let mut tx = crate::begin_write(&pool).await.unwrap();
            sqlx::query(sq("INSERT INTO post_document_heads(post_id,space,category,slug,owner_id,draft_revision,created_at) VALUES($1,'desk','general','edited',$2,1,0)"))
                .bind(&post).bind(owner).execute(&mut **tx).await.unwrap();
            sqlx::query(sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,1,'desk','general','edited','raw','hash',$2,0)"))
                .bind(&post).bind(owner).execute(&mut **tx).await.unwrap();
            sqlx::query(sq("INSERT INTO post_document_schedules(post_id,version,saved_revision,due_at,requested_by,requested_at,request_id,state) VALUES($1,1,1,$2,$3,0,$4,'waiting')"))
                .bind(&post).bind(LATER).bind(scheduler).bind(uuid::Uuid::new_v4().to_string()).execute(&mut **tx).await.unwrap();
            tx.commit().await.unwrap();

            lose(&pool, if by_owner { owner } else { scheduler }, loss).await;
            let state: String = sqlx::query_scalar("SELECT state FROM post_document_schedules")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(state, "blocked", "{loss:?}, owner: {by_owner}");
            cleanup(pool).await;
        }
    }
}

/// How many posts, in the trash or not, are marked as blocked.
async fn marks(pool: &Pool) -> i64 {
    sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM posts WHERE access_lost_at IS NOT NULL) \
         + (SELECT COUNT(*) FROM trashed_post_authors WHERE access_lost_at IS NOT NULL)",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// The account that set the time has no role in the space the post was moved to.
/// It loses nothing there when it gets a role that may not write, or none.
#[tokio::test]
async fn a_post_moved_to_another_space_is_blocked_with_the_account() {
    for loss in [Loss::Disabled, Loss::Deleted] {
        for trashed in [false, true] {
            let (pool, author, scheduler) = scheduled_by_another(LATER).await;
            sqlx::query("INSERT INTO spaces(slug,name) VALUES('other','Other')")
                .execute(&pool)
                .await
                .unwrap();
            crate::content_references::backfill(&pool).await.unwrap();
            crate::permissions::set(&pool, author, "other", "author")
                .await
                .unwrap();
            let mut moved = row("post", LATER, None);
            moved.space = "other".into();
            crate::posts::relocate(&pool, "desk", "general", "post", &moved)
                .await
                .unwrap();
            // The other space does not count for a role lost in the first one.
            crate::permissions::set(&pool, scheduler, "desk", "reader")
                .await
                .unwrap();
            assert!(!is_blocked(&pool).await);

            if trashed {
                crate::posts::trash(&pool, "other", "general", "post")
                    .await
                    .unwrap();
            }
            crate::permissions::delete(&pool, scheduler, "other")
                .await
                .unwrap();
            assert_eq!(marks(&pool).await, 0, "no role, trashed: {trashed}");
            crate::permissions::set(&pool, scheduler, "other", "reader")
                .await
                .unwrap();
            assert_eq!(marks(&pool).await, 0, "a reader, trashed: {trashed}");
            lose(&pool, scheduler, loss).await;
            if trashed {
                crate::posts::restore(&pool, &moved).await.unwrap();
            }
            assert!(is_blocked(&pool).await, "{loss:?}, trashed: {trashed}");
            cleanup(pool).await;
        }
    }
}

/// Nobody recorded who set the time of a post that waits at the upgrade, so its
/// author counts, also after the post was moved to a space where the author has
/// no role. No investigation ends with the upgrade.
#[tokio::test]
async fn the_upgrade_names_the_author_of_a_waiting_post() {
    let pool = crate::test_support::pool_at_version(135).await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('desk','Desk'),('other','Other')")
        .execute(&pool)
        .await
        .unwrap();
    let mut accounts = Vec::new();
    for name in ["author", "disabled"] {
        let id = crate::users::create(&pool, name, "test", crate::users::Role::User)
            .await
            .unwrap();
        crate::permissions::set(&pool, id, "desk", "author")
            .await
            .unwrap();
        accounts.push(id);
    }
    sqlx::query("UPDATE users SET disabled=TRUE WHERE username='disabled'")
        .execute(&pool)
        .await
        .unwrap();
    let (author, disabled) = (accounts[0], accounts[1]);
    for (slug, writer, publish_at, draft) in [
        ("post", Some(author), LATER, false),
        ("draft", Some(author), LATER, true),
        ("empty", Some(author), "", false),
        ("unowned", None, LATER, false),
        ("blocked", Some(disabled), LATER, false),
    ] {
        sqlx::query(sq(
            "INSERT INTO posts(space,category,slug,title,date,file_mtime,author_id,publish_at,draft) \
             VALUES('desk','general',$1,$1,'2026-01-01',0,$2,$3,$4)",
        ))
        .bind(slug)
        .bind(writer)
        .bind(publish_at)
        .bind(draft)
        .execute(&pool)
        .await
        .unwrap();
    }
    crate::content_references::backfill(&pool).await.unwrap();
    let versions = "SELECT key,revision FROM investigation_versions ORDER BY key";
    let before: Vec<(String, i64)> = sqlx::query_as(versions).fetch_all(&pool).await.unwrap();

    crate::test_support::finish_migrations(&pool).await;

    let after: Vec<(String, i64)> = sqlx::query_as(versions).fetch_all(&pool).await.unwrap();
    assert_eq!(after, before);
    let named: Vec<(String, i64)> = sqlx::query_as(
        "SELECT slug,scheduled_by FROM posts WHERE scheduled_by IS NOT NULL ORDER BY slug",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(named, [("post".to_owned(), author)]);

    let mut moved = row("post", LATER, None);
    moved.space = "other".into();
    crate::posts::relocate(&pool, "desk", "general", "post", &moved)
        .await
        .unwrap();
    lose(&pool, author, Loss::Disabled).await;
    let blocked: bool = sqlx::query_scalar(
        "SELECT access_lost_at IS NOT NULL FROM posts WHERE space='other' AND slug='post'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(blocked);
    cleanup(pool).await;
}

/// The same for a post that is in the trash at the upgrade. A draft and a post
/// without a time come back with no account.
#[tokio::test]
async fn the_upgrade_names_the_author_of_a_post_in_the_trash() {
    let pool = crate::test_support::pool_at_version(135).await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('desk','Desk'),('other','Other')")
        .execute(&pool)
        .await
        .unwrap();
    let author = crate::users::create(&pool, "author", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&pool, author, "desk", "author")
        .await
        .unwrap();
    let posts = [
        ("post", LATER, false),
        ("draft", LATER, true),
        ("plain", "", false),
    ];
    for (slug, publish_at, draft) in posts {
        sqlx::query(sq(
            "INSERT INTO posts(space,category,slug,title,date,file_mtime,author_id,publish_at,draft) \
             VALUES('desk','general',$1,$1,'2026-01-01',0,$2,$3,$4)",
        ))
        .bind(slug)
        .bind(author)
        .bind(publish_at)
        .bind(draft)
        .execute(&pool)
        .await
        .unwrap();
    }
    crate::content_references::backfill(&pool).await.unwrap();
    let mut conn = pool.acquire().await.unwrap();
    for (slug, ..) in posts {
        let state = crate::content_references::ReferenceState::Active;
        let kept =
            crate::content_references::owned(&mut *conn, "post", "desk", "general", slug, state)
                .await
                .unwrap()
                .unwrap();
        sqlx::query(sq(
            "INSERT INTO trashed_post_authors(reference_key,author_id) VALUES($1,$2)",
        ))
        .bind(&kept.key)
        .bind(author)
        .execute(&mut *conn)
        .await
        .unwrap();
        let state = crate::content_references::ReferenceState::Trashed;
        crate::content_references::set_state(&mut conn, &kept.key, state)
            .await
            .unwrap();
    }
    sqlx::query("DELETE FROM posts")
        .execute(&mut *conn)
        .await
        .unwrap();
    drop(conn);

    crate::test_support::finish_migrations(&pool).await;

    for (slug, publish_at, draft) in posts {
        let mut row = row(slug, publish_at, None);
        row.draft = draft;
        crate::posts::restore(&pool, &row).await.unwrap();
    }
    let named: Vec<(String, i64)> =
        sqlx::query_as("SELECT slug,scheduled_by FROM posts WHERE scheduled_by IS NOT NULL")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(named, [("post".to_owned(), author)]);

    let mut moved = row("post", LATER, None);
    moved.space = "other".into();
    crate::posts::relocate(&pool, "desk", "general", "post", &moved)
        .await
        .unwrap();
    lose(&pool, author, Loss::Disabled).await;
    let blocked: bool = sqlx::query_scalar(
        "SELECT access_lost_at IS NOT NULL FROM posts WHERE space='other' AND slug='post'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(blocked);
    cleanup(pool).await;
}
