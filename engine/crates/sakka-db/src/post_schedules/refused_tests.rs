//! A loss of access blocks a scheduled post until its time changes, whatever
//! happens to the account or the post's address meanwhile.

use super::*;
use crate::test_support::{cleanup, lose_access_before_due, pool};
use crate::users::set_disabled_authorized;

mod drafts;
mod scheduled_by;

const PAST: &str = "2020-01-01T00:00:00Z";
const LATER: &str = "2999-01-01T00:00:00Z";

#[derive(Clone, Copy, Debug)]
enum Loss {
    Disabled,
    Deleted,
    Removed,
    Demoted,
}
const LOSSES: [Loss; 4] = [Loss::Disabled, Loss::Deleted, Loss::Removed, Loss::Demoted];

async fn lose(pool: &Pool, user: i64, loss: Loss) {
    match loss {
        Loss::Disabled => disable(pool, user, true).await,
        Loss::Deleted => {
            crate::users::delete(pool, user).await.unwrap();
        }
        Loss::Removed => crate::permissions::delete(pool, user, "desk")
            .await
            .unwrap(),
        Loss::Demoted => crate::permissions::set(pool, user, "desk", "reader")
            .await
            .unwrap(),
    }
}

async fn disable(pool: &Pool, user: i64, disabled: bool) {
    set_disabled_authorized(pool, user, disabled, GrantActor::GlobalToken)
        .await
        .unwrap();
}

async fn give_back(pool: &Pool, user: i64) {
    disable(pool, user, false).await;
    crate::permissions::set(pool, user, "desk", "author")
        .await
        .unwrap();
}

fn row(slug: &str, publish_at: &str, author: Option<i64>) -> crate::posts::PostRow {
    let raw = format!(
        "---\ntitle = \"A\"\ndate = \"2026-01-01\"\npublish_at = \"{publish_at}\"\n---\nBody"
    );
    let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(&raw).unwrap();
    let file = std::path::Path::new("absent.typ");
    crate::posts::row_from_fm("desk", "general", slug, &fm, file, author)
}

/// The space `desk` of the type `kind` with an author of `post`, which is due
/// at `publish_at`.
async fn desk(kind: &str, publish_at: &str) -> (Pool, i64) {
    let pool = pool().await;
    sqlx::query(sq(
        "INSERT INTO spaces(slug,name,space_type,visibility) VALUES('desk','Desk',$1,'public')",
    ))
    .bind(kind)
    .execute(&pool)
    .await
    .unwrap();
    crate::content_references::backfill(&pool).await.unwrap();
    for slug in ["general", "archive"] {
        crate::categories::insert(
            &pool,
            &crate::categories::CategoryRow {
                space: "desk".into(),
                slug: slug.into(),
                name: slug.into(),
                description: None,
                icon: None,
                color: None,
                sort_order: 0,
            },
        )
        .await
        .unwrap();
    }
    let author = crate::users::create(&pool, "author", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&pool, author, "desk", "author")
        .await
        .unwrap();
    crate::posts::upsert(&pool, &row("post", publish_at, Some(author)))
        .await
        .unwrap();
    (pool, author)
}

async fn is_public(pool: &Pool) -> bool {
    let public = crate::posts::list_public(pool, 10, 0).await.unwrap();
    let refused = refused_schedules(pool).await.unwrap() != RefusedSchedules::default();
    assert_ne!(refused, !public.is_empty(), "the reads disagree");
    !public.is_empty()
}

#[tokio::test]
async fn a_post_due_before_the_loss_stays_public() {
    for kind in ["blog", "wiki"] {
        for loss in LOSSES {
            let (pool, author) = desk(kind, PAST).await;
            lose(&pool, author, loss).await;
            assert!(is_public(&pool).await, "{kind}, {loss:?}");
            cleanup(pool).await;
        }
    }
}

