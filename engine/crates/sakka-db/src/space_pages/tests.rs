use super::*;

#[tokio::test]
async fn page_routes_reject_case_aliases_and_host_reserved_names_before_saving() {
    let pool = pool().await;
    seed(&pool).await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('game','News','News')")
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        space_write(&pool, "game")
            .await
            .create_space_page(&SpacePageDraft::blank("News", "news"))
            .await
            .is_err()
    );
    space_write(&pool, "game")
        .await
        .create_space_page(&SpacePageDraft::blank("Cast", "Cast"))
        .await
        .unwrap();
    assert!(
        space_write(&pool, "game")
            .await
            .create_space_page(&SpacePageDraft::blank("Alias", "cast"))
            .await
            .is_err()
    );
    assert!(
        space_write(&pool, "game")
            .await
            .create_space_page(&SpacePageDraft::blank("Reserved", "CON"))
            .await
            .is_err()
    );
    cleanup(pool).await;
}
use crate::test_support::{cleanup, pool, seed, space_write};
use sakka_content::space_page::SpacePageDraft;

#[tokio::test]
async fn owners_can_reuse_slugs_but_not_read_or_delete_each_others_pages() {
    let pool = pool().await;
    seed(&pool).await;
    let draft = SpacePageDraft::blank("Characters", "characters");
    let first = space_write(&pool, "game")
        .await
        .create_space_page(&draft)
        .await
        .unwrap();
    let other = space_write(&pool, "other")
        .await
        .create_space_page(&draft)
        .await
        .unwrap();
    assert_ne!(first.key, other.key);
    assert!(
        space_write(&pool, "game")
            .await
            .create_space_page(&draft)
            .await
            .is_err()
    );
    assert!(
        get(&pool, "other", first.key.as_str())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        !space_write(&pool, "other")
            .await
            .delete_space_page(first.key.as_str())
            .await
            .unwrap()
    );
    assert!(
        get(&pool, "game", first.key.as_str())
            .await
            .unwrap()
            .is_some()
    );
    cleanup(pool).await;
}

#[tokio::test]
async fn stale_save_cannot_overwrite_or_rekey_current_draft() {
    let pool = pool().await;
    seed(&pool).await;
    let mut draft = SpacePageDraft::blank("Characters", "characters");
    let first = space_write(&pool, "game")
        .await
        .create_space_page(&draft)
        .await
        .unwrap();
    draft.slug = "cast".into();
    draft.title = "The cast".into();
    let next = space_write(&pool, "game")
        .await
        .save_space_page(first.key.as_str(), &draft, 1)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(next.revision, 2);
    assert!(
        space_write(&pool, "game")
            .await
            .save_space_page(first.key.as_str(), &SpacePageDraft::blank("Old", "old"), 1)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        get(&pool, "game", first.key.as_str())
            .await
            .unwrap()
            .unwrap()
            .draft
            .slug,
        "cast"
    );
    assert!(list_published(&pool).await.unwrap().is_empty());
    cleanup(pool).await;
}

#[tokio::test]
async fn published_path_is_reserved_until_new_snapshot_is_activated() {
    let pool = pool().await;
    seed(&pool).await;
    let mut draft = SpacePageDraft::blank("Characters", "characters");
    let first = space_write(&pool, "game")
        .await
        .create_space_page(&draft)
        .await
        .unwrap();
    sqlx::query(crate::sq("UPDATE space_pages SET published_json=draft_json,published_slug=draft_slug,published_revision=revision WHERE id=$1")).bind(first.id).execute(&pool).await.unwrap();
    draft.slug = "cast".into();
    draft.title = "New title".into();
    space_write(&pool, "game")
        .await
        .save_space_page(first.key.as_str(), &draft, 1)
        .await
        .unwrap()
        .unwrap();
    let live = list_published(&pool).await.unwrap();
    assert_eq!(live[0].draft.slug, "characters");
    assert_eq!(live[0].draft.title, "Characters");
    assert!(
        space_write(&pool, "game")
            .await
            .create_space_page(&SpacePageDraft::blank("Replacement", "characters"))
            .await
            .is_err()
    );
    assert!(
        space_write(&pool, "game")
            .await
            .create_space_page(&SpacePageDraft::blank("Replacement", "cast"))
            .await
            .is_err()
    );
    cleanup(pool).await;
}

