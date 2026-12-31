use super::*;
use serde_json::json;

#[test]
fn inherited_page_cannot_change_owner_or_theme() {
    let mut draft = SpacePageDraft::blank("Characters", "characters");
    draft.validate("lostword").unwrap();
    draft.document.space = Some("other".into());
    assert!(draft.validate("lostword").is_err());
    draft.document.space = None;
    draft.document.theme = Some("other".into());
    assert!(draft.validate("lostword").is_err());
}

#[test]
fn local_page_slug_is_one_safe_segment() {
    for slug in ["", "../news", "a/b", "a\\b", "%2e%2e", "x?y", "x#y"] {
        assert!(
            SpacePageDraft::blank("News", slug)
                .validate("news")
                .is_err(),
            "{slug}"
        );
    }
    let reserved = SpacePageDraft::blank("Printer", "prn").validate("news");
    assert_eq!(reserved.unwrap_err().to_string(), "This name is reserved");
    assert!(SpacePageDraft::blank(" ", "news").validate("game").is_err());
    assert!(
        SpacePageDraft::blank(&"x".repeat(257), "news")
            .validate("game")
            .is_err()
    );
}

#[test]
fn page_sidebar_defaults_to_inheritance_and_rejects_other_settings() {
    let draft: SpacePageDraft =
        serde_json::from_value(json!({"title":"News","slug":"news","document":{"version":2}}))
            .unwrap();
    assert_eq!(draft.sidebar, SpacePageSidebar::Inherit);
    assert!(
        serde_json::from_value::<SpacePageDraft>(
            json!({"title":"News","slug":"news","document":{"version":2},"owner":"other"})
        )
        .is_err()
    );
}
