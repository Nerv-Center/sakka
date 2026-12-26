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
fn a_resolved_path_must_be_within_the_media_root() {
    let root = Path::new("media");
    let result = resolve_with(root, "cover.png", |path| {
        if path == root {
            Ok(root.to_path_buf())
        } else {
            Ok(Path::new("other").join("cover.png"))
        }
    });
    assert!(matches!(result, Err(ResolveError::InvalidName)));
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
fn invalid_media_names_never_reach_the_filesystem_resolver() {
    for name in [
        "/fixture/cover.png",
        r"\\fixture\share\cover.png",
        "cover:format.png",
        "media//cover.png",
        "media/./cover.png",
        "media/cover\0.png",
    ] {
        let result = resolve_with(Path::new("media"), name, |_| {
            panic!("invalid media name reached canonicalization")
        });
        assert!(matches!(result, Err(ResolveError::InvalidName)));
    }
    let result = resolve_with(Path::new("media"), ".cover.png", |_| {
        panic!("hidden media name reached canonicalization")
    });
    assert!(matches!(result, Err(ResolveError::NotFound)));
}

#[cfg(windows)]
#[test]
fn invalid_windows_filename_errors_are_not_found() {
    use windows_sys::Win32::Foundation::{ERROR_FILENAME_EXCED_RANGE, ERROR_INVALID_NAME};
    for code in [ERROR_INVALID_NAME, ERROR_FILENAME_EXCED_RANGE] {
        let result = resolve_with(Path::new("media"), "cover.png", |_| {
            Err(io::Error::from_raw_os_error(code as i32))
        });
        assert!(matches!(result, Err(ResolveError::NotFound)));
    }
}

#[test]
fn missing_and_invalid_filenames_are_not_found() {
    for kind in [
        io::ErrorKind::NotFound,
        io::ErrorKind::NotADirectory,
        io::ErrorKind::InvalidFilename,
    ] {
        let result = resolve_with(Path::new("media"), "cover.png", |_| Err(kind.into()));
        assert!(matches!(result, Err(ResolveError::NotFound)));
    }
    let result = resolve_with(Path::new("media"), "cover.png", |_| {
        Err(io::ErrorKind::PermissionDenied.into())
    });
    assert!(
        matches!(result, Err(ResolveError::Io(error)) if error.kind() == io::ErrorKind::PermissionDenied)
    );
}

#[test]
fn a_resolved_spelling_selects_the_stored_row_on_every_host() {
    let root = Path::new("media");
    let canonical_file = root.join("cover.png");
    let resolved = resolve_with(root, "COVER.PNG", |path| {
        if path == root {
            Ok(root.to_path_buf())
        } else {
            assert_eq!(path, root.join("COVER.PNG"));
            Ok(canonical_file.clone())
        }
    })
    .unwrap();
    let facts = Facts {
        rows: HashMap::from([(
            "cover.png".into(),
            RowFacts {
                is_private: true,
                on_this_disk: true,
            },
        )]),
        ..Default::default()
    };
    assert_eq!(resolved.path, canonical_file);
    assert_eq!(resolved.name, "cover.png");
    assert_eq!(
        media_read(&resolved.name, &facts),
        MediaRead::Readable {
            space_role: None,
            private_row: Some("cover.png".into()),
        }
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

#[cfg(feature = "serve")]
#[tokio::test]
async fn batch_loading_uses_the_database_space_and_media_facts() {
    let pool = sakka_db::test_support::pool().await;
    sqlx::query("INSERT INTO spaces (slug, name, visibility) VALUES ('catalog', 'Catalog', 'public'), ('notes', 'Notes', 'private')")
        .execute(&pool).await.unwrap();
    sakka_db::media::upsert(
        &pool,
        &sakka_db::media::MediaRow {
            filename: "catalog/cover.png".into(),
            content_type: "image/png".into(),
            size: 12,
            sha256: "fixture".into(),
            uploaded_at: 1,
            uploaded_by: None,
            backend: "local".into(),
            is_private: true,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    sakka_db::media::set_probe_json(&pool, "catalog/cover.png", "{}")
        .await
        .unwrap();
    let loader = DbMediaRows {
        handle: tokio::runtime::Handle::current(),
        pool,
        local_backends: HashSet::from(["local".into()]),
        every_file: false,
    };
    let loaded = tokio::task::spawn_blocking(move || {
        loader.load(
            &["catalog/cover.png".into(), "missing.png".into()],
            &["catalog".into(), "notes".into(), "absent".into()],
        )
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        loaded.rows,
        HashMap::from([(
            "catalog/cover.png".into(),
            RowFacts {
                is_private: true,
                on_this_disk: true
            }
        )])
    );
    assert_eq!(
        loaded.spaces,
        Some(HashMap::from([
            ("catalog".into(), SpaceVisibility::Public),
            ("notes".into(), SpaceVisibility::Private)
        ]))
    );
    assert!(loaded.blocked.is_empty());
}

#[cfg(feature = "serve")]
#[tokio::test]
async fn library_facts_skip_private_files_and_spaces() {
    use sakka_db::media::MediaRow;
    use sakka_db::media::metadata::{FocalPoint, MetadataPatch, apply_in};

    let pool = sakka_db::test_support::pool().await;
    for (slug, visibility) in [("private-space", "private"), ("public-space", "public")] {
        sqlx::query("INSERT INTO spaces (slug, name, visibility) VALUES ($1, $2, $3)")
            .bind(slug)
            .bind(slug)
            .bind(visibility)
            .execute(&pool)
            .await
            .unwrap();
    }
    let rows = [
        ("root.png", false, Some("Root alt")),
        ("private.png", true, Some("Private alt")),
        ("private-space/file.png", false, Some("Private space alt")),
        ("public-space/file.png", false, Some("Public space alt")),
        ("blocked.png", false, Some("Blocked alt")),
    ];
    for (filename, is_private, alt_text) in rows {
        sakka_db::media::upsert(
            &pool,
            &MediaRow {
                filename: filename.into(),
                content_type: "image/png".into(),
                size: 1,
                sha256: format!("sha-{filename}"),
                uploaded_at: 1,
                uploaded_by: None,
                backend: "local".into(),
                is_private,
                probe_json: None,
            },
        )
        .await
        .unwrap();
        let mut tx = sakka_db::begin_write(&pool).await.unwrap();
        apply_in(
            &mut tx,
            filename,
            &MetadataPatch {
                alt_text: Some(Some(alt_text.unwrap().into())),
                focal: Some(Some(FocalPoint { x: 2500, y: 7500 })),
                ..Default::default()
            },
            None,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    sqlx::query(
        "INSERT INTO media_uploads (filename, token, uploaded_by, pending, verified)
         VALUES ('blocked.png', 'blocked-token', NULL, FALSE, FALSE)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let facts = library_facts(&pool, LibraryFiles::Every).await.unwrap();
    assert_eq!(
        facts
            .keys()
            .cloned()
            .collect::<std::collections::HashSet<_>>(),
        rows.iter()
            .map(|row| row.0.to_string())
            .collect::<std::collections::HashSet<_>>()
    );
    for filename in [
        "root.png",
        "private.png",
        "private-space/file.png",
        "public-space/file.png",
        "blocked.png",
    ] {
        assert_eq!(facts[filename].focal, Some((2500, 7500)), "{filename}");
    }
    assert_eq!(facts["root.png"].alt_text.as_deref(), Some("Root alt"));
    assert_eq!(
        facts["public-space/file.png"].alt_text.as_deref(),
        Some("Public space alt")
    );
    assert!(facts["root.png"].public);
    assert!(facts["public-space/file.png"].public);
    for filename in ["private.png", "private-space/file.png", "blocked.png"] {
        assert_eq!(facts[filename].alt_text, None, "{filename}");
        assert!(!facts[filename].public, "{filename}");
    }
}

#[cfg(feature = "serve")]
#[tokio::test]
async fn finish_rendered_html_fills_library_alt_and_focal() {
    use sakka_db::media::MediaRow;
    use sakka_db::media::metadata::{FocalPoint, MetadataPatch, apply_in};

    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("sakka.toml"),
        "title = 'Preview'\nbase_url = 'http://localhost'\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::media::upsert(
        &pool,
        &MediaRow {
            filename: "a.png".into(),
            content_type: "image/png".into(),
            size: 1,
            sha256: "finish-a".into(),
            uploaded_at: 1,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let mut tx = sakka_db::begin_write(&pool).await.unwrap();
    apply_in(
        &mut tx,
        "a.png",
        &MetadataPatch {
            alt_text: Some(Some("A cat".into())),
            focal: Some(Some(FocalPoint { x: 2500, y: 7500 })),
            ..Default::default()
        },
        None,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let html = finish_rendered_html(
        &pool,
        media_addresses(project.path()).await.unwrap(),
        format!(
            r#"<img src="/media/a.png" alt="{}">"#,
            sakka_content::render::library_media::LIBRARY_ALT
        ),
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        html,
        r#"<img src="/media/a.png" alt="A cat" style="--focal:25% 75%;">"#
    );
}

#[cfg(feature = "serve")]
#[tokio::test]
async fn finish_rendered_html_removes_placeholder_without_library_alt() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("sakka.toml"),
        "title = 'Preview'\nbase_url = 'http://localhost'\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let html = finish_rendered_html(
        &pool,
        media_addresses(project.path()).await.unwrap(),
        format!(
            r#"<img src="/media/a.png" alt="{}">"#,
            sakka_content::render::library_media::LIBRARY_ALT
        ),
        None,
    )
    .await
    .unwrap();
    assert_eq!(html, r#"<img src="/media/a.png">"#);
}

#[cfg(feature = "serve")]
#[tokio::test]
async fn library_focals_maps_cover_values() {
    use sakka_db::media::MediaRow;
    use sakka_db::media::metadata::{FocalPoint, MetadataPatch, apply_in};

    let pool = sakka_db::test_support::pool().await;
    for filename in ["a.png", "b.png"] {
        sakka_db::media::upsert(
            &pool,
            &MediaRow {
                filename: filename.into(),
                content_type: "image/png".into(),
                size: 1,
                sha256: format!("sha-{filename}"),
                uploaded_at: 1,
                uploaded_by: None,
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();
        let mut tx = sakka_db::begin_write(&pool).await.unwrap();
        apply_in(
            &mut tx,
            filename,
            &MetadataPatch {
                focal: Some(Some(if filename == "a.png" {
                    FocalPoint { x: 2500, y: 7500 }
                } else {
                    FocalPoint { x: 1000, y: 9000 }
                })),
                ..Default::default()
            },
            None,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let covers = vec![
        "/media/a.png".to_owned(),
        "media/b.png".to_owned(),
        "https://x/a.png".to_owned(),
    ];
    assert_eq!(
        library_focals(&pool, &covers).await.unwrap(),
        HashMap::from([
            ("/media/a.png".to_owned(), "25% 75%".to_owned()),
            ("media/b.png".to_owned(), "10% 90%".to_owned()),
        ])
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

#[cfg(feature = "serve")]
#[test]
fn a_name_without_a_local_file_is_readable_only_as_a_remote_row() {
    let remote = RowFacts {
        is_private: false,
        on_this_disk: false,
    };
    let mut facts = Facts::default();
    facts.rows.insert("remote.png".into(), remote);
    facts.rows.insert(
        "local.png".into(),
        RowFacts {
            is_private: false,
            on_this_disk: true,
        },
    );
    facts.rows.insert(
        "private.png".into(),
        RowFacts {
            is_private: true,
            ..remote
        },
    );
    facts.rows.insert("blocked.png".into(), remote);
    facts.blocked.insert("blocked.png".into());

    assert!(remote_media_read("remote.png", &facts).is_public());
    assert_eq!(
        remote_media_read("private.png", &facts),
        MediaRead::Readable {
            space_role: None,
            private_row: Some("private.png".into()),
        }
    );
    for refused in ["local.png", "absent.png", "blocked.png"] {
        assert_eq!(
            remote_media_read(refused, &facts),
            MediaRead::Refused,
            "{refused}"
        );
    }
}

#[test]
fn resolving_under_a_canonical_root_canonicalizes_only_the_names() {
    let root = Path::new("media");
    let mut canonicalized = Vec::new();
    for name in ["a.png", "space/b.png"] {
        let resolved = resolve_in_with(root, name, |path| {
            canonicalized.push(path.to_path_buf());
            Ok(path.to_path_buf())
        })
        .unwrap();
        assert_eq!(resolved.name, name);
    }
    assert_eq!(
        canonicalized,
        [root.join("a.png"), root.join("space/b.png")]
    );
}

#[test]
fn resolve_in_matches_resolve_for_a_real_folder() {
    let directory = tempfile::TempDir::new().unwrap();
    let media = directory.path().join("media");
    std::fs::create_dir_all(media.join("space")).unwrap();
    std::fs::write(media.join("space/cover.png"), b"cover").unwrap();
    let root = canonical_root(&media).unwrap();
    for name in ["space/cover.png", "space/missing.png", "../outside.png"] {
        let expected = format!("{:?}", resolve(&media, name));
        assert_eq!(format!("{:?}", resolve_in(&root, name)), expected, "{name}");
    }
}

#[cfg(feature = "serve")]
#[tokio::test]
async fn files_without_alt_text_or_focal_point_are_loaded_for_a_remote_storage_only() {
    let pool = sakka_db::test_support::pool().await;
    sakka_db::media::upsert(
        &pool,
        &sakka_db::media::MediaRow {
            filename: "plain.png".into(),
            content_type: "image/png".into(),
            size: 1,
            sha256: "plain".into(),
            uploaded_at: 1,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    for (every_file, expected) in [(false, 0), (true, 1)] {
        let rows = DbMediaRows {
            handle: tokio::runtime::Handle::current(),
            pool: pool.clone(),
            local_backends: HashSet::from(["local".into()]),
            every_file,
        };
        let library = tokio::task::spawn_blocking(move || rows.library())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(library.len(), expected, "every_file: {every_file}");
    }
}

#[cfg(feature = "serve")]
#[tokio::test]
async fn previews_have_no_file_limit_without_a_remote_storage() {
    let pool = sakka_db::test_support::pool().await;
    let html: String = (0..=MAX_PREVIEW_FILES)
        .map(|index| format!(r#"<img src="/media/{index}.png">"#))
        .collect();
    let finished = finish_rendered_html(&pool, MediaAddresses::default(), html.clone(), None)
        .await
        .unwrap();
    assert!(finished == html);
}