#[tokio::test]
async fn list_is_owner_scoped_bounded_and_does_not_return_documents() {
    let pool = pool().await;
    seed(&pool).await;
    for i in 0..28 {
        space_write(&pool, "game")
            .await
            .create_space_page(&SpacePageDraft::blank(
                &format!("Page {i:02}"),
                &format!("page-{i:02}"),
            ))
            .await
            .unwrap();
    }
    space_write(&pool, "other")
        .await
        .create_space_page(&SpacePageDraft::blank("Foreign", "foreign"))
        .await
        .unwrap();
    let first = list(&pool, "game", "", None, 25, 0).await.unwrap();
    assert_eq!(first.total, 28);
    assert_eq!(first.items.len(), 25);
    let last = list(&pool, "game", "", None, 25, 25).await.unwrap();
    assert_eq!(last.items.len(), 3);
    assert!(
        first
            .items
            .iter()
            .all(|a| last.items.iter().all(|b| a.key != b.key))
    );
    assert_eq!(
        list(&pool, "game", "Page 27", None, 25, 0)
            .await
            .unwrap()
            .total,
        1
    );
    assert_eq!(
        list(&pool, "game", "%' OR 1=1 --", None, 25, 0)
            .await
            .unwrap()
            .total,
        0
    );
    assert!(!serde_json::to_string(&first).unwrap().contains("document"));
    cleanup(pool).await;
}

#[tokio::test]
async fn category_path_and_invalid_owner_cannot_be_used_for_a_page() {
    let pool = pool().await;
    seed(&pool).await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('game','news','News')")
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        space_write(&pool, "game")
            .await
            .create_space_page(&SpacePageDraft::blank("News", "news"))
            .await
            .is_err()
    );
    // No writer exists for a missing space, so nothing can create a Page in it.
    assert!(matches!(
        crate::spaces::authorized_write::begin_authorized_write(
            &pool,
            crate::grant_authority::GrantActor::GlobalToken,
            "absent"
        )
        .await
        .unwrap(),
        crate::spaces::authorized_write::BeginSpaceWrite::HiddenOrMissing
    ));
    sqlx::query("UPDATE spaces SET space_type='wiki' WHERE slug='other'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        space_write(&pool, "other")
            .await
            .create_space_page(&SpacePageDraft::blank("Page", "page"))
            .await
            .is_err()
    );
    cleanup(pool).await;
}

#[tokio::test]
async fn publication_captures_saved_page_and_keeps_later_draft_private() {
    let pool = pool().await;
    seed(&pool).await;
    let mut draft = SpacePageDraft::blank("Characters", "characters");
    let first = space_write(&pool, "game")
        .await
        .create_space_page(&draft)
        .await
        .unwrap();
    let op = space_write(&pool, "game")
        .await
        .enqueue_space_page_publication(first.key.as_str(), 1, "page-request")
        .await
        .unwrap()
        .unwrap();
    draft.slug = "cast".into();
    space_write(&pool, "game")
        .await
        .save_space_page(first.key.as_str(), &draft, 1)
        .await
        .unwrap()
        .unwrap();
    assert!(
        space_write(&pool, "game")
            .await
            .create_space_page(&SpacePageDraft::blank("Collision", "characters"))
            .await
            .is_err()
    );
    assert_eq!(
        space_write(&pool, "game")
            .await
            .enqueue_space_page_publication(first.key.as_str(), 1, "page-request")
            .await
            .unwrap()
            .unwrap()
            .id,
        op.id
    );
    assert!(
        space_write(&pool, "other")
            .await
            .enqueue_space_page_publication(first.key.as_str(), 1, "page-request")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        space_write(&pool, "game")
            .await
            .delete_space_page(first.key.as_str())
            .await
            .is_err()
    );
    assert!(
        crate::spaces::rename(&pool, "game", "renamed")
            .await
            .is_err()
    );
    crate::publications::start(&pool, &op.id, "generation")
        .await
        .unwrap();
    crate::publications::succeed(&pool, &op.id).await.unwrap();
    assert_eq!(
        list_published(&pool).await.unwrap()[0].draft.slug,
        "characters"
    );
    let state = get(&pool, "game", first.key.as_str())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            state.draft.slug.as_str(),
            state.revision,
            state.published_revision
        ),
        ("cast", 2, Some(1))
    );
    assert!(
        space_write(&pool, "game")
            .await
            .create_space_page(&SpacePageDraft::blank("Replacement", "characters"))
            .await
            .is_err()
    );
    cleanup(pool).await;
}
