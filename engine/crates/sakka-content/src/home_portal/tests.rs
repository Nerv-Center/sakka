use super::*;
use serde_json::{Value, json};

fn convert(sections: Value) -> (Value, Vec<String>) {
    let (document, log) = legacy_home_document(sections.as_array().unwrap());
    HomePortalDraft {
        document: document.clone(),
    }
    .validate()
    .unwrap();
    (serde_json::to_value(document).unwrap(), log)
}

fn draft(document: Value) -> HomePortalDraft {
    HomePortalDraft {
        document: serde_json::from_value(document).unwrap(),
    }
}

fn default_band() -> Value {
    json!({
        "full_bleed": false,
        "background_color": "",
        "background_image": "",
        "sticky": false,
        "sticky_height": ""
    })
}

fn empty_document() -> Value {
    json!({
        "version": 3,
        "theme": null,
        "space": null,
        "css": "",
        "css_enabled": false,
        "script": null,
        "script_enabled": false,
        "sections": []
    })
}

fn section_base(id: &str, name: &str, band: Value, props: Value) -> Value {
    let mut section = json!({
        "id": id,
        "name": name,
        "style": "",
        "band": band,
        "reveal": "none",
        "css": "",
        "css_enabled": false,
        "script": null,
        "script_enabled": false
    });
    for (key, value) in props.as_object().unwrap() {
        section[key] = value.clone();
    }
    section
}

#[test]
fn the_default_document_is_a_valid_draft() {
    draft(json!({"version": 3, "sections": []}))
        .validate()
        .unwrap();
}

#[test]
fn a_draft_rejects_a_theme() {
    let error = draft(json!({
        "version": 3,
        "theme": "vanilla-base",
        "sections": []
    }))
    .validate()
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "The home Portal cannot set a theme or a space"
    );
}

#[test]
fn a_draft_rejects_a_space() {
    let error = draft(json!({
        "version": 3,
        "space": "anime",
        "sections": []
    }))
    .validate()
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "The home Portal cannot set a theme or a space"
    );
}

#[test]
fn a_draft_rejects_pagination_in_a_nested_posts_section() {
    let error = draft(json!({
        "version": 3,
        "sections": [{
            "id": "g",
            "name": "G",
            "type": "group",
            "sections": [{
                "id": "p",
                "name": "P",
                "type": "posts",
                "count": 6,
                "pagination": true
            }]
        }]
    }))
    .validate()
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "Posts sections on the home Portal cannot paginate"
    );
}

#[test]
fn a_draft_runs_document_validation_first() {
    let error = draft(json!({
        "version": 3,
        "theme": "vanilla-base",
        "sections": [{"id": "bad id", "name": "X", "type": "text"}]
    }))
    .validate()
    .unwrap_err();
    assert_eq!(error.to_string(), "Section IDs must be valid and unique");
}

#[test]
fn a_draft_rejects_unknown_fields() {
    assert!(
        serde_json::from_value::<HomePortalDraft>(json!({
            "document": {"version": 3},
            "extra": 1
        }))
        .is_err()
    );
}

#[test]
fn an_empty_list_converts_to_an_empty_document() {
    let (document, log) = convert(json!([]));
    assert_eq!(document, empty_document());
    assert!(log.is_empty());
}

#[test]
fn the_default_spaces_section_lists_every_space() {
    let (document, log) = convert(json!([{"type": "spaces"}]));
    assert_eq!(
        document,
        json!({
            "version": 3,
            "theme": null,
            "space": null,
            "css": "",
            "css_enabled": false,
            "script": null,
            "script_enabled": false,
            "sections": [section_base(
                "section-1",
                "Spaces",
                default_band(),
                json!({
                    "type": "spaces",
                    "title": "",
                    "count": null,
                    "layout": "cards",
                    "card_style": "standard"
                })
            )]
        })
    );
    assert!(log.is_empty());
}

