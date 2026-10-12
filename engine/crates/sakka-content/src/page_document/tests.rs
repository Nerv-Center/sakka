use super::*;

fn document(section: serde_json::Value) -> PageDocument {
    serde_json::from_value(serde_json::json!({"version":1,"sections":[section]})).unwrap()
}

#[test]
fn rejects_duplicate_target_ids_and_unknown_types() {
    let mut doc = document(serde_json::json!({"id":"intro","name":"Intro","type":"text"}));
    doc.sections.push(doc.sections[0].clone());
    assert!(
        doc.validate("game")
            .unwrap_err()
            .to_string()
            .contains("unique")
    );
    assert!(
        serde_json::from_value::<PageSection>(
            serde_json::json!({"id":"x","name":"X","type":"iframe"})
        )
        .is_err()
    );
}

#[test]
fn rejects_css_escape_even_when_disabled() {
    let mut doc = PageDocument::default();
    doc.css = "& + body {color:red}".into();
    assert!(doc.validate("game").is_err());
    doc.css = "& { color: red }".into();
    assert!(doc.validate("game").is_ok());
}

#[test]
fn rejects_javascript_urls_and_unsafe_names() {
    for url in [
        "javascript:alert(1)",
        "JaVaScRiPt:alert(1)",
        "//evil.example",
        "data:text/html,x",
        "java\nscript:alert(1)",
    ] {
        let doc =
            document(serde_json::json!({"id":"hero","name":"Hero","type":"hero","cta_url":url}));
        assert!(doc.validate("game").is_err(), "{url}");
    }
    let mut doc = PageDocument::default();
    doc.theme = Some("../other".into());
    assert!(doc.validate("game").is_err());
}

#[test]
fn accepts_empty_media_and_bounded_repeated_sections() {
    let doc = document(serde_json::json!({"id":"hero-1","name":"Hero","type":"hero"}));
    doc.validate("game").unwrap();
    let mut oversized = doc.clone();
    oversized.sections = (0..65)
        .map(|i| {
            let mut s = doc.sections[0].clone();
            s.id = format!("s{i}");
            s
        })
        .collect();
    assert!(oversized.validate("game").is_err());
}

#[test]
fn snippet_placement_defaults_to_site() {
    let snippet: ManagedSnippet = serde_json::from_value(serde_json::json!({"id":"a","name":"A","type":"js","code":"","enabled":true,"sort_order":0})).unwrap();
    assert_eq!(snippet.placement, SnippetPlacement::Site);
}

#[test]
fn enforces_version_document_css_and_authored_list_limits() {
    let mut doc = PageDocument::default();
    doc.version = 2;
    assert!(doc.validate("game").is_err());
    doc.version = 1;
    doc.css = " ".repeat(64 * 1024 + 1);
    assert!(
        doc.validate("game")
            .unwrap_err()
            .to_string()
            .contains("64 KiB")
    );
    let mut gallery = document(
        serde_json::json!({"id":"gallery","name":"Gallery","type":"gallery","images":vec![serde_json::json!({"src":""});32]}),
    );
    gallery.validate("game").unwrap();
    if let PageSectionProps::Gallery { images, .. } = &mut gallery.sections[0].props {
        images.push(GalleryImage {
            src: String::new(),
            alt: String::new(),
            caption: String::new(),
        });
    }
    assert!(gallery.validate("game").is_err());
    let mut buttons = document(
        serde_json::json!({"id":"buttons","name":"Buttons","type":"buttons","items":vec![serde_json::json!({"label":"","url":""});32]}),
    );
    buttons.validate("game").unwrap();
    if let PageSectionProps::Buttons { items, .. } = &mut buttons.sections[0].props {
        items.push(PageButton {
            label: String::new(),
            url: String::new(),
        });
    }
    assert!(buttons.validate("game").is_err());
    let oversized = document(
        serde_json::json!({"id":"text","name":"Text","type":"text","body":"x".repeat(1024*1024)}),
    );
    assert!(
        oversized
            .validate("game")
            .unwrap_err()
            .to_string()
            .contains("1 MiB")
    );
}
