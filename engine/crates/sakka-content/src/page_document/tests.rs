use super::*;

#[test]
fn version_one_feeds_normalize_without_changing_their_selection_or_layout() {
    let doc: PageDocument = serde_json::from_value(serde_json::json!({
        "version": 1,
        "sections": [{"id":"group","name":"Group","type":"group","sections":[
            {"id":"feed","name":"Posts","type":"posts","layout":"list","count":13,"pagination":true}
        ]}]
    }))
    .unwrap();
    doc.validate("news").unwrap();
    let value = serde_json::to_value(doc).unwrap();
    assert_eq!(value["version"], 2);
    let feed = &value["sections"][0]["sections"][0];
    assert_eq!(feed["count"], 13);
    assert_eq!(feed["allocation"], "independent");
    assert_eq!(
        feed["presentation"],
        serde_json::json!({"kind":"cards","layout":"list"})
    );
    assert!(feed.get("layout").is_none());
}

#[test]
fn version_two_remaining_feeds_distinguish_all_posts_from_bounded_pages() {
    let decode = |allocation: &str, count: serde_json::Value, pagination: bool| {
        serde_json::from_value::<PageDocument>(serde_json::json!({"version":2,"sections":[{
            "id":"feed","name":"Posts","type":"posts","allocation":allocation,
            "count":count,"pagination":pagination,"presentation":{"kind":"section","style":"grid"}
        }]}))
        .unwrap()
    };
    decode("remaining", serde_json::Value::Null, false)
        .validate("news")
        .unwrap();
    assert!(
        decode("remaining", serde_json::Value::Null, true)
            .validate("news")
            .is_err()
    );
    assert!(
        decode("independent", serde_json::Value::Null, false)
            .validate("news")
            .is_err()
    );
    assert!(
        decode("remaining", 0.into(), false)
            .validate("news")
            .is_err()
    );
    decode("remaining", 13.into(), true)
        .validate("news")
        .unwrap();
}

#[test]
fn unknown_document_version_cannot_be_normalized_or_saved() {
    assert!(
        serde_json::from_value::<PageDocument>(serde_json::json!({"version":99,"sections":[]}))
            .is_err()
    );
}

#[test]
fn groups_share_nested_validation_and_limits_with_tabs() {
    use serde_json::json;
    let leaf = json!({"id":"copy","name":"Copy","type":"text"});
    let group = |id: &str, children: Vec<serde_json::Value>| json!({"id":id,"name":"Group","type":"group","sections":children});
    let valid = document(group("frame", vec![group("card", vec![leaf.clone()])]));
    valid.validate("game").unwrap();
    assert_eq!(valid.all_sections().unwrap().len(), 3);
    assert!(
        document(group(
            "frame",
            vec![group("card", vec![group("third", vec![leaf.clone()])])]
        ))
        .validate("game")
        .is_err()
    );
    assert!(
        document(group("frame", vec![leaf.clone(), leaf.clone()]))
            .validate("game")
            .is_err()
    );
    let unsafe_video = json!({"id":"clip","name":"Video","type":"hero","background_video":"https://example.com/clip.mp4"});
    assert!(
        document(group("frame", vec![unsafe_video]))
            .validate("game")
            .is_err()
    );
    let children = (0..64)
        .map(|i| json!({"id":format!("text-{i}"),"name":"Text","type":"text"}))
        .collect();
    assert!(document(group("frame", children)).validate("game").is_err());
    let tabs = json!({"id":"tabs","name":"Tabs","type":"tabs","tabs":[{"id":"one","label":"One","sections":[group("card",vec![leaf])]}]});
    document(tabs).validate("game").unwrap();
    let feed = |id: &str| json!({"id":id,"name":"Posts","type":"posts","pagination":true});
    assert!(
        document(group(
            "frame",
            vec![feed("one"), group("card", vec![feed("two")])]
        ))
        .validate("game")
        .is_err()
    );
}

