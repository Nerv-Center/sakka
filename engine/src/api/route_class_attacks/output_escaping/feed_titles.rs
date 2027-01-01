//! Post titles are written into the RSS feed as XML text. XML 1.0 cannot
//! carry most C0 control characters, raw or as a character reference, so one
//! in a title makes `feed.xml` not well-formed for every feed reader.
//!
//! The test saves and publishes a title holding U+0001 as an author. The built
//! `feed.xml` must list the post and hold no character XML 1.0 forbids.

use super::support::{Actor, CATEGORY, SPACE, Site, create_body};
use crate::api::route_class_attacks::draft;
use axum::http::Method;
use serde_json::json;

const TITLE: &str = "a\u{1}b";
const SLUG: &str = "feed-title";

/// Whether XML 1.0 allows `c` as a character of a document.
fn xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r')
        || ('\u{20}'..='\u{D7FF}').contains(&c)
        || ('\u{E000}'..='\u{FFFD}').contains(&c)
        || c >= '\u{10000}'
}

/// Each character in `text`, raw or written as a character reference, that
/// XML 1.0 forbids, with its byte offset.
fn forbidden_characters(text: &str) -> Vec<String> {
    let mut found: Vec<String> = text
        .char_indices()
        .filter(|(_, c)| !xml_char(*c))
        .map(|(at, c)| format!("U+{:04X} at byte {at}", u32::from(c)))
        .collect();
    let reference = regex::Regex::new(r"&#(?:x([0-9A-Fa-f]+)|([0-9]+));").expect("pattern");
    for captures in reference.captures_iter(text) {
        let value = match (captures.get(1), captures.get(2)) {
            (Some(hex), _) => u32::from_str_radix(hex.as_str(), 16).ok(),
            (_, Some(decimal)) => decimal.as_str().parse::<u32>().ok(),
            _ => None,
        };
        if !value.and_then(char::from_u32).is_some_and(xml_char) {
            found.push(format!(
                "{} at byte {}",
                &captures[0],
                captures.get(0).expect("match").start()
            ));
        }
    }
    found
}

#[test]
fn the_character_check_finds_raw_and_referenced_controls() {
    assert_eq!(
        forbidden_characters("<t>a\tb&#10;&#x41;</t>"),
        Vec::<String>::new()
    );
    assert_eq!(forbidden_characters("a\u{1}b").len(), 1);
    assert_eq!(forbidden_characters("a&#1;b&#x1;").len(), 2);
}

#[tokio::test]
async fn a_post_title_with_a_control_character_leaves_the_feed_well_formed() {
    let site = Site::build().await;
    let mut document = draft("Feed");
    document["metadata"]["title"] = json!(TITLE);
    let created = site
        .call(
            Actor::Author,
            Method::POST,
            &format!("/spaces/{SPACE}/post-documents"),
            Some(create_body(SLUG, &document)),
        )
        .await;
    assert!(
        created.status.is_success(),
        "create: {} {}",
        created.status,
        created.text()
    );
    let created = created.json();
    let id = created["postId"].as_str().expect("post id").to_owned();

    let published = site
        .call(
            Actor::Author,
            Method::POST,
            &format!("/post-documents/{id}/publish"),
            Some(json!({
                "expectedRevision": created["draftRevision"],
                "requestId": uuid::Uuid::new_v4().to_string(),
            })),
        )
        .await;
    assert!(
        published.status.is_success(),
        "publish: {} {}",
        published.status,
        published.text()
    );
    let operation = published.json()["id"]
        .as_str()
        .expect("publication id")
        .to_owned();
    site.wait_until_done(
        Actor::Author,
        &format!("/post-documents/{id}/publications/{operation}"),
    )
    .await;
    site.build_site().await;

    let feed =
        std::fs::read_to_string(site.served_generation().join("feed.xml")).expect("feed.xml");
    assert!(
        feed.contains(&format!("/{SPACE}/{CATEGORY}/{SLUG}")),
        "the published post is in the feed: {feed}"
    );
    assert_eq!(
        forbidden_characters(&feed),
        Vec::<String>::new(),
        "{feed:?}"
    );
}
