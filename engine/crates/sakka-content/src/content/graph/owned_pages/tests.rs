use super::*;
use crate::{
    navigation::{
        Destination, NavigationDraft, NavigationItem, NavigationSnapshot, SpaceSelector,
        identity::SpacePageExport,
    },
    space_page::SpacePageDraft,
};

fn fixture() -> (tempfile::TempDir, SiteConfig, OwnedSnapshots) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("sakka.toml"),
        "title='Test'\nbase_url='https://site.test/base'\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.path().join("content/game/news")).unwrap();
    std::fs::write(dir.path().join("content/game/_space.toml"), "name='Game'\n").unwrap();
    let owner = ContentKey::new();
    let key = ContentKey::new();
    let snapshot = SpacePageSnapshot {
        key: key.clone(),
        space: "game".into(),
        draft: SpacePageDraft::blank("Characters", "characters"),
        revision: 1,
    };
    let refs = vec![
        ReferenceAddress {
            key: owner.clone(),
            kind: ContentKind::Space,
            owner_key: None,
            category: "".into(),
            slug: "game".into(),
        },
        ReferenceAddress {
            key,
            kind: ContentKind::Page,
            owner_key: Some(owner),
            category: "".into(),
            slug: "characters".into(),
        },
    ];
    let config = SiteConfig::load(dir.path()).unwrap();
    (
        dir,
        config,
        OwnedSnapshots {
            portals: vec![],
            pages: vec![snapshot],
            navigation: vec![],
            references: refs,
        },
    )
}

#[test]
fn published_page_export_loads_without_database_and_conflicting_keys_fail() {
    let (dir, config, snapshots) = fixture();
    let page = &snapshots.pages[0];
    let pages = dir.path().join("content/game/_pages");
    std::fs::create_dir(&pages).unwrap();
    let path = pages.join(format!("{}.json", page.key.as_str()));
    let export = SpacePageExport {
        version: 1,
        page: page.clone(),
        references: snapshots.references.clone(),
    };
    std::fs::write(&path, serde_json::to_vec(&export).unwrap()).unwrap();
    let graph =
        ContentGraph::load(&dir.path().join("content"), config.clone(), false, None).unwrap();
    assert_eq!(graph.owned_pages().len(), 1);
    let url = graph
        .published_destinations()
        .resolve(
            &Destination::Page {
                scope: SpaceSelector::ThisSpace {},
                key: page.key.clone(),
            },
            graph.owner_key("game"),
            None,
        )
        .unwrap();
    assert_eq!(url, "https://site.test/base/blogs/game/characters/");
    let mut bad = export;
    bad.page.space = "other".into();
    std::fs::write(path, serde_json::to_vec(&bad).unwrap()).unwrap();
    assert!(ContentGraph::load(&dir.path().join("content"), config, false, None).is_err());
}

#[test]
fn private_owner_never_enters_public_destination_index() {
    let (dir, config, snapshots) = fixture();
    std::fs::write(
        dir.path().join("content/game/_space.toml"),
        "name='Game'\nvisibility='private'\n",
    )
    .unwrap();
    let mut graph = ContentGraph::load(&dir.path().join("content"), config, true, None).unwrap();
    graph.set_owned_snapshots(snapshots).unwrap();
    assert!(graph.owner_key("game").is_none());
    assert_eq!(graph.published_destinations().entries().count(), 0);
    let exported = graph.public_owned_snapshots();
    assert!(exported.pages.is_empty());
    assert!(exported.references.is_empty());
}

#[test]
fn export_edits_invalidate_the_graph_cache() {
    let (dir, config, snapshots) = fixture();
    let page = &snapshots.pages[0];
    let pages = dir.path().join("content/game/_pages");
    std::fs::create_dir(&pages).unwrap();
    let path = pages.join(format!("{}.json", page.key.as_str()));
    let mut export = SpacePageExport {
        version: 1,
        page: page.clone(),
        references: snapshots.references,
    };
    std::fs::write(&path, serde_json::to_vec(&export).unwrap()).unwrap();
    let first = ContentGraph::load_cached(dir.path(), config.clone(), false, None).unwrap();
    export.page.draft.title = "Updated character guide".into();
    std::fs::write(path, serde_json::to_vec(&export).unwrap()).unwrap();
    let second = ContentGraph::load_cached(dir.path(), config, false, None).unwrap();
    assert!(!std::sync::Arc::ptr_eq(&first, &second));
    assert_eq!(
        second.owned_pages()[0].draft.title,
        "Updated character guide"
    );
}

