use crate::test_support::{cleanup, pool, seed, space_write};
use sakka_content::{
    navigation::{
        ContentKey,
        identity::{ContentKind, OwnedSnapshots, ReferenceAddress},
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
    assert_eq!(super::restore(&pool, &snapshot).await.unwrap(), 3);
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
    assert_eq!(super::restore(&pool, &snapshot).await.unwrap(), 0);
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
    assert!(super::restore(&pool, &snapshot).await.is_err());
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
    assert!(super::restore(&pool, &snapshot).await.is_err());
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
    assert_eq!(super::restore(&pool, &exported()).await.unwrap(), 3);
    let home = crate::home_portal::get(&pool).await.unwrap().unwrap();
    assert_eq!((home.revision, home.published_revision), (1, Some(1)));
    cleanup(pool).await;
}