#[tokio::test]
async fn a_post_due_after_the_loss_stays_blocked_until_its_time_changes() {
    for kind in ["blog", "wiki"] {
        for loss in LOSSES {
            let (pool, author) = desk(kind, PAST).await;
            lose_access_before_due(&pool, lose(&pool, author, loss)).await;
            assert!(!is_public(&pool).await, "{kind}, {loss:?}");

            if !matches!(loss, Loss::Deleted) {
                give_back(&pool, author).await;
            }
            assert!(!is_public(&pool).await, "{kind}, {loss:?}: access back");

            let mut edited = row("post", PAST, None);
            edited.title = "Edited".into();
            crate::posts::upsert(&pool, &edited).await.unwrap();
            assert!(!is_public(&pool).await, "{kind}, {loss:?}: edited");

            let moved = row("post", "2021-01-01T00:00:00Z", None);
            crate::posts::upsert(&pool, &moved).await.unwrap();
            assert!(is_public(&pool).await, "{kind}, {loss:?}: new time");
            cleanup(pool).await;
        }
    }
}

/// Somebody else gives the post a new time while its author has no access. The
/// author has none left to lose, so the new time publishes the post, also when
/// it comes back from the trash.
#[tokio::test]
async fn a_new_time_outlives_a_later_change_to_an_author_without_access() {
    for first in [Loss::Disabled, Loss::Removed, Loss::Demoted] {
        for second in LOSSES {
            for trashed in [false, true] {
                let (pool, author) = desk("blog", LATER).await;
                lose(&pool, author, first).await;
                let new_time = "2998-01-01T00:00:00Z";
                crate::posts::upsert(&pool, &row("post", new_time, None))
                    .await
                    .unwrap();
                if trashed {
                    crate::posts::trash(&pool, "desk", "general", "post")
                        .await
                        .unwrap();
                }
                lose(&pool, author, second).await;
                if trashed {
                    crate::posts::restore(&pool, &row("post", new_time, None))
                        .await
                        .unwrap();
                }
                assert_eq!(
                    refused_schedules(&pool).await.unwrap(),
                    Default::default(),
                    "{first:?}, then {second:?}, trashed: {trashed}"
                );
                cleanup(pool).await;
            }
        }
    }
}

/// A post that is public already keeps its row unchanged. A time that cannot
/// be read has not passed.
#[tokio::test]
async fn a_loss_is_recorded_only_on_posts_not_yet_due() {
    for (publish_at, expected) in [("", 0), (PAST, 0), (LATER, 1), ("soon", 1)] {
        for loss in LOSSES {
            let (pool, author) = desk("blog", LATER).await;
            sqlx::query(sq("UPDATE posts SET publish_at=$1"))
                .bind(publish_at)
                .execute(&pool)
                .await
                .unwrap();
            lose(&pool, author, loss).await;
            let recorded: i64 =
                sqlx::query_scalar("SELECT COUNT(*) FROM posts WHERE access_lost_at IS NOT NULL")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(recorded, expected, "{publish_at:?}, {loss:?}");
            cleanup(pool).await;
        }
    }
}

/// The rule looks at the time of the loss, not at whether the post is due.
#[tokio::test]
async fn a_loss_is_recorded_before_the_post_is_due() {
    for loss in LOSSES {
        let (pool, author) = desk("blog", LATER).await;
        assert_eq!(refused_schedules(&pool).await.unwrap(), Default::default());
        lose(&pool, author, loss).await;
        let refused = refused_schedules(&pool).await.unwrap();
        assert!(
            refused.refuses(&location("general", "post"), Some(LATER)),
            "{loss:?}"
        );
        cleanup(pool).await;
    }
}

fn location(category: &str, slug: &str) -> PostLocation {
    PostLocation {
        space: "desk".into(),
        category: category.into(),
        slug: slug.into(),
    }
}

#[tokio::test]
async fn a_role_lost_in_another_space_blocks_nothing() {
    let (pool, author) = desk("blog", LATER).await;
    crate::permissions::set(&pool, author, "other", "author")
        .await
        .unwrap();
    crate::permissions::delete(&pool, author, "other")
        .await
        .unwrap();
    crate::permissions::set(&pool, author, "desk", "editor")
        .await
        .unwrap();
    assert_eq!(refused_schedules(&pool).await.unwrap(), Default::default());
    crate::permissions::delete(&pool, author, "desk")
        .await
        .unwrap();
    assert_ne!(refused_schedules(&pool).await.unwrap(), Default::default());
    cleanup(pool).await;
}