#[test]
fn hero_video_defaults_and_local_media_validation() {
    let old = document(serde_json::json!({"id":"hero","name":"Hero","type":"hero"}));
    let value = serde_json::to_value(old).unwrap();
    assert_eq!(value["sections"][0]["background_video"], "");
    assert_eq!(value["sections"][0]["video_autoplay"], false);
    for video in ["clip.mp4", "/media/clips/hero.webm"] {
        document(serde_json::json!({"id":"hero","name":"Hero","type":"hero","background_video":video,"video_poster":"poster.webp","video_autoplay":true,"video_loop":true})).validate("game").unwrap();
    }
    for video in [
        "https://youtu.be/abcdefghijk",
        "https://evil.test/clip.mp4",
        "/api/clip.mp4",
        "../clip.mp4",
        "/media/%2e%2e/clip.mp4",
        "//evil.test/clip.mp4",
        "clip.svg",
        "clip.mp4?redirect=https://evil.test",
    ] {
        assert!(document(serde_json::json!({"id":"hero","name":"Hero","type":"hero","background_video":video})).validate("game").is_err(), "{video}");
    }
    assert!(document(serde_json::json!({"id":"hero","name":"Hero","type":"hero","video_poster":"https://evil.test/poster.png"})).validate("game").is_err());
}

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
    let mut doc = PageDocument {
        css: "& + body {color:red}".into(),
        ..PageDocument::default()
    };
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
    let doc = PageDocument {
        theme: Some("../other".into()),
        ..PageDocument::default()
    };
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
    let mut doc = PageDocument {
        version: 99,
        ..PageDocument::default()
    };
    assert!(doc.validate("game").is_err());
    doc.version = 2;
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
            alt_decorative: false,
            caption: String::new(),
            url: String::new(),
            target: None,
            section_id: None,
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
            image: String::new(),
            target: None,
            section_id: None,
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

#[test]
fn editable_media_and_nested_sections_roundtrip() {
    let doc: PageDocument = serde_json::from_value(serde_json::json!({"sections":[
        {"id":"hero","name":"Hero","type":"hero","layers":[{"id":"logo","src":"logo.png","mobile_src":"logo-mobile.png","alt":"Game logo","placement":"foreground"}],"buttons":[{"label":"Download","url":"https://example.org/game","image":"store.png"}]},
        {"id":"carousel","name":"Characters","type":"carousel","slides":[{"id":"reimu","title":"Reimu","image":"reimu.png","mobile_image":"reimu-mobile.png","thumbnail":"reimu-face.png"}],"autoplay":true,"interval":3000},
        {"id":"video","name":"Trailer","type":"video","url":"https://www.youtube.com/watch?v=abcdefghijk","presentation":"overlay","title":"Trailer"},
        {"id":"extra","name":"Extra","type":"tabs","tabs":[{"id":"story","label":"Story","sections":[{"id":"intro","name":"Intro","type":"text","body":"Story"}]}]}
    ]})).unwrap();
    doc.validate("game").unwrap();
    let value = serde_json::to_value(&doc).unwrap();
    assert_eq!(value["sections"][0]["layers"][0]["src"], "logo.png");
    assert_eq!(value["sections"][1]["slides"][0]["title"], "Reimu");
    assert_eq!(
        value["sections"][0]["layers"][0]["mobile_src"],
        "logo-mobile.png"
    );
    assert_eq!(
        value["sections"][1]["slides"][0]["mobile_image"],
        "reimu-mobile.png"
    );
    let copied: PageDocument = serde_json::from_value(value).unwrap();
    copied.validate("game").unwrap();
}

