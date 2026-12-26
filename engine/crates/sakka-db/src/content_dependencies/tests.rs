use super::*;
use crate::test_support::{cleanup, pool, seed, space_write};
use sakka_content::content::space_visibility::SpaceVisibility;
use sakka_content::{
    navigation::{NavigationDraft, NavigationItem},
    space_page::SpacePageDraft,
};

#[tokio::test]
async fn deleting_a_global_page_releases_only_its_published_destinations() {
    let pool = pool().await;
    seed(&pool).await;
    let page = space_write(&pool, "game")
        .await
        .create_space_page(&SpacePageDraft::blank("Cast", "cast"))
        .await
        .unwrap();
    let op = space_write(&pool, "game")
        .await
        .enqueue_space_page_publication(page.key.as_str(), 1, "cast")
        .await
        .unwrap()
        .unwrap();
    crate::publications::start(&pool, &op.id, "cast")
        .await
        .unwrap();
    crate::publications::succeed(&pool, &op.id).await.unwrap();
    let document=serde_json::from_value(serde_json::json!({"version":3,"space":"game","sections":[
        {"id":"links","name":"Links","type":"buttons","items":[{"label":"Cast","target":{"kind":"page","scope":{"kind":"this_space"},"key":page.key}}]}
    ]})).unwrap();
    let draft = sakka_content::page_document::PageDraft {
        title: "Global".into(),
        document,
        in_nav: false,
        nav_order: 0,
    };
    crate::page_drafts::create(&pool, "global", &draft, "blank-sections")
        .await
        .unwrap();
    let op = crate::test_support::enqueue_page(&pool, "global", 0, "global")
        .await
        .unwrap()
        .unwrap();
    assert!(!crate::pages::delete(&pool, "global").await.unwrap());
    assert!(
        space_write(&pool, "game")
            .await
            .delete_space_page(page.key.as_str())
            .await
            .is_err()
    );
    crate::publications::start(&pool, &op.id, "global")
        .await
        .unwrap();
    crate::publications::succeed(&pool, &op.id).await.unwrap();
    assert!(
        space_write(&pool, "game")
            .await
            .delete_space_page(page.key.as_str())
            .await
            .is_err()
    );
    assert!(crate::pages::delete(&pool, "global").await.unwrap());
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
async fn portal_and_global_publishers_reject_draft_targets_and_protect_live_links() {
    let pool = pool().await;
    seed(&pool).await;
    let page = space_write(&pool, "game")
        .await
        .create_space_page(&SpacePageDraft::blank("Cast", "cast"))
        .await
        .unwrap();
    let document:sakka_content::page_document::PageDocument=serde_json::from_value(serde_json::json!({"version":3,"space":"game","sections":[
        {"id":"links","name":"Links","type":"buttons","items":[{"label":"Cast","target":{"kind":"page","scope":{"kind":"this_space"},"key":page.key}}]}
    ]})).unwrap();
    let portal = sakka_content::space_portal::SpacePortalDraft {
        document: document.clone(),
    };
    space_write(&pool, "game")
        .await
        .save_portal(&portal, 0)
        .await
        .unwrap();
    assert!(
        space_write(&pool, "game")
            .await
            .enqueue_portal_publication(1, "portal-draft")
            .await
            .is_err()
    );
    let global = sakka_content::page_document::PageDraft {
        title: "Global".into(),
        document: document.clone(),
        in_nav: false,
        nav_order: 0,
    };
    crate::page_drafts::create(&pool, "global", &global, "blank-sections")
        .await
        .unwrap();
    assert!(
        crate::test_support::enqueue_page(&pool, "global", 0, "global-draft")
            .await
            .is_err()
    );
    let op = space_write(&pool, "game")
        .await
        .enqueue_space_page_publication(page.key.as_str(), 1, "publish-cast")
        .await
        .unwrap()
        .unwrap();
    crate::publications::start(&pool, &op.id, "cast")
        .await
        .unwrap();
    crate::publications::succeed(&pool, &op.id).await.unwrap();
    let op = space_write(&pool, "game")
        .await
        .enqueue_portal_publication(1, "portal-live")
        .await
        .unwrap()
        .unwrap();
    crate::publications::start(&pool, &op.id, "portal")
        .await
        .unwrap();
    crate::publications::succeed(&pool, &op.id).await.unwrap();
    let mut tx = references::begin_write(&pool).await.unwrap();
    assert!(guard_delete(&mut tx, page.key.as_str()).await.is_err());
    tx.rollback().await.unwrap();
    cleanup(pool).await;
}

#[tokio::test]
async fn categories_cannot_claim_draft_live_or_accepted_page_paths() {
    let pool = pool().await;
    seed(&pool).await;
    let page = space_write(&pool, "game")
        .await
        .create_space_page(&SpacePageDraft::blank("Cast", "cast"))
        .await
        .unwrap();
    let row = crate::categories::CategoryRow {
        space: "game".into(),
        slug: "cast".into(),
        name: "Collision".into(),
        description: None,
        icon: None,
        color: None,
        sort_order: 0,
    };
    assert!(crate::categories::insert(&pool, &row).await.is_err());
    let mut other = row.clone();
    other.slug = "news".into();
    crate::categories::insert(&pool, &other).await.unwrap();
    assert!(
        crate::categories::rename(&pool, "game", "news", "cast")
            .await
            .is_err()
    );
    assert!(
        crate::categories::get(&pool, "game", "news")
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        crate::space_pages::get(&pool, "game", page.key.as_str())
            .await
            .unwrap()
            .is_some()
    );
    cleanup(pool).await;
}

#[tokio::test]
async fn supporting_content_keeps_its_owner_a_blog_space() {
    let pool = pool().await;
    seed(&pool).await;
    space_write(&pool, "game")
        .await
        .create_space_page(&SpacePageDraft::blank("Cast", "cast"))
        .await
        .unwrap();
    let mut row = crate::spaces::get(&pool, "game").await.unwrap().unwrap();
    row.space_type = "wiki".into();
    assert!(crate::spaces::update(&pool, "game", &row).await.is_err());
    cleanup(pool).await;
}

/// Publishes a header menu that links an article with the given
/// `publish_at` and returns the error the publication request fails with. If
/// `refused`, the article's author lost access before that time.
async fn menu_link_error(publish_at: &str, refused: bool) -> anyhow::Error {
    let pool = pool().await;
    seed(&pool).await;
    let author = if refused {
        let author = crate::users::create(&pool, "removed", "test", crate::users::Role::User)
            .await
            .unwrap();
        Some(author)
    } else {
        None
    };
    sqlx::query(crate::sq("INSERT INTO posts(space,category,slug,title,date,content_type,file_mtime,publish_at,author_id) VALUES('game','news','first','First','2026-01-01','blog',0,$1,$2)"))
        .bind(publish_at)
        .bind(author)
        .execute(&pool)
        .await
        .unwrap();
    if let Some(author) = author {
        crate::permissions::set(&pool, author, "game", "author")
            .await
            .unwrap();
        crate::test_support::lose_access_before_due(&pool, async {
            crate::permissions::delete(&pool, author, "game")
                .await
                .unwrap();
        })
        .await;
    }
    references::backfill(&pool).await.unwrap();
    let reference = references::owned(
        &pool,
        "post",
        "game",
        "news",
        "first",
        references::ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    let nav = NavigationDraft {
        menus: [(
            "header".into(),
            vec![NavigationItem {
                id: "article".into(),
                label: "Article".into(),
                target: Destination::Post {
                    scope: SpaceSelector::ThisSpace {},
                    key: reference.key.try_into().unwrap(),
                },
                section_id: None,
                new_tab: false,
                icon: None,
            }],
        )]
        .into(),
        ..Default::default()
    };
    space_write(&pool, "game")
        .await
        .save_navigation(&nav, 0)
        .await
        .unwrap();
    let error = space_write(&pool, "game")
        .await
        .enqueue_navigation_publication(1, "menu")
        .await
        .expect_err("published a menu linking an article that is not live");
    cleanup(pool).await;
    error
}

#[tokio::test]
async fn far_future_publish_at_is_a_scheduled_destination() {
    let error = menu_link_error("9999-12-31T23:59:59-23:59", false).await;
    assert_eq!(error.to_string(), "Destination article is scheduled");
}

#[tokio::test]
async fn a_refused_due_article_is_not_a_public_destination() {
    let error = menu_link_error("2000-01-01T00:00:00Z", true).await;
    assert_eq!(error.to_string(), "Destination article is not public");
}

#[tokio::test]
async fn unreadable_publish_at_is_a_parse_error() {
    let error = menu_link_error("garbage", false).await;
    assert!(error.is::<sakka_content::dates::ParseError>(), "{error:?}");
}

#[tokio::test]
async fn referenced_articles_cannot_be_hidden_or_moved_to_another_owner() {
    let pool = pool().await;
    seed(&pool).await;
    sqlx::query("INSERT INTO posts(space,category,slug,title,date,content_type,file_mtime) VALUES('game','news','first','First','2026-01-01','blog',0)").execute(&pool).await.unwrap();
    references::backfill(&pool).await.unwrap();
    let reference = references::owned(
        &pool,
        "post",
        "game",
        "news",
        "first",
        references::ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    let nav = NavigationDraft {
        menus: [(
            "header".into(),
            vec![NavigationItem {
                id: "article".into(),
                label: "Article".into(),
                target: Destination::Post {
                    scope: SpaceSelector::ThisSpace {},
                    key: reference.key.try_into().unwrap(),
                },
                section_id: None,
                new_tab: false,
                icon: None,
            }],
        )]
        .into(),
        ..Default::default()
    };
    space_write(&pool, "game")
        .await
        .save_navigation(&nav, 0)
        .await
        .unwrap();
    let op = space_write(&pool, "game")
        .await
        .enqueue_navigation_publication(1, "menu")
        .await
        .unwrap()
        .unwrap();
    crate::publications::start(&pool, &op.id, "generation")
        .await
        .unwrap();
    crate::publications::succeed(&pool, &op.id).await.unwrap();
    let original = crate::posts::list_all(&pool, 10, 0)
        .await
        .unwrap()
        .remove(0);
    let mut row = original.clone();
    row.visibility = sakka_content::content::post_visibility::PostVisibility::Private;
    assert!(crate::posts::upsert(&pool, &row).await.is_err());
    let mut row = original.clone();
    row.draft = true;
    assert!(crate::posts::upsert(&pool, &row).await.is_err());
    let mut row = original.clone();
    row.publish_at = Some("2999-01-01T00:00:00Z".into());
    assert!(crate::posts::upsert(&pool, &row).await.is_err());
    let mut row = original.clone();
    row.publish_at = Some("9999-12-31T23:59:59-23:59".into());
    assert!(crate::posts::upsert(&pool, &row).await.is_err());
    let mut row = original;
    row.publish_at = Some("2000-01-01T00:00:00Z".into());
    crate::posts::upsert(&pool, &row).await.unwrap();
    assert!(
        crate::posts::move_category_posts(&pool, "game", "news", "other", "news")
            .await
            .is_err()
    );
    let mut space = crate::spaces::get(&pool, "game").await.unwrap().unwrap();
    space.visibility = SpaceVisibility::Private;
    assert!(crate::spaces::update(&pool, "game", &space).await.is_err());
    assert_eq!(
        crate::posts::list_all(&pool, 10, 0).await.unwrap()[0].visibility,
        sakka_content::content::post_visibility::PostVisibility::Public
    );
    cleanup(pool).await;
}
