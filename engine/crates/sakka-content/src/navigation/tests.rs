use super::*;
use serde_json::{Value, json};

fn key() -> ContentKey {
    ContentKey::try_from("550e8400-e29b-41d4-a716-446655440000".to_owned()).unwrap()
}
fn item(id: &str) -> NavigationItem {
    NavigationItem {
        id: id.into(),
        label: "Characters".into(),
        target: Destination::Page {
            scope: SpaceSelector::ThisSpace {},
            key: key(),
        },
        section_id: None,
        new_tab: false,
        icon: None,
    }
}
fn slots() -> Vec<MenuSlot> {
    vec![MenuSlot {
        id: "header".into(),
        label: "Header".into(),
    }]
}

#[test]
fn object_map_keys_cannot_shadow_client_prototypes() {
    for id in ["__proto__", "constructor", "prototype"] {
        let mut draft = NavigationDraft::default();
        draft.menus.insert(id.into(), vec![item("link")]);
        assert!(draft.validate().is_err(), "{id}");
        assert!(
            validate_menu_slots(&[MenuSlot {
                id: id.into(),
                label: "Menu".into()
            }])
            .is_err(),
            "{id}"
        );
        let mut page = crate::page_document::PageDocument::default();
        let section = serde_json::from_value(json!({"id":"body","name":"Body","type":"text","body":"Text","links":{id:{"target":{"kind":"portal","scope":{"kind":"this_space"}}}}})).unwrap();
        page.sections.push(section);
        assert!(page.validate("page").is_err(), "{id}");
    }
}

#[test]
fn identity_rejects_paths_and_normalizes_uuid() {
    for bad in ["characters", "../secret", "", "550e8400"] {
        assert!(serde_json::from_value::<ContentKey>(json!(bad)).is_err());
    }
    let parsed: ContentKey =
        serde_json::from_value(json!("550E8400-E29B-41D4-A716-446655440000")).unwrap();
    assert_eq!(
        serde_json::to_value(parsed).unwrap(),
        json!("550e8400-e29b-41d4-a716-446655440000")
    );
}

#[test]
fn unknown_target_fields_and_types_are_not_silently_dropped() {
    for value in [
        json!({"kind":"execute","url":"javascript:alert(1)"}),
        json!({"kind":"portal","scope":{"kind":"this_space"},"owner":"other"}),
        json!({"kind":"portal","scope":{"kind":"this_space","key":"secret"}}),
    ] {
        assert!(
            serde_json::from_value::<Destination>(value.clone()).is_err(),
            "{value}"
        );
    }
}

#[test]
fn menus_bound_slots_items_and_duplicate_ids() {
    let mut draft = NavigationDraft::default();
    draft.menus.insert("header".into(), vec![item("one")]);
    draft.validate().unwrap();
    draft.validate_slots(&slots()).unwrap();
    draft.menus.get_mut("header").unwrap().push(item("one"));
    assert!(draft.validate().is_err());
    draft.menus.insert(
        "header".into(),
        (0..101).map(|i| item(&format!("item-{i}"))).collect(),
    );
    assert!(draft.validate().is_err());
    draft.menus = (0..13).map(|i| (format!("slot-{i}"), vec![])).collect();
    assert!(draft.validate().is_err());
}

#[test]
fn removed_slot_is_retained_for_editing_but_blocks_publication() {
    let mut draft = NavigationDraft::default();
    draft
        .menus
        .insert("languages".into(), vec![item("japanese")]);
    draft.validate().unwrap();
    assert!(draft.validate_slots(&slots()).is_err());
    assert_eq!(draft.menus["languages"][0].label, "Characters");
}

#[test]
fn destination_urls_and_section_ids_are_safe() {
    let mut link = item("one");
    for bad in [
        "javascript:alert(1)",
        "//evil.test",
        "https://user:pass@example.com",
        "https:\\evil.test",
        "https://example.com/\n",
        "data:text/html,hi",
        "%6aavascript:alert(1)",
    ] {
        link.target = Destination::Url { url: bad.into() };
        assert!(link.validate().is_err(), "{bad}");
    }
    for good in ["https://example.com/path?x=1", "mailto:hello@example.com"] {
        link.target = Destination::Url { url: good.into() };
        link.validate().unwrap();
    }
    link.section_id = Some("section".into());
    assert!(link.validate().is_err());
    link.target = Destination::Page {
        scope: SpaceSelector::ThisSpace {},
        key: key(),
    };
    link.validate().unwrap();
    link.section_id = Some("foo\" onclick=\"bad".into());
    assert!(link.validate().is_err());
}

#[test]
fn manifest_slots_have_standard_fallback_and_validate_names() {
    let manifest: crate::render::manifest::ThemeManifest = toml::from_str("").unwrap();
    assert_eq!(
        manifest
            .menu_slots()
            .unwrap()
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["header", "footer"]
    );
    let manifest: crate::render::manifest::ThemeManifest =
        toml::from_str("[[navigation_slots]]\nid='languages'\nlabel='Languages'").unwrap();
    assert_eq!(manifest.menu_slots().unwrap()[0].id, "languages");
    let manifest: crate::render::manifest::ThemeManifest =
        toml::from_str("[[navigation_slots]]\nid='../bad'\nlabel='Bad'").unwrap();
    assert!(manifest.menu_slots().is_err());
}

#[test]
fn legacy_and_typed_section_links_round_trip_without_disappearing() {
    for (version, button) in [
        (2, json!({"label":"News","url":"/news/"})),
        (
            3,
            json!({"label":"News","url":"","target":{"kind":"page","scope":{"kind":"this_space"},"key":key()},"section_id":"intro"}),
        ),
    ] {
        let input = json!({"version":version,"sections":[{"id":"links","name":"Links","type":"buttons","items":[button.clone()]}]});
        let doc: crate::page_document::PageDocument = serde_json::from_value(input).unwrap();
        doc.validate("game").unwrap();
        let encoded = serde_json::to_value(doc).unwrap();
        for (name, value) in button.as_object().unwrap() {
            assert_eq!(&encoded["sections"][0]["items"][0][name], value);
        }
    }
}

#[test]
fn typed_section_link_cannot_disagree_with_legacy_url() {
    let input: Value = json!({"version":3,"sections":[{"id":"links","name":"Links","type":"buttons","items":[{"label":"News","url":"/wrong/","target":{"kind":"portal","scope":{"kind":"this_space"}}}]}]});
    let doc: crate::page_document::PageDocument = serde_json::from_value(input).unwrap();
    assert!(doc.validate("game").is_err());
}

#[test]
fn portable_links_cannot_masquerade_as_an_older_document() {
    let doc: crate::page_document::PageDocument = serde_json::from_value(json!({"version":2,"sections":[{"id":"links","name":"Links","type":"buttons","items":[{"label":"News","url":"","target":{"kind":"portal","scope":{"kind":"this_space"}}}]}]})).unwrap();
    assert!(doc.validate("game").is_err());
}

#[test]
fn strict_theme_loading_rejects_invalid_menu_locations() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("theme.toml"),
        "[[navigation_slots]]\nid='../bad'\nlabel='Bad'",
    )
    .unwrap();
    assert!(crate::render::manifest::ThemeManifest::load(dir.path()).is_err());
}
#[test]
fn section_document_rejects_text_link_without_its_sidecar() {
    let document:crate::page_document::PageDocument=serde_json::from_value(serde_json::json!({"version":3,"sections":[{"id":"copy","name":"Copy","type":"text","body":"<a href='#sakka-link-forged'>Link</a>"}]})).unwrap();
    assert!(document.validate("test").is_err());
}