#[test]
fn nested_sections_share_limits_and_ids() {
    let leaf = serde_json::json!({"id":"leaf","name":"Text","type":"text"});
    let tabs = |id: &str, section: serde_json::Value| serde_json::json!({"id":id,"name":"Tabs","type":"tabs","tabs":[{"id":format!("{id}-tab"),"label":"A","sections":[section]}]});
    document(tabs("first", tabs("second", leaf.clone())))
        .validate("game")
        .unwrap();
    assert!(
        document(tabs("first", tabs("second", tabs("third", leaf.clone()))))
            .validate("game")
            .is_err()
    );
    let mut duplicates = document(tabs("first", leaf.clone()));
    duplicates
        .sections
        .push(serde_json::from_value(leaf.clone()).unwrap());
    assert!(duplicates.validate("game").is_err());
    let mut bad_css = leaf.clone();
    bad_css["css"] = " ".repeat(64 * 1024 + 1).into();
    assert!(document(tabs("first", bad_css)).validate("game").is_err());
    let children: Vec<_> = (0..64)
        .map(|i| serde_json::json!({"id":format!("child-{i}"),"name":"Text","type":"text"}))
        .collect();
    let over = serde_json::json!({"id":"tabs","name":"Tabs","type":"tabs","tabs":[{"id":"all","label":"All","sections":children}]});
    assert!(document(over).validate("game").is_err());
}

#[test]
fn video_sources_reject_unsafe_provider_urls() {
    for url in [
        "/static/trailer.mp4",
        "/api/trailer.mp4",
        "/media/../api/trailer.mp4",
        "javascript:alert(1)",
        "//youtube.com/embed/abcdefghijk",
        "https://youtube.com.evil.test/watch?v=abcdefghijk",
        "https://user:secret@youtube.com/watch?v=abcdefghijk",
        "http://youtube.com/watch?v=abcdefghijk",
        "https://youtube.com/watch?v=../bad",
    ] {
        assert!(
            document(serde_json::json!({"id":"video","name":"Video","type":"video","url":url}))
                .validate("game")
                .is_err(),
            "{url}"
        );
    }
    for url in [
        "",
        "trailer.mp4",
        "/media/trailer.webm",
        "https://youtu.be/abcdefghijk",
        "https://www.youtube.com/watch?v=abcdefghijk",
    ] {
        document(serde_json::json!({"id":"video","name":"Video","type":"video","url":url}))
            .validate("game")
            .unwrap();
    }
}

#[test]
fn extended_media_fields_reject_script_urls_and_duplicate_slide_ids() {
    let hero = serde_json::json!({"id":"hero","name":"Hero","type":"hero","layers":[{"id":"layer","src":"javascript:x","placement":"foreground"}]});
    assert!(document(hero).validate("game").is_err());
    let gallery = serde_json::json!({"id":"gallery","name":"Gallery","type":"gallery","images":[{"src":"a.png","url":"javascript:x"}]});
    assert!(document(gallery).validate("game").is_err());
    let slides = serde_json::json!({"id":"slides","name":"Slides","type":"carousel","slides":[{"id":"a"},{"id":"a"}]});
    assert!(document(slides).validate("game").is_err());
}

#[test]
fn mobile_artwork_rejects_unsafe_urls() {
    for section in [
        serde_json::json!({"id":"hero","name":"Hero","type":"hero","layers":[{"id":"layer","src":"safe.png","mobile_src":"javascript:x"}]}),
        serde_json::json!({"id":"slides","name":"Slides","type":"carousel","slides":[{"id":"a","image":"safe.png","mobile_image":"data:text/html,x"}]}),
    ] {
        assert!(document(section).validate("game").is_err());
    }
}

#[test]
fn only_one_nonempty_collection_can_paginate() {
    let post =
        serde_json::json!({"id":"news","name":"News","type":"posts","pagination":true,"count":1});
    document(post.clone()).validate("game").unwrap();
    let mut zero = post.clone();
    zero["count"] = 0.into();
    assert!(document(zero).validate("game").is_err());
    let mut doc = document(post);
    let mut other = doc.sections[0].clone();
    other.id = "other".into();
    doc.sections.push(other);
    assert!(doc.validate("game").is_err());
}

