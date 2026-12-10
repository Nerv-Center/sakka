use super::*;
use crate::media_read::LoadedRows;

#[test]
fn unusable_card_sources_do_not_reach_the_resolver() {
    let facts = CardFacts {
        spaces: HashMap::new(),
        rows: LoadedRows::default(),
    };
    let page_spaces = HashSet::from(["journal"]);
    for name in [
        "archive/cover/image.png",
        "/fixture/cover.png",
        r"\\fixture\share\cover.png",
    ] {
        let spelling = resolve_cover(Path::new("media"), name, &page_spaces, &facts, |_, _| {
            panic!("unusable cover reached the resolver")
        });
        assert!(matches!(spelling, Spelling::Refused));
    }
}

#[test]
fn a_database_backed_card_uses_stored_spaces_not_content_directories() {
    let mut site = card_site(&[], &[], None);
    site.add_space("content-only", "public");
    site.reload();
    let stored = LoadedRows {
        spaces: Some(HashMap::from([(
            "database-only".into(),
            SpaceVisibility::Public,
        )])),
        ..LoadedRows::default()
    };
    let facts = CardFacts::new(&site.graph, stored);
    let pages = HashSet::from(["journal"]);
    let missing = resolve_cover(
        Path::new("media"),
        "content-only/cover.png",
        &pages,
        &facts,
        |_, _| panic!("a missing source space reached the resolver"),
    );
    assert!(matches!(missing, Spelling::Refused));
    let spelling = resolve_cover(
        Path::new("media"),
        "database-only/cover.png",
        &pages,
        &facts,
        |root, name| {
            Ok(ResolvedMedia {
                name: name.into(),
                path: root.join(name),
            })
        },
    );
    let Spelling::OnDisk(resolved) = spelling else {
        panic!("stored public space should resolve")
    };
    assert!(cover_allowed(
        "database-only/cover.png",
        "journal",
        &resolved,
        &facts
    ));
}

#[test]
fn card_images_are_read_and_cached_by_the_resolved_path() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("stored.png");
    std::fs::write(&file, b"card fixture").unwrap();
    let resolved = crate::media_read::resolve(tmp.path(), "stored.png").unwrap();
    let path = resolved.path.clone();
    let spellings = HashMap::from([("cover.png".into(), Spelling::OnDisk(resolved))]);
    let facts = CardFacts {
        spaces: HashMap::new(),
        rows: LoadedRows::default(),
    };
    let mut cache = HashMap::new();
    let (image, _) = card_cover(
        Some("cover.png"),
        "journal",
        "journal",
        &spellings,
        &facts,
        &mut cache,
    );
    assert_eq!(image.bytes().unwrap().unwrap().as_slice(), b"card fixture");
    assert!(cache.contains_key(&path));
}

#[test]
fn a_legacy_meta_cover_is_drawn() {
    let site = card_site(
        &[("meta", Some("_meta/covers/journal.jpg"))],
        &[("_meta/covers/journal.jpg", test_png(1600, 900))],
        None,
    );
    site.build(&CompilerService::standalone_cards()).unwrap();
    assert_ne!(
        std::fs::read(site.post_card("meta")).unwrap(),
        uncovered_card("meta")
    );
}
