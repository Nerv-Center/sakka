//! Which files of a storage the database returns for an account.

use super::*;
use crate::test_support::{cleanup, pool};

async fn file(pool: &Pool, name: &str, private: bool, uploaded_by: Option<i64>, at: i64) {
    let row = MediaRow {
        filename: name.into(),
        content_type: "image/png".into(),
        size: 1,
        sha256: format!("sha-{name}"),
        uploaded_at: at,
        uploaded_by,
        backend: "disk".into(),
        is_private: private,
        probe_json: None,
    };
    crate::media::upsert(pool, &row).await.unwrap();
}

#[tokio::test]
async fn only_visible_files_count_towards_the_limit() {
    let pool = pool().await;
    for (slug, visibility) in [("news", "public"), ("vault", "private")] {
        sqlx::query(crate::sq(
            "INSERT INTO spaces(slug,name,visibility) VALUES($1,$1,$2)",
        ))
        .bind(slug)
        .bind(visibility)
        .execute(&pool)
        .await
        .unwrap();
    }
    let mut accounts = Vec::new();
    for (name, grant) in [
        ("plain", None),
        ("news-reader", Some(("news", "reader"))),
        ("news-writer", Some(("news", "author"))),
        ("vault-reader", Some(("vault", "reader"))),
    ] {
        let id = crate::users::create(&pool, name, "test", crate::users::Role::User)
            .await
            .unwrap();
        if let Some((space, role)) = grant {
            crate::permissions::set(&pool, id, space, role)
                .await
                .unwrap();
        }
        accounts.push(id);
    }
    let plain = accounts[0];
    file(&pool, "shared.png", false, None, 1).await;
    file(&pool, "_meta/categories/icon.png", false, None, 2).await;
    file(&pool, "news/open.png", false, None, 3).await;
    file(&pool, "news/draft.png", true, None, 4).await;
    file(&pool, "own.png", true, Some(plain), 5).await;
    // The flag is off, but the space itself is private.
    file(&pool, "vault/unmarked.png", false, None, 6).await;
    file(&pool, "vault/secret.png", true, None, 7).await;
    file(&pool, "removed-space/left.png", false, None, 8).await;
    file(&pool, "unfinished.png", false, None, 9).await;
    sqlx::query(
        "INSERT INTO media_uploads(filename,token,uploaded_by,pending,verified) \
         VALUES('unfinished.png','token',NULL,FALSE,FALSE)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let open = ["news/open.png", "_meta/categories/icon.png", "shared.png"];
    let expected: [Vec<&str>; 4] = [
        [&["own.png"][..], &open].concat(),
        open.to_vec(),
        [&["news/draft.png"][..], &open].concat(),
        [&["vault/secret.png", "vault/unmarked.png"][..], &open].concat(),
    ];
    for (user, expected) in accounts.into_iter().zip(expected) {
        for limit in [2, 100] {
            let files = list_visible_on(&pool, user, "disk", limit).await.unwrap();
            let names: Vec<&str> = files.iter().map(|file| file.filename.as_str()).collect();
            assert_eq!(names, expected[..expected.len().min(limit as usize)]);
        }
        let other = list_visible_on(&pool, user, "archive", 100).await.unwrap();
        assert!(other.is_empty());
    }
    cleanup(pool).await;
}

/// The newest 500 files belong to a space the account cannot open.
#[tokio::test]
async fn hidden_files_beyond_one_page_leave_an_older_visible_file_listed() {
    let pool = pool().await;
    sqlx::query("INSERT INTO spaces(slug,name,visibility) VALUES('vault','Vault','private')")
        .execute(&pool)
        .await
        .unwrap();
    let user = crate::users::create(&pool, "plain", "test", crate::users::Role::User)
        .await
        .unwrap();
    file(&pool, "older.png", false, None, 1).await;
    for at in 2..=502 {
        file(&pool, &format!("vault/{at}.png"), false, None, at).await;
    }
    let files = list_visible_on(&pool, user, "disk", 500).await.unwrap();
    let names: Vec<&str> = files.iter().map(|file| file.filename.as_str()).collect();
    assert_eq!(names, ["older.png"]);
    cleanup(pool).await;
}

/// The part of a name before its first `/` is its space, however the rest
/// reads. A file is hidden when no such space exists.
#[tokio::test]
async fn the_first_folder_of_a_file_is_its_space() {
    let pool = pool().await;
    sqlx::query("INSERT INTO spaces(slug,name,visibility) VALUES('news','News','public')")
        .execute(&pool)
        .await
        .unwrap();
    let user = crate::users::create(&pool, "plain", "test", crate::users::Role::User)
        .await
        .unwrap();
    for (at, name) in [
        "news/deep/folder.png",
        "news/.hidden.png",
        "gone/deep/folder.png",
        "gone/.hidden.png",
        "my.site/picture.png",
    ]
    .into_iter()
    .enumerate()
    {
        file(&pool, name, false, None, at as i64).await;
    }
    let files = list_visible_on(&pool, user, "disk", 100).await.unwrap();
    let names: Vec<&str> = files.iter().map(|file| file.filename.as_str()).collect();
    assert_eq!(names, ["news/.hidden.png", "news/deep/folder.png"]);
    cleanup(pool).await;
}
