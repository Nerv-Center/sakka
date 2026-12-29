use super::*;
use sakka_content::{
    navigation::{
        ContentKey,
        identity::{ContentKind, ReferenceAddress, SpacePageExport},
    },
    space_page::{SpacePageDraft, SpacePageSnapshot},
};

fn fixture() -> (TempDir, SpacePageExport) {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        "title='Game'\nbase_url='https://example.test'\n",
    )
    .unwrap();
    let owner_dir = tmp.path().join("content/game");
    fs::create_dir_all(owner_dir.join("_pages")).unwrap();
    fs::write(owner_dir.join("_space.toml"), "name='Game'\n").unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let owner = ContentKey::new();
    let key = ContentKey::new();
    let mut draft = SpacePageDraft::blank("Characters", "characters");
    draft.document=serde_json::from_value(serde_json::json!({"version":3,"sections":[{"id":"intro","name":"Intro","type":"text","body":"Meet the cast"}]})).unwrap();
    let export = SpacePageExport {
        version: 1,
        page: SpacePageSnapshot {
            key: key.clone(),
            space: "game".into(),
            draft,
            revision: 1,
        },
        references: vec![
            ReferenceAddress {
                key: owner.clone(),
                kind: ContentKind::Space,
                owner_key: None,
                category: "".into(),
                slug: "game".into(),
            },
            ReferenceAddress {
                key,
                kind: ContentKind::Page,
                owner_key: Some(owner),
                category: "".into(),
                slug: "characters".into(),
            },
        ],
    };
    fs::write(
        owner_dir
            .join("_pages")
            .join(format!("{}.json", export.page.key.as_str())),
        serde_json::to_vec(&export).unwrap(),
    )
    .unwrap();
    (tmp, export)
}

#[test]
fn space_page_export_builds_without_database_and_is_not_a_public_asset() {
    let (tmp, export) = fixture();
    let out = tmp.path().join("out");
    build(
        tmp.path(),
        &out,
        false,
        &Default::default(),
        "",
        &Default::default(),
        &[],
        None,
        false,
        None,
        &Default::default(),
        &crate::media_read::NoMediaRows,
        Default::default(),
    )
    .unwrap();
    let html = fs::read_to_string(out.join("blogs/game/characters/index.html")).unwrap();
    assert!(html.contains("Meet the cast"));
    assert!(html.contains(&format!("owned-{}-section-intro", export.page.key.as_str())));
    assert!(!out.join("game/_pages").exists());
}

#[test]
fn owned_export_documents_are_never_copied_with_public_media() {
    let (tmp, _) = fixture();
    let out = tmp.path().join("out");
    fs::write(tmp.path().join("content/game/cover.png"), "image").unwrap();
    crate::builder::assets::copy_content_assets(
        &tmp.path().join("content"),
        &out,
        &["game"].into_iter().collect(),
        None,
    )
    .unwrap();
    assert!(out.join("game/cover.png").is_file());
    assert!(!out.join("game/_pages").exists());
}

#[test]
fn generated_category_cannot_silently_overwrite_owned_page() {
    let (tmp, _) = fixture();
    let out = tmp.path().join("out");
    fs::create_dir(tmp.path().join("content/game/characters")).unwrap();
    let error = build(
        tmp.path(),
        &out,
        false,
        &Default::default(),
        "",
        &Default::default(),
        &[],
        None,
        false,
        None,
        &Default::default(),
        &crate::media_read::NoMediaRows,
        Default::default(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("conflict"), "{error:#}");
    assert!(!out.join("index.html").exists());
}
