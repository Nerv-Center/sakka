use super::*;
use crate::test_support::{cleanup, pool, seed, space_write};
use sakka_content::navigation::{Destination, NavigationDraft, NavigationItem, SpaceSelector};
fn draft(label: &str) -> NavigationDraft {
    NavigationDraft {
        menus: [(
            "header".into(),
            vec![NavigationItem {
                id: "home".into(),
                label: label.into(),
                target: Destination::Portal {
                    scope: SpaceSelector::ThisSpace {},
                },
                section_id: None,
                new_tab: false,
                icon: None,
            }],
        )]
        .into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn first_save_is_cas_and_drafts_never_replace_published_navigation() {
    let pool = pool().await;
    seed(&pool).await;
    assert!(get(&pool, "game").await.unwrap().is_none());
    let first = space_write(&pool, "game")
        .await
        .save_navigation(&draft("Home"), 0)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.revision, 1);
    assert!(
        space_write(&pool, "game")
            .await
            .save_navigation(&draft("Old tab"), 0)
            .await
            .unwrap()
            .is_none()
    );
    assert!(list_published(&pool).await.unwrap().is_empty());
    sqlx::query(crate::sq("UPDATE space_navigation SET published_json=draft_json,published_revision=revision WHERE id=$1")).bind(first.id).execute(&pool).await.unwrap();
    space_write(&pool, "game")
        .await
        .save_navigation(&draft("New draft"), 1)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        list_published(&pool).await.unwrap()[0].draft.menus["header"][0].label,
        "Home"
    );
    assert!(get(&pool, "other").await.unwrap().is_none());
    cleanup(pool).await;
}

#[tokio::test]
async fn removed_theme_slots_remain_editable_and_owner_rename_preserves_draft() {
    let pool = pool().await;
    seed(&pool).await;
    let mut value = draft("Home");
    value.menus.insert("languages".into(), vec![]);
    space_write(&pool, "game")
        .await
        .save_navigation(&value, 0)
        .await
        .unwrap()
        .unwrap();
    crate::spaces::rename(&pool, "game", "renamed")
        .await
        .unwrap();
    let state = get(&pool, "renamed").await.unwrap().unwrap();
    assert!(state.draft.menus.contains_key("languages"));
    assert!(get(&pool, "game").await.unwrap().is_none());
    cleanup(pool).await;
}

#[tokio::test]
async fn queued_and_published_menu_protect_target_deletion_without_exposing_drafts() {
    let pool = pool().await;
    seed(&pool).await;
    let page = space_write(&pool, "game")
        .await
        .create_space_page(&sakka_content::space_page::SpacePageDraft::blank(
            "Cast", "cast",
        ))
        .await
        .unwrap();
    let mut nav = draft("Cast");
    nav.menus.get_mut("header").unwrap()[0].target = Destination::Page {
        scope: SpaceSelector::ThisSpace {},
        key: page.key.clone(),
    };
    space_write(&pool, "game")
        .await
        .save_navigation(&nav, 0)
        .await
        .unwrap()
        .unwrap();
    assert!(
        space_write(&pool, "game")
            .await
            .enqueue_navigation_publication(1, "draft-target")
            .await
            .is_err()
    );
    let page_op = space_write(&pool, "game")
        .await
        .enqueue_space_page_publication(page.key.as_str(), 1, "publish-page")
        .await
        .unwrap()
        .unwrap();
    crate::publications::start(&pool, &page_op.id, "page-generation")
        .await
        .unwrap();
    crate::publications::succeed(&pool, &page_op.id)
        .await
        .unwrap();
    let op = space_write(&pool, "game")
        .await
        .enqueue_navigation_publication(1, "menu-request")
        .await
        .unwrap()
        .unwrap();
    assert!(
        space_write(&pool, "game")
            .await
            .delete_space_page(page.key.as_str())
            .await
            .is_err()
    );
    assert!(
        space_write(&pool, "other")
            .await
            .enqueue_navigation_publication(1, "menu-request")
            .await
            .unwrap()
            .is_none()
    );
    space_write(&pool, "game")
        .await
        .save_navigation(&NavigationDraft::default(), 1)
        .await
        .unwrap()
        .unwrap();
    crate::publications::start(&pool, &op.id, "menu-generation")
        .await
        .unwrap();
    crate::publications::succeed(&pool, &op.id).await.unwrap();
    assert_eq!(
        list_published(&pool).await.unwrap()[0].draft.menus["header"][0].label,
        "Cast"
    );
    assert!(
        space_write(&pool, "game")
            .await
            .delete_space_page(page.key.as_str())
            .await
            .is_err()
    );
    let clear = space_write(&pool, "game")
        .await
        .enqueue_navigation_publication(2, "clear-menu")
        .await
        .unwrap()
        .unwrap();
    crate::publications::start(&pool, &clear.id, "cleared-generation")
        .await
        .unwrap();
    crate::publications::succeed(&pool, &clear.id)
        .await
        .unwrap();
    assert!(
        space_write(&pool, "game")
            .await
            .delete_space_page(page.key.as_str())
            .await
            .unwrap()
    );
    cleanup(pool).await;
}

#[tokio::test]
async fn failed_menu_publication_releases_pending_dependencies() {
    let pool = pool().await;
    seed(&pool).await;
    space_write(&pool, "game")
        .await
        .save_navigation(&draft("Home"), 0)
        .await
        .unwrap()
        .unwrap();
    let op = space_write(&pool, "game")
        .await
        .enqueue_navigation_publication(1, "fail")
        .await
        .unwrap()
        .unwrap();
    assert!(crate::spaces::delete(&pool, "game").await.is_err());
    crate::publications::terminal(&pool, &op.id, "failed", "Build failed")
        .await
        .unwrap();
    assert!(list_published(&pool).await.unwrap().is_empty());
    crate::spaces::delete(&pool, "game").await.unwrap();
    cleanup(pool).await;
}
