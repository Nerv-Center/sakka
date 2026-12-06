use super::*;

use sakka_content::content::space_visibility::SpaceVisibility;
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Default)]
struct Facts {
    spaces: HashMap<String, Option<SpaceVisibility>>,
    blocked: HashSet<String>,
    rows: HashMap<String, RowFacts>,
}

impl MediaFacts for Facts {
    fn space_visibility(&self, slug: &str) -> Option<SpaceVisibility> {
        self.spaces.get(slug).copied().flatten()
    }

    fn read_blocked(&self, name: &str) -> bool {
        self.blocked.contains(name)
    }

    fn row(&self, name: &str) -> Option<RowFacts> {
        self.rows.get(name).copied()
    }
}

#[test]
fn a_name_outside_the_media_folder_is_refused() {
    assert_eq!(
        name_on_disk(Path::new("/m"), &Path::new("/x").join("a.png")),
        Err(NameRefused::OutsideMedia)
    );
}

#[test]
fn a_hidden_part_is_refused() {
    assert_eq!(
        name_on_disk(
            Path::new("/m"),
            &Path::new("/m").join(".variants").join("a.webp"),
        ),
        Err(NameRefused::Hidden)
    );
}

#[test]
fn a_private_row_needs_private_access() {
    let facts = Facts {
        rows: HashMap::from([(
            "secret.png".into(),
            RowFacts {
                is_private: true,
                on_this_disk: true,
            },
        )]),
        ..Default::default()
    };

    assert_eq!(
        media_read("secret.png", &facts),
        MediaRead::Readable {
            space_role: None,
            private_row: Some("secret.png".into()),
        }
    );
    assert!(!media_read("secret.png", &facts).is_public());
}

#[test]
fn a_role_only_space_needs_its_role() {
    let facts = Facts {
        spaces: HashMap::from([("journal".into(), Some(SpaceVisibility::Private))]),
        ..Default::default()
    };

    assert_eq!(
        media_read("journal/cover.png", &facts),
        MediaRead::Readable {
            space_role: Some("journal".into()),
            private_row: None,
        }
    );
}

#[test]
fn a_missing_space_is_refused() {
    assert_eq!(
        media_read("missing/cover.png", &Facts::default()),
        MediaRead::Refused
    );
}

#[test]
fn a_row_on_another_backend_is_refused() {
    let facts = Facts {
        rows: HashMap::from([(
            "remote.png".into(),
            RowFacts {
                is_private: false,
                on_this_disk: false,
            },
        )]),
        ..Default::default()
    };

    assert_eq!(media_read("remote.png", &facts), MediaRead::Refused);
}

#[test]
fn an_upload_in_progress_is_refused() {
    let facts = Facts {
        blocked: HashSet::from(["pending.png".into()]),
        ..Default::default()
    };

    assert_eq!(media_read("pending.png", &facts), MediaRead::Refused);
}

#[test]
fn a_public_variant_row_decides_before_its_private_original() {
    let facts = Facts {
        rows: HashMap::from([
            (
                "x.webp".into(),
                RowFacts {
                    is_private: false,
                    on_this_disk: true,
                },
            ),
            (
                "x.png".into(),
                RowFacts {
                    is_private: true,
                    on_this_disk: true,
                },
            ),
        ]),
        ..Default::default()
    };

    assert_eq!(
        media_read("x.webp", &facts),
        MediaRead::Readable {
            space_role: None,
            private_row: None,
        }
    );
}

#[test]
fn a_variant_without_a_row_takes_its_original() {
    let facts = Facts {
        rows: HashMap::from([(
            "x.png".into(),
            RowFacts {
                is_private: true,
                on_this_disk: true,
            },
        )]),
        ..Default::default()
    };

    assert_eq!(
        media_read("x.webp", &facts),
        MediaRead::Readable {
            space_role: None,
            private_row: Some("x.png".into()),
        }
    );
}

#[cfg(unix)]
#[test]
fn a_symlink_canonicalized_outside_the_media_folder_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let media = temp.path().join("media");
    let outside = temp.path().join("outside.png");
    std::fs::create_dir_all(&media).unwrap();
    std::fs::write(&outside, b"outside").unwrap();
    let link = media.join("cover.png");
    std::os::unix::fs::symlink(&outside, &link).unwrap();

    let root = std::fs::canonicalize(&media).unwrap();
    let file = std::fs::canonicalize(&link).unwrap();
    assert_eq!(name_on_disk(&root, &file), Err(NameRefused::OutsideMedia));
}