#[test]
fn ids_number_kept_sections_and_names_come_from_the_catalog() {
    let (document, log) = convert(json!([
        {"type": "hero"},
        {"type": "posts"},
        5,
        {"nope": 1},
        {"type": "recent_posts"},
        {"type": "featured_posts"},
        {"type": "spaces"},
        {"type": "text"},
        {"type": "banner"}
    ]));
    let sections = document["sections"].as_array().unwrap();
    assert_eq!(
        sections
            .iter()
            .map(|section| section["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        (1..=6).map(|n| format!("section-{n}")).collect::<Vec<_>>()
    );
    assert_eq!(
        sections
            .iter()
            .map(|section| section["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "Featured posts",
            "Posts",
            "Posts",
            "Posts",
            "Spaces",
            "Text"
        ]
    );
    assert_eq!(
        sections
            .iter()
            .map(|section| section["type"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "featured_posts",
            "posts",
            "posts",
            "posts",
            "spaces",
            "text"
        ]
    );
    assert_eq!(
        log,
        [
            "Home section 3: dropped, it has no section type",
            "Home section 4: dropped, it has no section type",
            "Home section 9: dropped unknown type \"banner\""
        ]
    );
}

#[test]
fn a_hero_without_a_source_keeps_the_home_default() {
    let (document, log) = convert(json!([{"type": "hero"}]));
    assert_eq!(
        document["sections"][0],
        section_base(
            "section-1",
            "Featured posts",
            default_band(),
            json!({
                "type": "featured_posts",
                "source": "spaces",
                "limit": 5,
                "slugs": [],
                "hero_style": "",
                "decorator": "",
                "top_bar": false,
                "sidebar_bg": "transparent",
                "hero_image": "",
                "mascot_size": "lg",
                "mascot_layer": "behind",
                "mascot_anchor": "bottom-right",
                "mascot_flip": false
            })
        )
    );
    assert!(log.is_empty());
}

#[test]
fn a_hero_keeps_every_valid_field() {
    let (document, log) = convert(json!([{
        "type": "hero",
        "hero_style": "focus",
        "decorator": "rune",
        "source": "recent",
        "limit": 12,
        "top_bar": true,
        "sidebar_bg": "solid",
        "hero_image": "/media/a.png",
        "mascot_size": "xl",
        "mascot_layer": "front",
        "mascot_anchor": "bottom-left",
        "mascot_flip": true
    }]));
    assert_eq!(
        document["sections"][0],
        section_base(
            "section-1",
            "Featured posts",
            default_band(),
            json!({
                "type": "featured_posts",
                "source": "recent",
                "limit": 12,
                "slugs": [],
                "hero_style": "focus",
                "decorator": "rune",
                "top_bar": true,
                "sidebar_bg": "solid",
                "hero_image": "/media/a.png",
                "mascot_size": "xl",
                "mascot_layer": "front",
                "mascot_anchor": "bottom-left",
                "mascot_flip": true
            })
        )
    );
    assert!(log.is_empty());
}

#[test]
fn a_hero_drops_invalid_values_and_logs_them_in_key_order() {
    let (document, log) = convert(json!([{
        "type": "hero",
        "mascot_flip": "yes",
        "limit": 0,
        "source": "picked",
        "hero_style": "bad style",
        "sidebar_bg": "glass",
        "hero_image": "javascript:alert(1)",
        "slugs": ["a/b/c"],
        "bg_color": "ffffff"
    }]));
    assert_eq!(document["sections"][0]["source"], "spaces");
    assert_eq!(document["sections"][0]["limit"], 5);
    assert_eq!(document["sections"][0]["hero_style"], "");
    assert_eq!(document["sections"][0]["sidebar_bg"], "transparent");
    assert_eq!(document["sections"][0]["hero_image"], "");
    assert_eq!(document["sections"][0]["mascot_flip"], false);
    assert_eq!(document["sections"][0]["band"]["background_color"], "");
    assert_eq!(
        log,
        [
            "Home section 1 (hero): dropped bg_color = \"ffffff\"",
            "Home section 1 (hero): dropped hero_style = \"bad style\"",
            "Home section 1 (hero): dropped source = \"picked\"",
            "Home section 1 (hero): dropped limit = 0",
            "Home section 1 (hero): dropped sidebar_bg = \"glass\"",
            "Home section 1 (hero): dropped hero_image = \"javascript:alert(1)\"",
            "Home section 1 (hero): dropped mascot_flip = \"yes\"",
            "Home section 1 (hero): dropped slugs = [\"a/b/c\"]"
        ]
    );
}

#[test]
fn posts_sections_become_independent_card_lists() {
    let (document, log) = convert(json!([{
        "type": "posts",
        "title": "Latest",
        "layout": "magazine",
        "count": 9,
        "space": "anime"
    }]));
    assert_eq!(
        document["sections"][0],
        section_base(
            "section-1",
            "Posts",
            default_band(),
            json!({
                "type": "posts",
                "title": "Latest",
                "source": "recent",
                "count": 9,
                "pagination": false,
                "space": "anime",
                "slugs": [],
                "allocation": "independent",
                "presentation": {"kind": "cards", "layout": "magazine"}
            })
        )
    );
    assert!(document["sections"][0].get("category").is_none());
    assert!(document["sections"][0].get("tag").is_none());
    assert!(document["sections"][0].get("byline").is_none());
    assert!(log.is_empty());
}

#[test]
fn legacy_post_types_map_to_a_source() {
    let (document, log) = convert(json!([
        {"type": "recent_posts", "source": "featured"},
        {"type": "featured_posts", "slugs": ["anime/dragonball/ep-001"]},
        {"type": "posts", "source": "featured"},
        {"type": "posts", "source": "other"}
    ]));
    let sections = document["sections"].as_array().unwrap();
    assert_eq!(sections[0]["source"], "recent");
    assert_eq!(sections[1]["source"], "featured");
    assert_eq!(sections[2]["source"], "featured");
    assert_eq!(sections[3]["source"], "recent");
    assert_eq!(sections[0]["count"], 6);
    assert_eq!(sections[1]["count"], 64);
    assert_eq!(sections[2]["count"], 64);
    assert_eq!(sections[3]["count"], 6);
    assert_eq!(sections[1]["slugs"], json!(["anime/dragonball/ep-001"]));
    assert_eq!(
        log,
        [
            "Home section 1 (recent_posts): dropped source = \"featured\"",
            "Home section 4 (posts): dropped source = \"other\""
        ]
    );
}

#[test]
fn a_recent_count_above_100_is_lowered() {
    let (document, log) = convert(json!([
        {"type": "posts", "count": 500},
        {"type": "posts", "count": "7"},
        {"type": "posts", "count": 0}
    ]));
    let sections = document["sections"].as_array().unwrap();
    assert_eq!(sections[0]["count"], 100);
    assert_eq!(sections[1]["count"], 6);
    assert_eq!(sections[2]["count"], 0);
    assert_eq!(
        log,
        [
            "Home section 1 (posts): count 500 lowered to 100",
            "Home section 2 (posts): dropped count = \"7\""
        ]
    );
}

#[test]
fn a_featured_list_shows_every_kept_slug() {
    let (document, log) = convert(json!([{
        "type": "posts",
        "source": "featured",
        "count": 3,
        "slugs": ["a/b/c1", "a/b/c2", "a/b/c3", "a/b/c4", "a/b/c5"]
    }]));
    assert_eq!(document["sections"][0]["count"], 64);
    assert_eq!(
        document["sections"][0]["slugs"],
        json!(["a/b/c1", "a/b/c2", "a/b/c3", "a/b/c4", "a/b/c5"])
    );
    assert_eq!(log, ["Home section 1 (posts): dropped count = 3"]);
}

#[test]
fn post_slugs_keep_the_first_64_valid_paths() {
    let mut slugs = vec![json!("anime/dragonball/p0"), json!("bad path"), json!(7)];
    for n in 1..=65 {
        slugs.push(json!(format!("anime/dragonball/p{n}")));
    }
    let (document, log) = convert(json!([{"type": "featured_posts", "slugs": slugs}]));
    let kept = document["sections"][0]["slugs"].as_array().unwrap();
    assert_eq!(kept.len(), 64);
    assert_eq!(kept[0], "anime/dragonball/p0");
    assert_eq!(kept[63], "anime/dragonball/p63");
    assert_eq!(
        log,
        [
            "Home section 1 (featured_posts): dropped slugs[1] = \"bad path\"",
            "Home section 1 (featured_posts): dropped slugs[2] = 7",
            "Home section 1 (featured_posts): kept the first 64 slugs and dropped 2"
        ]
    );

    let (document, log) = convert(json!([{"type": "featured_posts", "slugs": "x"}]));
    assert_eq!(document["sections"][0]["slugs"], json!([]));
    assert_eq!(
        log,
        ["Home section 1 (featured_posts): dropped slugs = \"x\""]
    );
}

#[test]
fn a_space_filter_must_be_a_space_slug() {
    let (document, log) = convert(json!([
        {"type": "posts", "space": "anime"},
        {"type": "posts", "space": ""},
        {"type": "posts", "space": "Bad Space!"},
        {"type": "posts", "space": 5}
    ]));
    let sections = document["sections"].as_array().unwrap();
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[0]["id"], "section-1");
    assert_eq!(sections[0]["space"], "anime");
    assert_eq!(sections[1]["id"], "section-2");
    assert_eq!(sections[1]["space"], Value::Null);
    assert_eq!(
        log,
        [
            "Home section 2: dropped, its space filter \"\" matches no space",
            "Home section 3: dropped, its space filter \"Bad Space!\" matches no space",
            "Home section 4 (posts): dropped space = 5"
        ]
    );
}

#[test]
fn posts_layouts_outside_the_five_presets_become_cards() {
    let (document, log) = convert(json!([
        {"type": "posts", "layout": "cards"},
        {"type": "posts", "layout": "magazine"},
        {"type": "posts", "layout": "masonry"},
        {"type": "posts", "layout": "list"},
        {"type": "posts", "layout": "broadsheet"},
        {"type": "posts", "layout": "grid"}
    ]));
    let sections = document["sections"].as_array().unwrap();
    assert_eq!(
        sections
            .iter()
            .map(|section| section["presentation"]["layout"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "cards",
            "magazine",
            "masonry",
            "list",
            "broadsheet",
            "cards"
        ]
    );
    assert_eq!(log, ["Home section 6 (posts): dropped layout = \"grid\""]);
}

#[test]
fn spaces_sections_drop_count_and_title() {
    let (document, log) = convert(json!([{
        "type": "spaces",
        "count": 6,
        "title": "Spaces",
        "layout": "list",
        "card_style": "gallery"
    }]));
    assert_eq!(document["sections"][0]["count"], Value::Null);
    assert_eq!(document["sections"][0]["title"], "");
    assert_eq!(document["sections"][0]["layout"], "list");
    assert_eq!(document["sections"][0]["card_style"], "gallery");
    assert_eq!(
        log,
        [
            "Home section 1 (spaces): dropped count = 6",
            "Home section 1 (spaces): dropped title = \"Spaces\""
        ]
    );
}

#[test]
fn spaces_card_styles_must_be_identifiers() {
    let (document, log) = convert(json!([
        {"type": "spaces", "card_style": ""},
        {"type": "spaces"},
        {"type": "spaces", "card_style": "bad style"}
    ]));
    assert_eq!(document["sections"][0]["card_style"], "standard");
    assert_eq!(document["sections"][1]["card_style"], "standard");
    assert_eq!(document["sections"][2]["card_style"], "standard");
    assert_eq!(
        log,
        ["Home section 3 (spaces): dropped card_style = \"bad style\""]
    );
}

#[test]
fn text_bodies_are_html_escaped() {
    let (document, log) = convert(json!([
        {"type": "text", "title": "About", "body": "<b>Hi</b> & \"you\" it's"},
        {"type": "text", "body": 5}
    ]));
    assert_eq!(document["sections"][0]["title"], "About");
    assert_eq!(
        document["sections"][0]["body"],
        "&lt;b&gt;Hi&lt;/b&gt; &amp; &quot;you&quot; it&#x27;s"
    );
    assert_eq!(document["sections"][1]["body"], "");
    assert_eq!(log, ["Home section 2 (text): dropped body = 5"]);
}

#[test]
fn band_fields_move_to_the_section_band() {
    let (document, log) = convert(json!([
        {
            "type": "spaces",
            "bg_color": "#112233",
            "full_bleed": true,
            "sticky": true,
            "sticky_height": "150vh",
            "bg_image": "/media/bg.png"
        },
        {"type": "spaces", "bg_image": ""}
    ]));
    assert_eq!(
        document["sections"][0]["band"],
        json!({
            "full_bleed": true,
            "background_color": "#112233",
            "background_image": "",
            "sticky": true,
            "sticky_height": "150vh"
        })
    );
    assert_eq!(
        log,
        ["Home section 1 (spaces): dropped bg_image = \"/media/bg.png\""]
    );
}

#[test]
fn colours_without_a_hash_are_dropped() {
    let values = [
        json!("ffffff"),
        json!("deadbeef"),
        json!("112233"),
        json!("#12345"),
        json!("#ggg"),
        json!(5),
        json!("red"),
        json!("orange"),
        json!("#fff"),
        json!("#ffffffff"),
        json!(""),
    ];
    let (document, log) = convert(json!(
        values
            .into_iter()
            .map(|bg_color| json!({"type": "spaces", "bg_color": bg_color}))
            .collect::<Vec<_>>()
    ));
    for index in 0..6 {
        assert_eq!(document["sections"][index]["band"]["background_color"], "");
    }
    assert_eq!(document["sections"][6]["band"]["background_color"], "red");
    assert_eq!(
        document["sections"][7]["band"]["background_color"],
        "orange"
    );
    assert_eq!(document["sections"][8]["band"]["background_color"], "#fff");
    assert_eq!(
        document["sections"][9]["band"]["background_color"],
        "#ffffffff"
    );
    assert_eq!(document["sections"][10]["band"]["background_color"], "");
    assert_eq!(
        log,
        [
            "Home section 1 (spaces): dropped bg_color = \"ffffff\"",
            "Home section 2 (spaces): dropped bg_color = \"deadbeef\"",
            "Home section 3 (spaces): dropped bg_color = \"112233\"",
            "Home section 4 (spaces): dropped bg_color = \"#12345\"",
            "Home section 5 (spaces): dropped bg_color = \"#ggg\"",
            "Home section 6 (spaces): dropped bg_color = 5"
        ]
    );
}

#[test]
fn sticky_heights_accept_em_and_drop_invalid_values() {
    let (document, log) = convert(json!([
        {"type": "spaces", "sticky_height": "3em"},
        {"type": "spaces", "sticky_height": "1.5rem"},
        {"type": "spaces", "sticky_height": "200vh"},
        {"type": "spaces", "sticky_height": ""},
        {"type": "spaces", "sticky_height": "0vh"},
        {"type": "spaces", "sticky_height": "10pt"},
        {"type": "spaces", "sticky_height": "abc"},
        {"type": "spaces", "full_bleed": "true"}
    ]));
    let sections = document["sections"].as_array().unwrap();
    assert_eq!(sections[0]["band"]["sticky_height"], "3em");
    assert_eq!(sections[1]["band"]["sticky_height"], "1.5rem");
    assert_eq!(sections[2]["band"]["sticky_height"], "200vh");
    assert_eq!(sections[3]["band"]["sticky_height"], "");
    assert_eq!(sections[4]["band"]["sticky_height"], "");
    assert_eq!(sections[5]["band"]["sticky_height"], "");
    assert_eq!(sections[6]["band"]["sticky_height"], "");
    assert_eq!(sections[7]["band"]["full_bleed"], false);
    assert_eq!(
        log,
        [
            "Home section 5 (spaces): dropped sticky_height = \"0vh\"",
            "Home section 6 (spaces): dropped sticky_height = \"10pt\"",
            "Home section 7 (spaces): dropped sticky_height = \"abc\"",
            "Home section 8 (spaces): dropped full_bleed = \"true\""
        ]
    );
}

#[test]
fn unknown_keys_are_dropped_in_name_order() {
    let (document, log) = convert(json!([{
        "type": "text",
        "zeta": 1,
        "alpha": true,
        "body": "x"
    }]));
    assert_eq!(document["sections"][0]["body"], "x");
    assert_eq!(
        log,
        [
            "Home section 1 (text): dropped alpha = true",
            "Home section 1 (text): dropped zeta = 1"
        ]
    );
}

#[test]
fn only_the_first_64_sections_are_kept() {
    let input = (0..66).map(|_| json!({"type": "text"})).collect::<Vec<_>>();
    let (document, log) = convert(json!(input));
    let sections = document["sections"].as_array().unwrap();
    assert_eq!(sections.len(), 64);
    assert_eq!(sections[0]["id"], "section-1");
    assert_eq!(sections[63]["id"], "section-64");
    assert_eq!(
        log,
        [
            "Home section 65: dropped, the home holds at most 64 sections",
            "Home section 66: dropped, the home holds at most 64 sections"
        ]
    );
}

#[test]
fn an_oversized_document_falls_back_to_the_default_spaces_section() {
    let body = "<".repeat(20_000);
    let (document, log) = convert(json!(
        (0..64)
            .map(|_| json!({"type": "text", "body": body}))
            .collect::<Vec<_>>()
    ));
    let (default, _) = convert(json!([{"type": "spaces"}]));
    assert_eq!(document, default);
    assert_eq!(
        log,
        [
            "Home sections could not be converted (Page document exceeds 1 MiB); using the default spaces section"
        ]
    );
}
