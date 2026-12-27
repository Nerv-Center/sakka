use super::*;
use crate::media_read::{LoadedRows, RowFacts};
use sakka_content::render::library_media::LibraryFacts;
use std::collections::{HashMap, HashSet};

struct FakeRows(LoadedRows);

impl LoadMediaRows for FakeRows {
    fn load(&self, names: &[String], spaces: &[String]) -> anyhow::Result<LoadedRows> {
        Ok(LoadedRows {
            rows: self
                .0
                .rows
                .iter()
                .filter(|(name, _)| names.contains(name))
                .map(|(name, row)| (name.clone(), *row))
                .collect(),
            blocked: self
                .0
                .blocked
                .iter()
                .filter(|name| names.contains(name))
                .cloned()
                .collect(),
            spaces: self.0.spaces.as_ref().map(|stored| {
                stored
                    .iter()
                    .filter(|(slug, _)| spaces.contains(slug))
                    .map(|(slug, visibility)| (slug.clone(), *visibility))
                    .collect()
            }),
        })
    }
}

struct FocalRows {
    rows: FakeRows,
    library: HashMap<String, LibraryFacts>,
}

impl LoadMediaRows for FocalRows {
    fn load(&self, names: &[String], spaces: &[String]) -> anyhow::Result<LoadedRows> {
        self.rows.load(names, spaces)
    }

    fn library(&self) -> anyhow::Result<HashMap<String, LibraryFacts>> {
        Ok(self.library.clone())
    }
}

fn fake_rows(rows: &[(&str, RowFacts)]) -> FakeRows {
    FakeRows(LoadedRows {
        rows: rows
            .iter()
            .map(|(name, facts)| ((*name).to_string(), *facts))
            .collect::<HashMap<_, _>>(),
        blocked: HashSet::new(),
        spaces: None,
    })
}

#[test]
fn covers_from_spaces_the_card_readers_cannot_open_are_left_out() {
    let mut site = card_site(
        &[
            ("own", Some("journal/cover.png")),
            ("gallery", Some("gallery/cover.png")),
            ("vault", Some("vault/cover.png")),
            ("traversal", Some("journal/../vault/cover.png")),
        ],
        &[
            ("journal/cover.png", test_png(1600, 900)),
            ("gallery/cover.png", test_png(1600, 900)),
            ("vault/cover.png", test_png(1600, 900)),
        ],
        None,
    );
    site.add_space("gallery", "public");
    site.add_space("vault", "private");
    site.reload();

    let cards = CompilerService::standalone_cards();
    assert_eq!(site.build(&cards).unwrap(), None);
    site.assert_cards(&["own", "gallery", "vault", "traversal"]);
    for slug in ["own", "gallery"] {
        assert_ne!(
            std::fs::read(site.post_card(slug)).unwrap(),
            uncovered_card(slug),
            "{slug}: the cover did not reach the card"
        );
    }
    for slug in ["vault", "traversal"] {
        assert_eq!(
            std::fs::read(site.post_card(slug)).unwrap(),
            uncovered_card(slug),
            "{slug}: a cover the card's readers cannot open was drawn"
        );
    }
}

#[test]
fn a_space_cover_from_a_private_space_is_left_out() {
    let cards = CompilerService::standalone_cards();
    let mut vault = card_site_with(
        &[("plain", None)],
        &[("vault/cover.png", test_png(1600, 900))],
        None,
        Some("vault/cover.png"),
        None,
    );
    vault.add_space("vault", "private");
    vault.reload();
    vault.build(&cards).unwrap();

    let own = card_site_with(
        &[("plain", None)],
        &[("journal/cover.png", test_png(1600, 900))],
        None,
        Some("journal/cover.png"),
        None,
    );
    own.build(&cards).unwrap();

    let bare = card_site_with(&[("plain", None)], &[], None, None, None);
    bare.build(&cards).unwrap();

    assert_eq!(
        std::fs::read(vault.space_card()).unwrap(),
        std::fs::read(bare.space_card()).unwrap()
    );
    assert_ne!(
        std::fs::read(own.space_card()).unwrap(),
        std::fs::read(bare.space_card()).unwrap()
    );
}