#[tokio::test]
async fn a_blocked_post_stays_blocked_at_its_new_address() {
    let (pool, author) = desk("blog", LATER).await;
    lose(&pool, author, Loss::Deleted).await;
    crate::posts::relocate(
        &pool,
        "desk",
        "general",
        "post",
        &row("renamed", LATER, None),
    )
    .await
    .unwrap();
    crate::posts::rename_category(&pool, "desk", "general", "news")
        .await
        .unwrap();
    let mut moved = row("renamed", LATER, None);
    moved.category = "archive".into();
    crate::posts::relocate(&pool, "desk", "news", "renamed", &moved)
        .await
        .unwrap();
    let refused = refused_schedules(&pool).await.unwrap();
    assert!(refused.refuses(&location("archive", "renamed"), Some(LATER)));
    cleanup(pool).await;
}

/// The post is in the trash when its author loses access, or goes there
/// afterwards.
#[tokio::test]
async fn a_blocked_post_restored_from_the_trash_stays_blocked() {
    for loss in LOSSES {
        for trashed_first in [false, true] {
            let (pool, author) = desk("blog", LATER).await;
            if !trashed_first {
                lose(&pool, author, loss).await;
            }
            crate::posts::trash(&pool, "desk", "general", "post")
                .await
                .unwrap();
            if trashed_first {
                lose(&pool, author, loss).await;
            }
            crate::posts::restore(&pool, &row("post", LATER, None))
                .await
                .unwrap();
            let refused = refused_schedules(&pool).await.unwrap();
            assert!(
                refused.refuses(&location("general", "post"), Some(LATER)),
                "{loss:?}, trashed first: {trashed_first}"
            );
            cleanup(pool).await;
        }
    }
}

/// Nothing schedules a draft, so a loss of access blocks nothing.
#[tokio::test]
async fn a_loss_is_not_recorded_on_a_draft() {
    for loss in LOSSES {
        let (pool, author) = desk("blog", LATER).await;
        sqlx::query("UPDATE posts SET draft=TRUE")
            .execute(&pool)
            .await
            .unwrap();
        lose(&pool, author, loss).await;
        assert_eq!(
            refused_schedules(&pool).await.unwrap(),
            Default::default(),
            "{loss:?}"
        );
        cleanup(pool).await;
    }
}

