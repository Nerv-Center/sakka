use super::*;
use crate::{
    navigation::{NavigationItem, identity::ReferenceAddress},
    space_portal::SpacePortalDraft,
};
use serde_json::{Value, json};

struct Keys {
    private: PrivateSpaces,
    /// A private space and a post in it.
    vault: ContentKey,
    secret: ContentKey,
    /// A public space and a post in it.
    news: ContentKey,
    kept: ContentKey,
}

fn reference(
    kind: ContentKind,
    key: &ContentKey,
    owner: Option<&ContentKey>,
    category: &str,
    slug: &str,
) -> ReferenceAddress {
    ReferenceAddress {
        key: key.clone(),
        kind,
        owner_key: owner.cloned(),
        category: category.into(),
        slug: slug.into(),
    }
}

fn keys() -> Keys {
    let [vault, secret, news, kept] = std::array::from_fn(|_| ContentKey::new());
    Keys {
        private: PrivateSpaces::new(
            ["vault".to_owned()],
            &[
                reference(ContentKind::Post, &secret, Some(&vault), "notes", "secret"),
                reference(ContentKind::Space, &vault, None, "", "vault"),
                reference(ContentKind::Space, &news, None, "", "news"),
                reference(ContentKind::Post, &kept, Some(&news), "notes", "kept"),
            ],
        ),
        vault,
        secret,
        news,
        kept,
    }
}

impl Keys {
    fn hidden(&self) -> Value {
        json!({"kind": "portal", "scope": {"kind": "space", "key": self.vault}})
    }
    fn hidden_post(&self) -> Value {
        json!({"kind": "post", "scope": {"kind": "space", "key": self.vault}, "key": self.secret})
    }
    fn open(&self) -> Value {
        json!({"kind": "post", "scope": {"kind": "this_space"}, "key": self.kept})
    }

    /// The document after its private links were taken, and their labels. The
    /// result is checked the way a restore checks an exported document.
    fn take(&self, sections: Value) -> (Value, Vec<String>) {
        let mut document: PageDocument =
            serde_json::from_value(json!({"version": 3, "sections": sections})).unwrap();
        document.validate("news").unwrap();
        let taken = take_from_document(
            &mut document,
            &self.private,
            Some(&self.news),
            "Portal of news",
        )
        .unwrap();
        SpacePortalDraft {
            document: document.clone(),
        }
        .validate("news")
        .unwrap();
        let text = serde_json::to_string(&document).unwrap();
        for private in [
            self.vault.as_str(),
            self.secret.as_str(),
            "\"vault\"",
            "vault/",
        ] {
            assert!(!text.contains(private), "{text}");
        }
        assert!(taken.iter().all(|link| link.document == "Portal of news"));
        (
            serde_json::to_value(&document).unwrap()["sections"].clone(),
            taken.into_iter().map(|link| link.label).collect(),
        )
    }
}

#[test]
fn a_menu_loses_only_the_items_into_private_content() {
    let keys = keys();
    let item = |label: &str, target: Value| -> NavigationItem {
        serde_json::from_value(
            json!({"id": label.to_lowercase().replace(' ', "-"), "label": label, "target": target}),
        )
        .unwrap()
    };
    let mut draft = NavigationDraft {
        menus: [
            ("footer".into(), vec![item("Old notes", keys.hidden_post())]),
            (
                "header".into(),
                vec![
                    item("Kept", keys.open()),
                    item("Vault", keys.hidden()),
                    item("Docs", json!({"kind": "url", "url": "https://docs.test/"})),
                ],
            ),
        ]
        .into(),
        ..Default::default()
    };
    let taken = take_from_menus(&mut draft, &keys.private, "news", &keys.news);
    let named = |document: &str, label: &str| PrivateSpaceLink {
        document: document.into(),
        label: label.into(),
    };
    assert_eq!(
        taken,
        [
            named("footer menu of news", "Old notes"),
            named("header menu of news", "Vault")
        ]
    );
    assert!(draft.menus["footer"].is_empty());
    let labels: Vec<_> = draft.menus["header"].iter().map(|i| &i.label).collect();
    assert_eq!(labels, ["Kept", "Docs"]);
    draft.validate().unwrap();
}

