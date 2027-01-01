use crate::test_support::{cleanup, pool, seed, space_write};
use sakka_content::{
    navigation::{
        ContentKey, Destination, NavigationItem, SpaceSelector,
        identity::{ContentKind, OwnedSnapshots, ReferenceAddress},
        private_links::PrivateSpaceLink,
    },
    space_page::{SpacePageDraft, SpacePageSnapshot},
};

fn exported() -> OwnedSnapshots {
    let owner = ContentKey::new();
    let key = ContentKey::new();
    let navigation=serde_json::from_value(serde_json::json!({"space":"game","revision":2,"draft":{"version":1,"menus":{"header":[
        {"id":"cast","label":"Cast","target":{"kind":"page","scope":{"kind":"this_space"},"key":key}}
    ]}}})).unwrap();
    OwnedSnapshots {
        pages: vec![SpacePageSnapshot {
            space: "game".into(),
            key: key.clone(),
            revision: 3,
            draft: SpacePageDraft::blank("Cast", "cast"),
        }],
        navigation: vec![navigation],
        portals: vec![sakka_content::space_portal::PortalSnapshot {
            space: "game".into(),
            revision: 2,
            draft: sakka_content::space_portal::SpacePortalDraft {
                document: Default::default(),
            },
        }],
        references: vec![
            ReferenceAddress {
                key: owner.clone(),
                kind: ContentKind::Space,
                owner_key: None,
                category: String::new(),
                slug: "game".into(),
            },
            ReferenceAddress {
                key,
                kind: ContentKind::Page,
                owner_key: Some(owner),
                category: String::new(),
                slug: "cast".into(),
            },
        ],
    }
}

#[tokio::test]
async fn restore_preserves_export_keys_and_never_overwrites_later_drafts() {
    let pool = pool().await;
    seed(&pool).await;
    let snapshot = exported();
    assert!(super::needed(&pool).await.unwrap());
    assert_eq!(
        super::restore(&pool, snapshot.clone())
            .await
            .unwrap()
            .documents,
        3
    );
    let key = snapshot.pages[0].key.as_str();
    let page = crate::space_pages::get(&pool, "game", key)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(page.published_revision, Some(3));
    assert_eq!(page.draft.title, "Cast");
    assert_eq!(
        serde_json::to_value(
            &crate::space_navigation::list_published(&pool)
                .await
                .unwrap()[0]
                .draft
        )
        .unwrap(),
        serde_json::to_value(&snapshot.navigation[0].draft).unwrap()
    );
    assert!(
        space_write(&pool, "game")
            .await
            .delete_space_page(key)
            .await
            .is_err()
    );
    space_write(&pool, "game")
        .await
        .save_space_page(key, &SpacePageDraft::blank("Private revision", "cast"), 3)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        super::restore(&pool, snapshot.clone())
            .await
            .unwrap()
            .documents,
        0
    );
    assert_eq!(
        crate::space_pages::get(&pool, "game", key)
            .await
            .unwrap()
            .unwrap()
            .draft
            .title,
        "Private revision"
    );
    assert!(!super::needed(&pool).await.unwrap());
    cleanup(pool).await;
}