#[test]
fn a_plain_name_cover_with_a_private_row_is_left_out() {
    let site = card_site(
        &[("plain", Some("cover.png"))],
        &[("cover.png", test_png(1600, 900))],
        None,
    );
    let rows = fake_rows(&[(
        "cover.png",
        RowFacts {
            is_private: true,
            on_this_disk: true,
        },
    )]);
    site.build_with_rows(&CompilerService::standalone_cards(), &rows)
        .unwrap();
    assert_eq!(
        std::fs::read(site.post_card("plain")).unwrap(),
        uncovered_card("plain")
    );
}

#[test]
fn a_library_focal_point_moves_the_post_card_cover() {
    let site = card_site(
        &[("plain", Some("cover.png"))],
        &[("cover.png", test_png(2400, 630))],
        None,
    );
    let public = RowFacts {
        is_private: false,
        on_this_disk: true,
    };
    let cards = CompilerService::standalone_cards();
    site.build_with_rows(&cards, &fake_rows(&[("cover.png", public)]))
        .unwrap();
    let without_focal = std::fs::read(site.post_card("plain")).unwrap();

    let rows = FocalRows {
        rows: fake_rows(&[("cover.png", public)]),
        library: HashMap::from([(
            "cover.png".to_owned(),
            LibraryFacts {
                alt_text: None,
                focal: Some((0, 5000)),
                ..Default::default()
            },
        )]),
    };
    site.build_with_rows(&cards, &rows).unwrap();
    let with_focal = std::fs::read(site.post_card("plain")).unwrap();

    assert_ne!(with_focal, without_focal);
}

#[test]
fn a_private_file_of_the_cards_space_is_left_out() {
    let site = card_site(
        &[("private", Some("journal/cover.png"))],
        &[("journal/cover.png", test_png(1600, 900))],
        None,
    );
    let rows = fake_rows(&[(
        "journal/cover.png",
        RowFacts {
            is_private: true,
            on_this_disk: true,
        },
    )]);
    site.build_with_rows(&CompilerService::standalone_cards(), &rows)
        .unwrap();
    assert_eq!(
        std::fs::read(site.post_card("private")).unwrap(),
        uncovered_card("private")
    );
}

#[test]
fn a_cover_on_another_backend_is_left_out() {
    let site = card_site(
        &[("remote", Some("cover.png"))],
        &[("cover.png", test_png(1600, 900))],
        None,
    );
    let rows = fake_rows(&[(
        "cover.png",
        RowFacts {
            is_private: false,
            on_this_disk: false,
        },
    )]);
    site.build_with_rows(&CompilerService::standalone_cards(), &rows)
        .unwrap();
    assert_eq!(
        std::fs::read(site.post_card("remote")).unwrap(),
        uncovered_card("remote")
    );
}

#[test]
fn a_public_variant_is_drawn_before_its_private_original() {
    let site = card_site(
        &[("variant", Some("cover.webp"))],
        &[
            ("cover.webp", test_png(1600, 900)),
            ("cover.png", test_png(1600, 900)),
        ],
        None,
    );
    let rows = fake_rows(&[
        (
            "cover.webp",
            RowFacts {
                is_private: false,
                on_this_disk: true,
            },
        ),
        (
            "cover.png",
            RowFacts {
                is_private: true,
                on_this_disk: true,
            },
        ),
    ]);
    site.build_with_rows(&CompilerService::standalone_cards(), &rows)
        .unwrap();
    assert_ne!(
        std::fs::read(site.post_card("variant")).unwrap(),
        uncovered_card("variant")
    );
}

#[test]
fn a_private_file_by_another_spelling_is_left_out() {
    let site = card_site(
        &[("spelled", Some("SECRET.PNG"))],
        &[("secret.png", test_png(1600, 900))],
        None,
    );
    if !site.project.join("media/SECRET.PNG").exists() {
        println!("case-sensitive filesystem: nothing to check");
        return;
    }
    let rows = fake_rows(&[(
        "secret.png",
        RowFacts {
            is_private: true,
            on_this_disk: true,
        },
    )]);
    site.build_with_rows(&CompilerService::standalone_cards(), &rows)
        .unwrap();
    assert_eq!(
        std::fs::read(site.post_card("spelled")).unwrap(),
        uncovered_card("spelled")
    );
}
