use super::*;

fn post(slug: &str, category: &str, owner: Option<ContentKey>) -> ReferenceAddress {
    ReferenceAddress {
        key: ContentKey::new(),
        kind: ContentKind::Post,
        owner_key: owner,
        category: category.into(),
        slug: slug.into(),
    }
}

#[test]
fn an_exported_reference_to_left_out_content_passes_the_shape_check() {
    let reference = post(&"a".repeat(135), "news", Some(ContentKey::new()));
    assert_eq!(
        reference.validate().unwrap_err().to_string(),
        "Invalid reference slug"
    );
    reference.validate_exported().unwrap();
    post("launch", "my category", Some(ContentKey::new()))
        .validate_exported()
        .unwrap();
}

#[test]
fn an_exported_reference_still_needs_its_shape() {
    let long = "a".repeat(135);
    assert_eq!(
        post("", "news", Some(ContentKey::new()))
            .validate_exported()
            .unwrap_err()
            .to_string(),
        "Invalid reference slug"
    );
    assert_eq!(
        post(&long, "news", None)
            .validate_exported()
            .unwrap_err()
            .to_string(),
        "Invalid reference owner"
    );
    assert_eq!(
        post(&long, "", Some(ContentKey::new()))
            .validate_exported()
            .unwrap_err()
            .to_string(),
        "Invalid reference category"
    );
    let category = ReferenceAddress {
        key: ContentKey::new(),
        kind: ContentKind::Category,
        owner_key: Some(ContentKey::new()),
        category: "news".into(),
        slug: long,
    };
    assert_eq!(
        category.validate_exported().unwrap_err().to_string(),
        "Invalid reference category"
    );
}

#[test]
fn a_link_reaches_left_out_content_through_its_space_or_its_target() {
    let space = ContentKey::new();
    let post = ContentKey::new();
    let other = ContentKey::new();
    let left_out = [
        (space.clone(), "long-space".into()),
        (post.clone(), "game/news/long".into()),
    ]
    .into_iter()
    .collect();
    assert_eq!(
        left_out_target(
            &left_out,
            &Destination::Portal {
                scope: SpaceSelector::ThisSpace {},
            },
            Some(&space),
        ),
        Some("long-space")
    );
    assert_eq!(
        left_out_target(
            &left_out,
            &Destination::Category {
                scope: SpaceSelector::Space { key: space.clone() },
                key: other.clone(),
            },
            None,
        ),
        Some("long-space")
    );
    assert_eq!(
        left_out_target(
            &left_out,
            &Destination::Post {
                scope: SpaceSelector::ThisSpace {},
                key: post,
            },
            Some(&other),
        ),
        Some("game/news/long")
    );
    assert_eq!(
        left_out_target(
            &left_out,
            &Destination::Post {
                scope: SpaceSelector::ThisSpace {},
                key: other.clone(),
            },
            Some(&other),
        ),
        None
    );
    assert_eq!(
        left_out_target(
            &left_out,
            &Destination::Url {
                url: "https://example.com/".into(),
            },
            None,
        ),
        None
    );
}