#[test]
fn slide_profile_fields_roundtrip_and_validate_limits() {
    let slide = serde_json::json!({"id":"reimu","heading_image":"name.png","details":[{"label":"Ability","value":"Capable of flight"}]});
    let make = |slide| {
        document(serde_json::json!({"id":"cast","name":"Cast","type":"carousel","slides":[slide]}))
    };
    let doc = make(slide.clone());
    doc.validate("game").unwrap();
    let value = serde_json::to_value(doc).unwrap();
    assert_eq!(
        value["sections"][0]["slides"][0]["details"][0]["value"],
        "Capable of flight"
    );
    assert_eq!(
        value["sections"][0]["slides"][0]["heading_image"],
        "name.png"
    );
    let mut bad = slide.clone();
    bad["heading_image"] = "javascript:x".into();
    assert!(make(bad).validate("game").is_err());
    let mut bad = slide;
    bad["details"] = serde_json::json!(vec![serde_json::json!({"label":"A","value":"B"}); 33]);
    assert!(make(bad).validate("game").is_err());
}

#[test]
fn posts_byline_roundtrips_and_rejects_control_text() {
    let make = |byline| {
        document(serde_json::json!({"id":"blog","name":"Blog","type":"posts","byline":byline}))
    };
    let doc = make("ZUN");
    doc.validate("blog").unwrap();
    assert_eq!(
        serde_json::to_value(doc).unwrap()["sections"][0]["byline"],
        "ZUN"
    );
    assert!(make("ZUN\nOther").validate("blog").is_err());
    assert!(make(&"x".repeat(257)).validate("blog").is_err());
}

#[test]
fn section_bands_accept_em_scroll_distances() {
    for height in ["2em", "1.5em", "3rem", "10000em"] {
        SectionBand {
            sticky_height: height.into(),
            ..Default::default()
        }
        .validate()
        .unwrap();
    }
    for height in ["0em", "em", "2 em", "10001em"] {
        assert_eq!(
            SectionBand {
                sticky_height: height.into(),
                ..Default::default()
            }
            .validate()
            .unwrap_err()
            .to_string(),
            "Invalid section scroll distance"
        );
    }
}

#[test]
fn spaces_count_defaults_to_six_and_null_lists_every_space() {
    let default: PageDocument = serde_json::from_value(serde_json::json!({
        "version": 3,
        "sections": [{"id": "s", "name": "S", "type": "spaces"}]
    }))
    .unwrap();
    match &default.sections[0].props {
        PageSectionProps::Spaces { count, .. } => assert_eq!(*count, Some(6)),
        _ => panic!("expected a spaces section"),
    }

    let null: PageDocument = serde_json::from_value(serde_json::json!({
        "version": 3,
        "sections": [{"id": "s", "name": "S", "type": "spaces", "count": null}]
    }))
    .unwrap();
    match &null.sections[0].props {
        PageSectionProps::Spaces { count, .. } => assert_eq!(*count, None),
        _ => panic!("expected a spaces section"),
    }
    null.validate("page").unwrap();
    assert_eq!(
        serde_json::to_value(&null).unwrap()["sections"][0]["count"],
        serde_json::Value::Null
    );

    let bounded: PageDocument = serde_json::from_value(serde_json::json!({
        "version": 3,
        "sections": [{"id": "s", "name": "S", "type": "spaces", "count": 64}]
    }))
    .unwrap();
    bounded.validate("page").unwrap();
    let oversized: PageDocument = serde_json::from_value(serde_json::json!({
        "version": 3,
        "sections": [{"id": "s", "name": "S", "type": "spaces", "count": 65}]
    }))
    .unwrap();
    assert_eq!(
        oversized.validate("page").unwrap_err().to_string(),
        "Invalid collection count or layout"
    );
}