async fn account(pool: &Pool, name: &str) -> i64 {
    sqlx::query_scalar(sq("SELECT id FROM users WHERE username=$1"))
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Accounts without access before the upgrade: a post already due or without a
/// time stays public, and one with a later or unreadable time is blocked. A
/// draft is not.
#[tokio::test]
async fn the_upgrade_blocks_the_later_posts_of_authors_without_access() {
    use crate::content_references::{ReferenceState, backfill, owned};
    let pool = crate::test_support::pool_at_version(135).await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('desk','Desk')")
        .execute(&pool)
        .await
        .unwrap();
    for name in ["kept", "disabled", "removed"] {
        let author = crate::users::create(&pool, name, "test", crate::users::Role::User)
            .await
            .unwrap();
        if name != "removed" {
            crate::permissions::set(&pool, author, "desk", "author")
                .await
                .unwrap();
        }
        for (when, publish_at, draft) in [
            ("due", PAST, false),
            ("empty", "", false),
            ("later", LATER, false),
            ("unreadable", "soon", false),
            ("draft", LATER, true),
        ] {
            sqlx::query(sq(
                "INSERT INTO posts(space,category,slug,title,date,file_mtime,author_id,publish_at,draft) \
                 VALUES('desk','general',$1,$1,'2026-01-01',0,$2,$3,$4)",
            ))
            .bind(format!("{name}-{when}"))
            .bind(author)
            .bind(publish_at)
            .bind(draft)
            .execute(&pool)
            .await
            .unwrap();
        }
        let post = uuid::Uuid::new_v4().to_string();
        let mut tx = crate::begin_write(&pool).await.unwrap();
        sqlx::query(sq("INSERT INTO post_document_heads(post_id,space,category,slug,owner_id,draft_revision,created_at) VALUES($1,'desk','managed',$2,$3,1,0)"))
            .bind(&post).bind(name).bind(author).execute(&mut **tx).await.unwrap();
        sqlx::query(sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,1,'desk','managed',$2,'raw','hash',$3,0)"))
            .bind(&post).bind(name).bind(author).execute(&mut **tx).await.unwrap();
        sqlx::query(sq("INSERT INTO post_document_schedules(post_id,version,saved_revision,due_at,requested_by,requested_at,request_id,state) VALUES($1,1,1,$2,$3,0,$4,'waiting')"))
            .bind(&post).bind(LATER).bind(author).bind(uuid::Uuid::new_v4().to_string()).execute(&mut **tx).await.unwrap();
        tx.commit().await.unwrap();
    }
    // The owner of a post of the new editor, and who asked for its schedule.
    // The id of a deleted owner stays, and a post may have none.
    for (owner, requester) in [
        ("disabled", "kept"),
        ("kept", "disabled"),
        ("removed", "kept"),
        ("deleted", "kept"),
        ("none", "kept"),
    ] {
        let post = uuid::Uuid::new_v4().to_string();
        let slug = format!("{owner}-by-{requester}");
        let (owner, requester) = (
            match owner {
                "deleted" => Some(9999),
                "none" => None,
                name => Some(account(&pool, name).await),
            },
            account(&pool, requester).await,
        );
        let mut tx = crate::begin_write(&pool).await.unwrap();
        sqlx::query(sq("INSERT INTO post_document_heads(post_id,space,category,slug,owner_id,draft_revision,created_at) VALUES($1,'desk','managed',$2,$3,1,0)"))
            .bind(&post).bind(&slug).bind(owner).execute(&mut **tx).await.unwrap();
        sqlx::query(sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,1,'desk','managed',$2,'raw','hash',$3,0)"))
            .bind(&post).bind(&slug).bind(requester).execute(&mut **tx).await.unwrap();
        sqlx::query(sq("INSERT INTO post_document_schedules(post_id,version,saved_revision,due_at,requested_by,requested_at,request_id,state) VALUES($1,1,1,$2,$3,0,$4,'waiting')"))
            .bind(&post).bind(LATER).bind(requester).bind(uuid::Uuid::new_v4().to_string()).execute(&mut **tx).await.unwrap();
        tx.commit().await.unwrap();
    }
    sqlx::query("UPDATE users SET disabled=TRUE WHERE username='disabled'")
        .execute(&pool)
        .await
        .unwrap();
    backfill(&pool).await.unwrap();
    for name in ["kept", "disabled", "removed"] {
        let slug = format!("{name}-later");
        let reference = owned(
            &pool,
            "post",
            "desk",
            "general",
            &slug,
            ReferenceState::Active,
        )
        .await
        .unwrap()
        .unwrap();
        sqlx::query(sq(
            "INSERT INTO trashed_post_authors(reference_key,author_id) \
             SELECT $1,id FROM users WHERE username=$2",
        ))
        .bind(reference.key)
        .bind(name)
        .execute(&pool)
        .await
        .unwrap();
    }

    crate::test_support::finish_migrations(&pool).await;

    let expected: RefusedSchedules = [
        ("disabled-later", LATER),
        ("disabled-unreadable", "soon"),
        ("removed-later", LATER),
        ("removed-unreadable", "soon"),
    ]
    .map(|(slug, publish_at)| (location("general", slug), publish_at.to_owned()))
    .into_iter()
    .collect();
    assert_eq!(refused_schedules(&pool).await.unwrap(), expected);
    let blocked: Vec<String> = sqlx::query_scalar(
        "SELECT h.slug FROM post_document_schedules s JOIN post_document_heads h \
         ON h.post_id=s.post_id WHERE s.state='blocked' ORDER BY h.slug",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        blocked,
        [
            "deleted-by-kept",
            "disabled",
            "disabled-by-kept",
            "kept-by-disabled",
            "removed",
            "removed-by-kept",
        ]
    );
    let trashed: Vec<String> = sqlx::query_scalar(
        "SELECT u.username FROM trashed_post_authors t JOIN users u ON u.id=t.author_id \
         WHERE t.access_lost_at IS NOT NULL ORDER BY u.username",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(trashed, ["disabled", "removed"]);
    cleanup(pool).await;
}
