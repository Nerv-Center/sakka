//! An ordinary draft has no schedule: it names no account and never gets the
//! mark of a blocked one. A blocked post that is made a draft keeps its mark.

use super::*;

fn draft(publish_at: &str) -> crate::posts::PostRow {
    let mut row = row("post", publish_at, None);
    row.draft = true;
    row
}

async fn trash(pool: &Pool) {
    crate::posts::trash(pool, "desk", "general", "post")
        .await
        .unwrap();
}

async fn has_mark(pool: &Pool) -> bool {
    sqlx::query_scalar("SELECT access_lost_at IS NOT NULL FROM posts")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// What the trash keeps of a post that was moved there before the upgrade.
async fn trashed_before_the_upgrade(pool: &Pool) {
    sqlx::query("UPDATE trashed_post_authors SET draft=NULL")
        .execute(pool)
        .await
        .unwrap();
}

/// The author loses access while the draft is in the trash.
#[tokio::test]
async fn an_ordinary_draft_comes_back_from_the_trash_as_one() {
    for loss in LOSSES {
        for before_the_upgrade in [false, true] {
            let (pool, author) = desk("blog", LATER).await;
            crate::posts::upsert(&pool, &draft(LATER)).await.unwrap();
            trash(&pool).await;
            if before_the_upgrade {
                trashed_before_the_upgrade(&pool).await;
            }
            lose(&pool, author, loss).await;
            crate::posts::restore(&pool, &draft(LATER)).await.unwrap();
            assert!(
                !has_mark(&pool).await,
                "{loss:?}, before the upgrade: {before_the_upgrade}"
            );
            cleanup(pool).await;
        }
    }
}

#[tokio::test]
async fn a_scheduled_post_from_before_the_upgrade_comes_back_blocked() {
    for loss in LOSSES {
        let (pool, author) = desk("blog", LATER).await;
        trash(&pool).await;
        trashed_before_the_upgrade(&pool).await;
        lose(&pool, author, loss).await;
        crate::posts::restore(&pool, &row("post", LATER, None))
            .await
            .unwrap();
        assert!(has_mark(&pool).await, "{loss:?}");
        cleanup(pool).await;
    }
}

#[tokio::test]
async fn a_blocked_post_that_was_made_a_draft_keeps_its_mark_in_the_trash() {
    for loss in LOSSES {
        let (pool, author) = desk("blog", LATER).await;
        lose(&pool, author, loss).await;
        crate::posts::upsert(&pool, &draft(LATER)).await.unwrap();
        assert!(has_mark(&pool).await, "{loss:?}");
        trash(&pool).await;
        crate::posts::restore(&pool, &draft(LATER)).await.unwrap();
        assert!(has_mark(&pool).await, "{loss:?}");
        cleanup(pool).await;
    }
}