#[test]
fn buttons_go_and_images_and_slides_stay_without_their_link() {
    let keys = keys();
    let (sections, labels) = keys.take(json!([
        {"id": "hero", "name": "Top", "type": "hero", "title": "News",
         "cta_text": "Enter", "cta_target": keys.hidden(), "cta_section_id": "intro",
         "buttons": [
            {"label": "Hidden button", "target": keys.hidden_post()},
            {"label": "Open button", "target": keys.open()},
            {"label": "Web", "url": "https://docs.test/"},
         ]},
        {"id": "photos", "name": "Photos", "type": "gallery", "images": [
            {"src": "/media/a.webp", "caption": "Harbour", "target": keys.hidden()},
            {"src": "/media/b.webp", "alt": "Bridge", "target": keys.open()},
            {"src": "/media/c.webp", "target": keys.hidden()},
        ]},
        {"id": "slides", "name": "Slides", "type": "carousel", "slides": [
            {"id": "one", "title": "First", "label": "Continue", "target": keys.hidden()},
            {"id": "two", "title": "Second", "label": "More", "target": keys.open()},
        ]},
    ]));
    assert_eq!(
        labels,
        ["Enter", "Hidden button", "Harbour", "Photos", "Continue"]
    );
    let hero = &sections[0];
    assert_eq!(hero["title"], "News");
    assert_eq!(hero["cta_text"], "");
    assert!(hero.get("cta_target").is_none() && hero.get("cta_section_id").is_none());
    let buttons: Vec<_> = hero["buttons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| &b["label"])
        .collect();
    assert_eq!(buttons, ["Open button", "Web"]);
    let images = sections[1]["images"].as_array().unwrap();
    assert_eq!(images.len(), 3);
    assert_eq!(images[0]["caption"], "Harbour");
    assert!(images[0].get("target").is_none() && images[1].get("target").is_some());
    let slides = sections[2]["slides"].as_array().unwrap();
    assert_eq!(slides[0]["title"], "First");
    assert_eq!(slides[0]["label"], "");
    assert!(slides[0].get("target").is_none());
    assert_eq!(slides[1]["label"], "More");
}

#[test]
fn text_links_keep_their_text_and_nested_sections_are_covered() {
    let keys = keys();
    let links = json!({
        "hidden": {"target": keys.hidden_post()},
        "open": {"target": keys.open()},
    });
    let body = "<p><a href='&#35;sakka-link-hidden'>Old &amp; <b>dusty</b>\n notes</a>, \
                <a href=\"#sakka-link-open\">a story</a>, \
                <a href=\"#sakka-link-hidden\"><img src=\"/media/a.webp\" alt=\"\"></a></p>";
    let text = json!({"id": "text", "name": "Notes", "type": "text", "body": body, "links": links});
    let slide = json!({"id": "slide", "name": "Slide", "type": "carousel", "links": links,
        "slides": [{"id": "one", "body": "<a href=\"#sakka-link-hidden\">In a slide</a>"}]});
    let (sections, labels) = keys.take(json!([
        {"id": "group", "name": "Group", "type": "group", "sections": [
            {"id": "tabs", "name": "Tabs", "type": "tabs", "tabs": [
                {"id": "tab", "label": "Tab", "sections": [text, slide]}
            ]}
        ]}
    ]));
    assert_eq!(labels, ["Old & dusty notes", "Notes", "In a slide"]);
    let nested = &sections[0]["sections"][0]["tabs"][0]["sections"];
    let body = nested[0]["body"].as_str().unwrap();
    assert!(body.contains("<b>dusty</b>"), "{body}");
    assert!(!body.contains("sakka-link-hidden"), "{body}");
    assert!(body.contains("href=\"#sakka-link-open\""), "{body}");
    assert!(nested[0]["links"].get("hidden").is_none());
    assert!(nested[0]["links"].get("open").is_some());
    assert!(
        nested[1]["slides"][0]["body"]
            .as_str()
            .unwrap()
            .contains("In a slide")
    );
}

/// The list shows nothing on the site because the private space's posts are
/// left out of it. Without the space's slug it must not list other posts.
#[test]
fn lists_of_a_private_spaces_posts_lose_its_addresses_and_stay_empty() {
    let keys = keys();
    let (sections, labels) = keys.take(json!([
        {"id": "whole", "name": "Whole", "type": "posts", "title": "Latest notes",
         "space": "vault", "category": "notes", "tag": "plan", "byline": "Ada",
         "count": 4, "pagination": true},
        {"id": "rest", "name": "Rest", "type": "posts", "space": "vault",
         "count": null, "allocation": "remaining"},
        {"id": "picked", "name": "Picked", "type": "posts", "source": "featured",
         "slugs": ["vault/notes/secret", "news/notes/kept", "vaulted/notes/other"]},
        {"id": "top", "name": "Top", "type": "featured_posts", "source": "picked",
         "slugs": ["news/notes/kept", "vault/notes/secret"]},
    ]));
    assert_eq!(labels, ["Latest notes", "Rest", "Picked", "Top"]);
    for whole in &sections.as_array().unwrap()[..2] {
        assert_eq!(whole["source"], "recent");
        assert_eq!(whole["count"], 0);
        for filter in ["space", "category", "tag", "byline"] {
            assert!(whole[filter].is_null(), "{filter}: {whole}");
        }
    }
    assert_eq!(
        sections[2]["slugs"],
        json!(["news/notes/kept", "vaulted/notes/other"])
    );
    assert_eq!(sections[3]["slugs"], json!(["news/notes/kept"]));
}

/// A list ignores the fields of the sources it does not use, and its editor
/// does not show them, so an author could not act on a report of one.
#[test]
fn unused_addresses_of_a_private_space_go_without_a_report() {
    let keys = keys();
    let (sections, labels) = keys.take(json!([
        {"id": "recent", "name": "Recent", "type": "posts", "space": "news",
         "slugs": ["vault/notes/secret"]},
        {"id": "picked", "name": "Picked", "type": "posts", "source": "featured",
         "space": "vault", "slugs": ["news/notes/kept"]},
        {"id": "top", "name": "Top", "type": "featured_posts",
         "slugs": ["vault/notes/secret"]},
    ]));
    assert!(labels.is_empty(), "{labels:?}");
    assert_eq!(sections[0]["source"], "recent");
    assert_eq!(sections[0]["space"], "news");
    assert_eq!(sections[1]["slugs"], json!(["news/notes/kept"]));
}

#[test]
fn a_document_without_private_links_is_left_as_it_is() {
    let keys = keys();
    // The sanitizer would rewrite this body; only a body with a private link
    // goes through it.
    let sections = json!([{"id": "text", "name": "Text", "type": "text",
        "body": "<p>One<p>Two <a href='#sakka-link-open'>story</a>",
        "links": {"open": {"target": keys.open()}}}]);
    let mut document: PageDocument =
        serde_json::from_value(json!({"version": 3, "sections": sections})).unwrap();
    let before = serde_json::to_value(&document).unwrap();
    let taken = take_from_document(&mut document, &keys.private, Some(&keys.news), "page").unwrap();
    assert!(taken.is_empty());
    assert_eq!(serde_json::to_value(&document).unwrap(), before);
}

#[test]
fn long_labels_are_cut_at_a_character_boundary() {
    assert_eq!(shortened(&"é".repeat(120)), "é".repeat(120));
    assert_eq!(shortened(&"é".repeat(121)), format!("{}…", "é".repeat(120)));
}
