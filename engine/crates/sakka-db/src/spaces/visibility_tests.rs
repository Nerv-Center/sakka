//! The spaces table holds only public, unlisted or private, and reads any
//! other stored value as private.

use super::*;
use crate::test_support::{cleanup, pool as test_database};

/// `_space.toml` is written by hand, so ingesting it reads the visibility
/// ignoring case, and a value that is empty or unknown, or a file that cannot
/// be parsed, makes the space private. A space without the key or the file
/// stays public.
#[tokio::test]
async fn ingest_reads_space_files_failing_closed() {
    let tmp = tempfile::TempDir::new().unwrap();
    let content = tmp.path();
    for (slug, file) in [
        ("shouted", Some("name = \"S\"\nvisibility = \"UNLISTED\"\n")),
        ("empty", Some("name = \"S\"\nvisibility = \"\"\n")),
        ("members", Some("name = \"S\"\nvisibility = \"members\"\n")),
        ("broken", Some("name = \"S\nvisibility = \"public\"\n")),
        ("unset", Some("name = \"S\"\n")),
        ("bare", None),
    ] {
        let dir = content.join(slug);
        std::fs::create_dir_all(&dir).unwrap();
        if let Some(file) = file {
            std::fs::write(dir.join("_space.toml"), file).unwrap();
        }
    }
    let pool = test_database().await;

    ingest_from_filesystem(&pool, content).await.unwrap();

    for (slug, expected) in [
        ("shouted", SpaceVisibility::Unlisted),
        ("empty", SpaceVisibility::Private),
        ("members", SpaceVisibility::Private),
        ("broken", SpaceVisibility::Private),
        ("unset", SpaceVisibility::Public),
        ("bare", SpaceVisibility::Public),
    ] {
        let space = get(&pool, slug).await.unwrap().unwrap();
        assert_eq!(space.visibility, expected, "{slug}");
    }
    let mut stored: Vec<(String, String)> =
        sqlx::query_as(crate::sq("SELECT slug, visibility FROM spaces"))
            .fetch_all(&pool)
            .await
            .unwrap();
    stored.sort();
    assert!(
        stored
            .iter()
            .all(|(_, visibility)| SpaceVisibility::parse(visibility).is_some()),
        "{stored:?}"
    );
    cleanup(pool).await;
}

/// A row written before visibility was checked decodes as private.
#[tokio::test]
async fn unrecognized_rows_read_as_private() {
    let pool = test_database().await;
    for (slug, stored) in [
        ("open", "public"),
        ("hidden", "unlisted"),
        ("empty", ""),
        ("capitalised", "Private"),
        ("members", "members"),
    ] {
        sqlx::query(crate::sq(
            "INSERT INTO spaces (slug, name, visibility) VALUES ($1, $2, $3)",
        ))
        .bind(slug)
        .bind(slug)
        .bind(stored)
        .execute(&pool)
        .await
        .unwrap();
    }

    let mut read: Vec<(String, SpaceVisibility)> = list(&pool)
        .await
        .unwrap()
        .into_iter()
        .map(|space| (space.slug, space.visibility))
        .collect();
    read.sort_by(|a, b| a.0.cmp(&b.0));

    assert_eq!(
        read,
        [
            ("capitalised".to_string(), SpaceVisibility::Private),
            ("empty".to_string(), SpaceVisibility::Private),
            ("hidden".to_string(), SpaceVisibility::Unlisted),
            ("members".to_string(), SpaceVisibility::Private),
            ("open".to_string(), SpaceVisibility::Public),
        ]
    );
    cleanup(pool).await;
}