#[tokio::test]
async fn restore_rejects_foreign_identity_and_missing_links_without_partial_import() {
    let pool = pool().await;
    seed(&pool).await;
    let mut snapshot = exported();
    let other = crate::content_references::at_address(&pool, "space", "", "", "other")
        .await
        .unwrap()
        .unwrap();
    let old = snapshot.references[0].key.clone();
    snapshot.references[0].key = other.key.try_into().unwrap();
    snapshot.references[1].owner_key = Some(snapshot.references[0].key.clone());
    assert!(super::restore(&pool, snapshot.clone()).await.is_err());
    assert!(
        crate::space_pages::list_published(&pool)
            .await
            .unwrap()
            .is_empty()
    );
    snapshot.references[0].key = old.clone();
    snapshot.references[1].owner_key = Some(old);
    snapshot.navigation[0]
        .draft
        .menus
        .get_mut("header")
        .unwrap()[0]
        .target = sakka_content::navigation::Destination::Page {
        scope: sakka_content::navigation::SpaceSelector::ThisSpace {},
        key: ContentKey::new(),
    };
    assert!(super::restore(&pool, snapshot.clone()).await.is_err());
    assert!(
        crate::space_pages::list_published(&pool)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(super::needed(&pool).await.unwrap());
    cleanup(pool).await;
}

/// Startup creates the home Portal row before a restore can run; the restore
/// neither refuses because of it nor changes it.
#[tokio::test]
async fn restore_ignores_the_home_portal_row() {
    let pool = pool().await;
    seed(&pool).await;
    assert!(
        crate::home_portal::migrate_home_sections(&pool)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(
        super::restore(&pool, exported()).await.unwrap().documents,
        3
    );
    let home = crate::home_portal::get(&pool).await.unwrap().unwrap();
    assert_eq!((home.revision, home.published_revision), (1, Some(1)));
    cleanup(pool).await;
}

#[tokio::test]
async fn restore_keeps_a_link_to_left_out_content_and_names_its_address() {
    let pool = pool().await;
    seed(&pool).await;
    crate::categories::insert(
        &pool,
        &crate::categories::CategoryRow {
            space: "game".into(),
            slug: "news".into(),
            name: "News".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
    let long = "a".repeat(135);
    let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(
        "---\ntitle='Long'\ndate='2026-01-01'\n---\nBody",
    )
    .unwrap();
    crate::posts::upsert(
        &pool,
        &crate::posts::row_from_fm(
            "game",
            "news",
            &long,
            &fm,
            std::path::Path::new("absent.typ"),
            None,
        ),
    )
    .await
    .unwrap();
    let space = crate::content_references::at_address(&pool, "space", "", "", "game")
        .await
        .unwrap()
        .unwrap();
    let post = crate::content_references::at_address(&pool, "post", &space.key, "news", &long)
        .await
        .unwrap()
        .unwrap();
    let mut snapshot = exported();
    let post_key: ContentKey = post.key.clone().try_into().unwrap();
    snapshot.references.push(ReferenceAddress {
        key: post_key.clone(),
        kind: ContentKind::Post,
        owner_key: Some(snapshot.references[0].key.clone()),
        category: "news".into(),
        slug: long.clone(),
    });
    snapshot.navigation[0]
        .draft
        .menus
        .get_mut("header")
        .unwrap()
        .push(NavigationItem {
            id: "launch".into(),
            label: "Launch".into(),
            target: Destination::Post {
                scope: SpaceSelector::ThisSpace {},
                key: post_key,
            },
            section_id: None,
            new_tab: false,
            icon: None,
        });
    let restored = super::restore(&pool, snapshot.clone()).await.unwrap();
    assert_eq!(
        restored,
        super::Restored {
            documents: 3,
            links_to_left_out: vec![format!("game/news/{long}")],
            links_to_private_spaces: vec![],
        }
    );
    assert!(
        crate::posts::delete(&pool, "game", "news", &long)
            .await
            .is_err()
    );
    cleanup(pool).await;
}

/// A space's export files stay in its folder when it becomes private, and its
/// menu can link to its own pages.
#[tokio::test]
async fn a_private_space_keeps_the_links_into_itself() {
    let pool = pool().await;
    seed(&pool).await;
    sqlx::query("UPDATE spaces SET visibility='private' WHERE slug='game'")
        .execute(&pool)
        .await
        .unwrap();
    let snapshot = exported();
    let restored = super::restore(&pool, snapshot.clone()).await.unwrap();
    assert_eq!(
        restored,
        super::Restored {
            documents: 3,
            ..Default::default()
        }
    );
    let navigation = crate::space_navigation::list_published(&pool)
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&navigation[0].draft).unwrap(),
        serde_json::to_value(&snapshot.navigation[0].draft).unwrap()
    );
    cleanup(pool).await;
}

/// An author can change `_space.toml` while an exported menu still links into
/// the space, and older exports can hold such a link. The menu is restored
/// without it.
#[tokio::test]
async fn restore_leaves_out_a_link_into_a_private_space() {
    let pool = pool().await;
    seed(&pool).await;
    sqlx::query("UPDATE spaces SET visibility='private' WHERE slug='other'")
        .execute(&pool)
        .await
        .unwrap();
    let mut snapshot = exported();
    let without_link = serde_json::to_value(&snapshot.navigation[0].draft).unwrap();
    let other = ContentKey::new();
    snapshot.references.push(ReferenceAddress {
        key: other.clone(),
        kind: ContentKind::Space,
        owner_key: None,
        category: String::new(),
        slug: "other".into(),
    });
    snapshot.navigation[0]
        .draft
        .menus
        .get_mut("header")
        .unwrap()
        .push(NavigationItem {
            id: "other".into(),
            label: "Old notes".into(),
            target: Destination::Portal {
                scope: SpaceSelector::Space { key: other.clone() },
            },
            section_id: None,
            new_tab: false,
            icon: None,
        });
    let restored = super::restore(&pool, snapshot.clone()).await.unwrap();
    assert_eq!(
        restored,
        super::Restored {
            documents: 3,
            links_to_left_out: vec![],
            links_to_private_spaces: vec![PrivateSpaceLink {
                document: "header menu of game".into(),
                label: "Old notes".into(),
            }],
        }
    );
    assert_eq!(
        serde_json::to_value(
            &crate::space_navigation::list_published(&pool)
                .await
                .unwrap()[0]
                .draft
        )
        .unwrap(),
        without_link
    );
    let recorded: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM content_dependencies WHERE owner_key=$1",
    ))
    .bind(other.as_str())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(recorded, 0);
    cleanup(pool).await;
}
