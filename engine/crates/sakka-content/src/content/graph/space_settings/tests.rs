use super::*;
use crate::navigation::ContentKey;

fn space(slug: &str) -> ReferenceAddress {
    ReferenceAddress {
        key: ContentKey::new(),
        kind: ContentKind::Space,
        owner_key: None,
        category: String::new(),
        slug: slug.into(),
    }
}

fn rows(spaces: &[(&str, SpaceVisibility)]) -> PreloadedConfig {
    PreloadedConfig {
        post_inputs: None,
        spaces: spaces
            .iter()
            .map(|(slug, visibility)| {
                let mut settings = unconfigured(slug);
                settings.visibility = *visibility;
                ((*slug).to_owned(), settings)
            })
            .collect(),
        categories: HashMap::new(),
        structure_by_theme: HashMap::new(),
        refused_schedules: Default::default(),
    }
}

#[test]
fn a_stored_space_without_a_folder_is_private_when_its_row_says_so() {
    let access = SpaceAccess::new(Some(&rows(&[
        ("vault", SpaceVisibility::Private),
        ("drafts", SpaceVisibility::Unlisted),
        ("news", SpaceVisibility::Public),
    ])));
    let vault = space("vault");
    let private = access.private_spaces(&[vault.clone(), space("drafts"), space("news")]);
    assert_eq!(private.space_key("vault"), Some(&vault.key));
    assert!(!private.has_space("drafts") && !private.has_space("news"));
}

/// A link to a space that is stored nowhere is a mistake the build reports.
/// A slug that breaks the identifier rule cannot be told from that of a
/// private space that is gone, so it is not published.
#[test]
fn a_space_the_load_did_not_find_is_private_only_with_an_invalid_slug() {
    let long = "s".repeat(135);
    let private = SpaceAccess::new(None).private_spaces(&[space("gone"), space(&long)]);
    assert!(private.has_space(&long));
    assert!(!private.has_space("gone"));
}

#[test]
fn a_left_out_space_is_private_unless_its_settings_say_otherwise() {
    let long = "s".repeat(135);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("_space.toml");
    let mut access = SpaceAccess::default();
    for (settings, private) in [
        ("name='Vault'\nvisibility='public'\n", false),
        ("name='Vault'\nvisibility='unlisted'\n", false),
        ("name='Vault'\n", false),
        ("name='Vault'\nvisibility='private'\n", true),
        ("name='Vault'\nvisibility='members'\n", true),
        ("name=", true),
    ] {
        std::fs::write(&file, settings).unwrap();
        assert_eq!(
            access.record_left_out(folder.path(), &long, None),
            private,
            "{settings}"
        );
        assert_eq!(access.private_spaces(&[]).has_space(&long), private);
    }
    // The rows decide, not the file, and this space has no row.
    std::fs::write(&file, "name='Vault'\nvisibility='public'\n").unwrap();
    assert!(access.record_left_out(folder.path(), &long, Some(&rows(&[]))));
}