#[test]
fn portal_alone_exports_portable_destinations_without_pages_or_menus() {
    let (dir, config, snapshots) = fixture();
    let owner = snapshots.references[0].clone();
    let export = serde_json::json!({"version":4,"portal":{
        "space":"game","revision":1,"draft":{"document":{"version":3,"sections":[
            {"id":"hero","name":"Hero","type":"hero","title":"Game",
             "cta_label":"Explore","cta_target":{"kind":"portal","scope":{"kind":"this_space"}},"cta_section_id":"hero"}
        ]}}},"references":[owner]});
    std::fs::write(
        dir.path().join("content/game/_portal.json"),
        serde_json::to_vec(&export).unwrap(),
    )
    .unwrap();
    let graph = ContentGraph::load(&dir.path().join("content"), config, false, None).unwrap();
    let href = graph
        .published_destinations()
        .resolve(
            &Destination::Portal {
                scope: SpaceSelector::ThisSpace {},
            },
            graph.owner_key("game"),
            Some("hero"),
        )
        .unwrap();
    assert_eq!(
        href,
        "https://site.test/base/blogs/game/#portal-game-section-hero"
    );
    assert!(graph.owned_pages().is_empty());
    assert!(graph.owned_navigation().is_empty());
}

fn reference(
    kind: ContentKind,
    owner: Option<&ContentKey>,
    category: &str,
    slug: &str,
) -> ReferenceAddress {
    ReferenceAddress {
        key: ContentKey::new(),
        kind,
        owner_key: owner.cloned(),
        category: category.into(),
        slug: slug.into(),
    }
}

#[test]
fn a_menu_linking_to_left_out_content_drops_the_item_and_records_the_address() {
    let (dir, config, mut snapshots) = fixture();
    let owner = snapshots.references[0].key.clone();
    let long = "a".repeat(135);
    let post = reference(ContentKind::Post, Some(&owner), "news", &long);
    let target = Destination::Post {
        scope: SpaceSelector::ThisSpace {},
        key: post.key.clone(),
    };
    snapshots.references.push(post);
    snapshots.navigation.push(NavigationSnapshot {
        space: "game".into(),
        draft: NavigationDraft {
            menus: [(
                "header".into(),
                vec![NavigationItem {
                    id: "launch".into(),
                    label: "Launch".into(),
                    target,
                    section_id: None,
                    new_tab: false,
                    icon: None,
                }],
            )]
            .into(),
            ..Default::default()
        },
        revision: 1,
    });
    let mut graph = ContentGraph::load(&dir.path().join("content"), config, true, None).unwrap();
    graph.set_owned_snapshots(snapshots).unwrap();
    let navigation = graph.navigation_for("game").unwrap();
    let menus = graph
        .published_destinations()
        .menus(&navigation.draft, graph.owner_key("game").unwrap(), "")
        .unwrap();
    assert!(menus["header"].is_empty());
    assert_eq!(graph.links_to_left_out(), [format!("game/news/{long}")]);
}

#[test]
fn public_snapshots_keep_the_references_the_build_left_out() {
    let (dir, config, mut snapshots) = fixture();
    let owner = snapshots.references[0].key.clone();
    let post = reference(ContentKind::Post, Some(&owner), "news", &"a".repeat(135));
    snapshots.references.push(post.clone());
    let mut graph = ContentGraph::load(&dir.path().join("content"), config, true, None).unwrap();
    graph.set_owned_snapshots(snapshots).unwrap();
    assert!(graph.published_destinations().get(&post.key).is_none());
    assert!(!graph.reference_addresses().contains(&post));
    assert!(graph.public_owned_snapshots().references.contains(&post));
}

#[test]
fn a_dropped_space_takes_its_categories_and_posts_with_it() {
    let (dir, config, mut snapshots) = fixture();
    let long = "s".repeat(135);
    let space = reference(ContentKind::Space, None, "", &long);
    let category = reference(ContentKind::Category, Some(&space.key), "", "news");
    let post = reference(ContentKind::Post, Some(&space.key), "news", "launch");
    let keys = [space.key.clone(), category.key.clone(), post.key.clone()];
    snapshots.references.extend([space, category, post]);
    let mut graph = ContentGraph::load(&dir.path().join("content"), config, true, None).unwrap();
    graph.set_owned_snapshots(snapshots).unwrap();
    for key in &keys {
        assert!(graph.published_destinations().get(key).is_none());
    }
    assert!(
        graph
            .reference_addresses()
            .iter()
            .all(|r| !keys.contains(&r.key))
    );
}
