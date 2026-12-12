use super::*;
use crate::navigation::{
    Destination, LinkDestination, NavigationDraft, NavigationItem, SpaceSelector,
};

fn fixture() -> (
    PublishedDestinationIndex,
    ContentKey,
    ContentKey,
    ContentKey,
) {
    let owner = ContentKey::new();
    let other = ContentKey::new();
    let page = ContentKey::new();
    let mut index = PublishedDestinationIndex::default();
    for (key, url) in [
        (&owner, "https://site.test/base/blogs/game/"),
        (&other, "https://site.test/base/blogs/other/"),
    ] {
        index
            .insert(PublishedDestination {
                key: key.clone(),
                owner_key: key.clone(),
                kind: DestinationKind::Portal,
                url: url.into(),
                sections: Default::default(),
            })
            .unwrap();
    }
    index
        .insert(PublishedDestination {
            key: page.clone(),
            owner_key: owner.clone(),
            kind: DestinationKind::Page,
            url: "https://site.test/base/blogs/game/characters/".into(),
            sections: [("cast".into(), "owned-key-section-cast".into())].into(),
        })
        .unwrap();
    (index, owner, other, page)
}

#[test]
fn this_space_and_explicit_owner_are_checked_without_falling_back_to_a_slug() {
    let (index, owner, other, page) = fixture();
    let target = Destination::Page {
        scope: SpaceSelector::ThisSpace {},
        key: page.clone(),
    };
    assert_eq!(
        index.resolve(&target, Some(&owner), Some("cast")).unwrap(),
        "https://site.test/base/blogs/game/characters/#owned-key-section-cast"
    );
    assert!(index.resolve(&target, Some(&other), None).is_err());
    assert!(index.resolve(&target, None, None).is_err());
    let explicit = Destination::Page {
        scope: SpaceSelector::Space { key: owner },
        key: page,
    };
    assert!(index.resolve(&explicit, Some(&other), None).is_ok());
}

#[test]
fn missing_private_deleted_or_wrong_kind_destinations_fail_closed() {
    let (index, owner, _, page) = fixture();
    assert!(
        index
            .resolve(
                &Destination::Page {
                    scope: SpaceSelector::ThisSpace {},
                    key: ContentKey::new()
                },
                Some(&owner),
                None
            )
            .is_err()
    );
    assert!(
        index
            .resolve(
                &Destination::Post {
                    scope: SpaceSelector::ThisSpace {},
                    key: page.clone()
                },
                Some(&owner),
                None
            )
            .is_err()
    );
    assert!(
        index
            .resolve(
                &Destination::Page {
                    scope: SpaceSelector::ThisSpace {},
                    key: page
                },
                Some(&owner),
                Some("absent")
            )
            .is_err()
    );
}

#[test]
fn current_public_url_and_section_do_not_depend_on_a_private_draft() {
    let (index, owner, _, page) = fixture();
    let target = Destination::Page {
        scope: SpaceSelector::ThisSpace {},
        key: page,
    };
    let draft = NavigationDraft {
        menus: [(
            "header".into(),
            vec![NavigationItem {
                id: "cast".into(),
                label: "<Cast>".into(),
                target,
                section_id: None,
                new_tab: true,
                icon: None,
            }],
        )]
        .into(),
        ..Default::default()
    };
    let menus = index
        .menus(
            &draft,
            &owner,
            "https://site.test/base/blogs/game/characters/",
        )
        .unwrap();
    assert_eq!(
        menus["header"][0].href,
        "https://site.test/base/blogs/game/characters/"
    );
    assert!(menus["header"][0].active);
    assert_eq!(menus["header"][0].label, "<Cast>"); // Templates escape this text.
}

#[test]
fn rich_text_markers_are_parsed_structurally_and_unknown_markers_are_errors() {
    let (index, owner, _, page) = fixture();
    let links = [(
        "cast".into(),
        LinkDestination {
            target: Destination::Page {
                scope: SpaceSelector::ThisSpace {},
                key: page,
            },
            section_id: None,
        },
    )]
    .into();
    let html = "<p><a href='&#35;sakka-link-cast' target='_blank'>Cast &amp; crew</a><a href='#sakka-link-cast'>Again</a><script>alert(1)</script></p>";
    let result = resolve_rich_text(html, &links, &index, Some(&owner)).unwrap();
    assert_eq!(
        result
            .matches("https://site.test/base/blogs/game/characters/")
            .count(),
        2
    );
    assert!(result.contains("Cast &amp; crew"));
    assert!(!result.contains("<script"));
    assert!(result.contains("noopener"));
    assert!(
        resolve_rich_text(
            "<a href='#sakka-link-missing'>Bad</a>",
            &links,
            &index,
            Some(&owner)
        )
        .is_err()
    );
    assert!(resolve_rich_text(html, &links, &index, None).is_err());
}

#[test]
fn links_to_left_out_content_resolve_to_nothing_and_are_recorded() {
    let (mut index, owner, _, page) = fixture();
    let left_out = ContentKey::new();
    let left_out_space = ContentKey::new();
    index.set_left_out(
        [
            (left_out.clone(), "game/news/long".to_string()),
            (left_out_space.clone(), "long-space".to_string()),
        ]
        .into(),
    );
    let post = Destination::Post {
        scope: SpaceSelector::ThisSpace {},
        key: left_out.clone(),
    };
    assert_eq!(
        index.resolve_published(&post, Some(&owner), None).unwrap(),
        None
    );
    let in_left_out_space = Destination::Portal {
        scope: SpaceSelector::Space {
            key: left_out_space,
        },
    };
    assert_eq!(
        index
            .resolve_published(&in_left_out_space, Some(&owner), None)
            .unwrap(),
        None
    );
    let to_page = Destination::Page {
        scope: SpaceSelector::ThisSpace {},
        key: page,
    };
    assert_eq!(
        index
            .resolve_published(&to_page, Some(&owner), None)
            .unwrap(),
        Some("https://site.test/base/blogs/game/characters/".into())
    );
    // A destination that is simply missing still fails.
    let missing = Destination::Post {
        scope: SpaceSelector::ThisSpace {},
        key: ContentKey::new(),
    };
    assert!(
        index
            .resolve_published(&missing, Some(&owner), None)
            .is_err()
    );

    let item = |id: &str, target: Destination| NavigationItem {
        id: id.into(),
        label: id.into(),
        target,
        section_id: None,
        new_tab: false,
        icon: None,
    };
    let draft = NavigationDraft {
        menus: [(
            "header".into(),
            vec![item("cast", to_page), item("launch", post.clone())],
        )]
        .into(),
        ..Default::default()
    };
    let menus = index.menus(&draft, &owner, "").unwrap();
    let ids: Vec<_> = menus["header"].iter().map(|l| l.id.as_str()).collect();
    assert_eq!(ids, ["cast"]);

    let links = [(
        "launch".into(),
        LinkDestination {
            target: post,
            section_id: None,
        },
    )]
    .into();
    let html = resolve_rich_text(
        "<p><a href='#sakka-link-launch'>Launch notes</a></p>",
        &links,
        &index,
        Some(&owner),
    )
    .unwrap();
    assert!(html.contains("Launch notes"), "{html}");
    assert!(!html.contains("href"), "{html}");

    // Clones share the record, as the renderer works on clones of the index.
    let clone = index.clone();
    assert_eq!(clone.unlinked(), ["game/news/long", "long-space"]);
}
