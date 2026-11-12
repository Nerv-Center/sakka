use super::*;
use sakka_content::{page_document::PageDocument, space_portal::SpacePortalDraft};

use crate::test_support::{cleanup, pool, space_write};

fn draft(css: &str) -> SpacePortalDraft {
    SpacePortalDraft {
        document: PageDocument {
            css: css.into(),
            ..Default::default()
        },
    }
}

async fn space(pool: &crate::Pool, slug: &str) {
    sqlx::query(crate::sq("INSERT INTO spaces (slug,name) VALUES ($1,$2)"))
        .bind(slug)
        .bind(slug)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn first_save_race_and_later_stale_save_do_not_replace_private_draft() {
    let pool = pool().await;
    space(&pool, "news").await;
    assert!(get(&pool, "news").await.unwrap().is_none());
    let first = draft("& {color:red}");
    let second = draft("& {color:blue}");
    let (a, b) = tokio::join!(
        async {
            space_write(&pool, "news")
                .await
                .save_portal(&first, 0)
                .await
        },
        async {
            space_write(&pool, "news")
                .await
                .save_portal(&second, 0)
                .await
        }
    );
    let a = a.unwrap();
    let b = b.unwrap();
    assert_ne!(a.is_some(), b.is_some());
    let state = get(&pool, "news").await.unwrap().unwrap();
    assert_eq!(state.revision, 1);
    assert_eq!(state.published_revision, None);
    assert!(list_published(&pool).await.unwrap().is_empty());
    assert!(
        space_write(&pool, "news")
            .await
            .save_portal(&draft(""), 0)
            .await
            .unwrap()
            .is_none()
    );
    let next = space_write(&pool, "news")
        .await
        .save_portal(&draft("& {color:green}"), 1)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(next.revision, 2);
    let pages: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pages")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(pages, 0);
    cleanup(pool).await;
}

#[tokio::test]
async fn portal_identity_survives_owner_rename_and_is_removed_with_owner() {
    let pool = pool().await;
    space(&pool, "news").await;
    let first = space_write(&pool, "news")
        .await
        .save_portal(&draft(""), 0)
        .await
        .unwrap()
        .unwrap();
    crate::spaces::rename(&pool, "news", "renamed")
        .await
        .unwrap();
    let renamed = get(&pool, "renamed").await.unwrap().unwrap();
    assert_eq!(first.id, renamed.id);
    assert!(get(&pool, "news").await.unwrap().is_none());
    sqlx::query("DELETE FROM spaces WHERE slug='renamed'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(get(&pool, "renamed").await.unwrap().is_none());
    cleanup(pool).await;
}

#[tokio::test]
async fn portal_publication_captures_one_revision_and_does_not_publish_later_edits() {
    let pool = pool().await;
    space(&pool, "news").await;
    space(&pool, "other").await;
    space_write(&pool, "news")
        .await
        .save_portal(&draft("& {color:red}"), 0)
        .await
        .unwrap()
        .unwrap();
    space_write(&pool, "other")
        .await
        .save_portal(&draft(""), 0)
        .await
        .unwrap()
        .unwrap();
    let op = space_write(&pool, "news")
        .await
        .enqueue_portal_publication(1, "request-a")
        .await
        .unwrap()
        .unwrap();
    space_write(&pool, "news")
        .await
        .save_portal(&draft("& {color:blue}"), 1)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        space_write(&pool, "news")
            .await
            .enqueue_portal_publication(1, "request-a")
            .await
            .unwrap()
            .unwrap()
            .id,
        op.id
    );
    assert!(
        space_write(&pool, "news")
            .await
            .enqueue_portal_publication(2, "request-a")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        space_write(&pool, "other")
            .await
            .enqueue_portal_publication(1, "request-a")
            .await
            .unwrap()
            .is_none()
    );
    assert!(list_published(&pool).await.unwrap().is_empty());
    crate::publications::start(&pool, &op.id, "generation-a")
        .await
        .unwrap();
    crate::publications::succeed(&pool, &op.id).await.unwrap();
    let state = get(&pool, "news").await.unwrap().unwrap();
    assert_eq!(state.revision, 2);
    assert_eq!(state.published_revision, Some(1));
    assert_eq!(state.draft.document.css, "& {color:blue}");
    assert_eq!(
        list_published(&pool).await.unwrap()[0].draft.document.css,
        "& {color:red}"
    );
    let retry = space_write(&pool, "news")
        .await
        .enqueue_portal_publication(2, "request-b")
        .await
        .unwrap()
        .unwrap();
    crate::publications::terminal(&pool, &retry.id, "failed", "Build failed.")
        .await
        .unwrap();
    assert_eq!(list_published(&pool).await.unwrap()[0].revision, 1);
    cleanup(pool).await;
}

#[tokio::test]
async fn accepted_publication_keeps_owner_stable_until_terminal() {
    let pool = pool().await;
    space(&pool, "news").await;
    let mut value = draft("");
    value.document.space = Some("news".into());
    space_write(&pool, "news")
        .await
        .save_portal(&value, 0)
        .await
        .unwrap()
        .unwrap();
    let op = space_write(&pool, "news")
        .await
        .enqueue_portal_publication(1, "owner-job")
        .await
        .unwrap()
        .unwrap();
    assert!(crate::spaces::rename(&pool, "news", "moved").await.is_err());
    assert!(crate::spaces::delete(&pool, "news").await.is_err());
    let mut row = crate::spaces::get(&pool, "news").await.unwrap().unwrap();
    row.space_type = "wiki".into();
    assert!(crate::spaces::update(&pool, "news", &row).await.is_err());
    crate::publications::terminal(&pool, &op.id, "failed", "Build failed")
        .await
        .unwrap();
    crate::spaces::rename(&pool, "news", "moved").await.unwrap();
    let moved = get(&pool, "moved").await.unwrap().unwrap();
    moved.draft.validate("moved").unwrap();
    crate::spaces::delete(&pool, "moved").await.unwrap();
    cleanup(pool).await;
}
