use super::*;
use crate::grant_authority::GrantActor;
use sakka_content::content::space_visibility::SpaceVisibility;

async fn space(pool: &crate::Pool, slug: &str, visibility: &str) {
    sqlx::query(crate::sq(
        "INSERT INTO spaces (slug,name,visibility) VALUES ($1,'Original',$2)",
    ))
    .bind(slug)
    .bind(visibility)
    .execute(pool)
    .await
    .unwrap();
}

async fn actor(pool: &crate::Pool, name: &str, role: crate::users::Role) -> (i64, String) {
    let id = crate::users::create(pool, name, "hash", role)
        .await
        .unwrap();
    let hash = sakka_auth::sha256_hex(name);
    crate::api_tokens::create(pool, id, name, &hash, "user", None)
        .await
        .unwrap();
    (id, hash)
}

#[tokio::test]
async fn current_space_admin_commits_row_and_theme_together() {
    let pool = crate::test_support::pool().await;
    space(&pool, "proof", "private").await;
    let (id, hash) = actor(&pool, "current-space-writer", crate::users::Role::User).await;
    crate::permissions::set(&pool, id, "proof", "space-admin")
        .await
        .unwrap();
    let BeginSpaceWrite::Granted(writer) = begin_authorized_write(
        &pool,
        GrantActor::Personal {
            user_id: id,
            presenting_hash: &hash,
        },
        "proof",
    )
    .await
    .unwrap() else {
        panic!("current space admin was denied");
    };
    let mut row = writer.row().clone();
    row.name = "Changed".into();
    writer
        .save(&row, ThemeChange::Set("new-theme".into()), None)
        .await
        .unwrap();
    assert_eq!(
        crate::spaces::get(&pool, "proof")
            .await
            .unwrap()
            .unwrap()
            .name,
        "Changed"
    );
    assert_eq!(
        crate::theme_assignments::get(&pool, "space.proof")
            .await
            .unwrap()
            .as_deref(),
        Some("new-theme")
    );
}

#[tokio::test]
async fn removed_private_admin_and_revoked_token_change_neither_row_nor_theme() {
    let pool = crate::test_support::pool().await;
    space(&pool, "proof", "private").await;
    crate::theme_assignments::set(&pool, "space.proof", "old-theme")
        .await
        .unwrap();
    let (id, hash) = actor(&pool, "removed-space-writer", crate::users::Role::User).await;
    crate::permissions::set(&pool, id, "proof", "space-admin")
        .await
        .unwrap();
    crate::permissions::delete(&pool, id, "proof")
        .await
        .unwrap();
    assert!(matches!(
        begin_authorized_write(
            &pool,
            GrantActor::Personal {
                user_id: id,
                presenting_hash: &hash,
            },
            "proof"
        )
        .await
        .unwrap(),
        BeginSpaceWrite::HiddenOrMissing
    ));
    assert_eq!(
        crate::spaces::get(&pool, "proof")
            .await
            .unwrap()
            .unwrap()
            .name,
        "Original"
    );
    assert_eq!(
        crate::theme_assignments::get(&pool, "space.proof")
            .await
            .unwrap()
            .as_deref(),
        Some("old-theme")
    );
    let token_id = crate::api_tokens::find_by_hash(&pool, &hash)
        .await
        .unwrap()
        .unwrap()
        .id;
    crate::api_tokens::delete(&pool, token_id).await.unwrap();
    assert!(matches!(
        begin_authorized_write(
            &pool,
            GrantActor::Personal {
                user_id: id,
                presenting_hash: &hash,
            },
            "proof"
        )
        .await
        .unwrap(),
        BeginSpaceWrite::CredentialRevoked
    ));
}

#[tokio::test]
async fn public_denial_and_global_token_keep_current_space_policy() {
    let pool = crate::test_support::pool().await;
    space(&pool, "public-space", "public").await;
    space(&pool, "private-space", "private").await;
    let (id, hash) = actor(&pool, "ordinary-space-user", crate::users::Role::User).await;
    assert!(matches!(
        begin_authorized_write(
            &pool,
            GrantActor::Personal {
                user_id: id,
                presenting_hash: &hash,
            },
            "public-space"
        )
        .await
        .unwrap(),
        BeginSpaceWrite::DeniedPublic
    ));
    assert!(matches!(
        begin_authorized_write(&pool, GrantActor::GlobalToken, "private-space")
            .await
            .unwrap(),
        BeginSpaceWrite::HiddenOrMissing
    ));
    assert!(matches!(
        begin_authorized_write(&pool, GrantActor::GlobalToken, "public-space")
            .await
            .unwrap(),
        BeginSpaceWrite::Granted(_)
    ));
}

#[tokio::test]
async fn authorized_guard_uses_latest_committed_row_and_current_customization_policy() {
    let pool = crate::test_support::pool().await;
    space(&pool, "proof", "private").await;
    let (id, hash) = actor(&pool, "latest-space-writer", crate::users::Role::User).await;
    crate::permissions::set(&pool, id, "proof", "space-admin")
        .await
        .unwrap();
    let mut external = crate::spaces::get(&pool, "proof").await.unwrap().unwrap();
    external.name = "Latest".into();
    crate::spaces::update(&pool, "proof", &external)
        .await
        .unwrap();
    crate::settings::set(
        &pool,
        &crate::settings::space_customization_key("proof"),
        "false",
    )
    .await
    .unwrap();
    let BeginSpaceWrite::Granted(mut writer) = begin_authorized_write(
        &pool,
        GrantActor::Personal {
            user_id: id,
            presenting_hash: &hash,
        },
        "proof",
    )
    .await
    .unwrap() else {
        panic!("current space admin was denied");
    };
    assert_eq!(writer.row().name, "Latest");
    assert!(!writer.can_customize().await.unwrap());
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn space_writer_waits_for_publication_queue_before_locking_space() {
    let pool = crate::test_support::pool().await;
    space(&pool, "queue-order", "public").await;
    let (id, hash) = actor(&pool, "queue-order-writer", crate::users::Role::Admin).await;
    let mut publication = pool.begin().await.unwrap();
    crate::sidebars::lock_queue(&mut publication).await.unwrap();

    let entered = tokio::time::timeout(
        std::time::Duration::from_millis(200),
        begin_authorized_write(
            &pool,
            GrantActor::Personal {
                user_id: id,
                presenting_hash: &hash,
            },
            "queue-order",
        ),
    )
    .await;
    assert!(
        entered.is_err(),
        "a space writer must wait for the publication queue lock"
    );
    publication.commit().await.unwrap();

    let BeginSpaceWrite::Granted(writer) = begin_authorized_write(
        &pool,
        GrantActor::Personal {
            user_id: id,
            presenting_hash: &hash,
        },
        "queue-order",
    )
    .await
    .unwrap() else {
        panic!("writer lost authority after the publication finished");
    };
    let mut row = writer.row().clone();
    row.name = "After publication".into();
    writer
        .save(&row, ThemeChange::Unchanged, None)
        .await
        .unwrap();
    assert_eq!(
        crate::spaces::get(&pool, "queue-order")
            .await
            .unwrap()
            .unwrap()
            .name,
        "After publication"
    );
}

/// One public file of `proof` and private files of which a save may switch
/// `draft.png` and `sketch.png`. The upload of `uploading.png` runs as long as
/// the result is kept, and that of `stopped.png` ended with an earlier server.
async fn files(pool: &crate::Pool, visibility: &str) -> crate::media::uploads::Claim {
    space(pool, "proof", visibility).await;
    space(pool, "proofs", "private").await;
    let mut upload = None;
    for filename in PRIVATE_FILES.into_iter().chain(["proof/open.png"]) {
        let row = crate::media::MediaRow {
            filename: filename.into(),
            content_type: "image/png".into(),
            size: 1,
            sha256: format!("sha-{filename}"),
            uploaded_at: 1,
            uploaded_by: None,
            backend: "disk".into(),
            is_private: filename != "proof/open.png",
            probe_json: None,
        };
        if filename == "proof/uploading.png" {
            let started = crate::media::uploads::reserve(pool, &row, None, true).await;
            upload = Some(started.unwrap().unwrap().0);
        } else {
            crate::media::upsert(pool, &row).await.unwrap();
        }
    }
    for (filename, pending, verified, own_versions_only) in [
        ("proof/sketch.png", false, true, true),
        ("proof/moving.png", true, true, true),
        ("proof/stopped.png", true, false, true),
        ("proof/failed.png", false, false, true),
        ("proof/reused.png", false, true, false),
    ] {
        sqlx::query(crate::sq(
            "INSERT INTO media_uploads
             (filename, token, pending, verified, retain_authority, own_versions_only)
             VALUES ($1, $1, $2, $3, TRUE, $4)",
        ))
        .bind(filename)
        .bind(pending)
        .bind(verified)
        .bind(own_versions_only)
        .execute(pool)
        .await
        .unwrap();
    }
    upload.unwrap()
}

async fn private_files(pool: &crate::Pool) -> Vec<String> {
    let mut files: Vec<String> = sqlx::query_scalar(crate::sq(
        "SELECT filename FROM media WHERE is_private = TRUE",
    ))
    .fetch_all(pool)
    .await
    .unwrap();
    // The databases order punctuation differently.
    files.sort();
    files
}

/// Every private file before anything is made public. The ones named like a
/// hidden file, with a backslash or in a second folder belong to their
/// uploader, not to `proof`.
const PRIVATE_FILES: [&str; 12] = [
    "loose.png",
    "proof/.draft.png",
    "proof/2026/draft.png",
    "proof/draft.png",
    "proof/failed.png",
    "proof/moving.png",
    "proof/old\\draft.png",
    "proof/reused.png",
    "proof/sketch.png",
    "proof/stopped.png",
    "proof/uploading.png",
    "proofs/draft.png",
];

async fn writer(pool: &crate::Pool, id: i64, hash: &str) -> SpaceWrite {
    let actor = GrantActor::Personal {
        user_id: id,
        presenting_hash: hash,
    };
    match begin_authorized_write(pool, actor, "proof").await.unwrap() {
        BeginSpaceWrite::Granted(writer) => writer,
        _ => panic!("the account may not save the space"),
    }
}

fn with_visibility(writer: &SpaceWrite, visibility: SpaceVisibility) -> SpaceRow {
    let mut row = writer.row().clone();
    row.visibility = visibility;
    row
}

#[tokio::test]
async fn a_save_makes_the_private_files_of_the_space_public() {
    let pool = crate::test_support::pool().await;
    let _upload = files(&pool, "private").await;
    let count = async || crate::media::count_private_in_space(&pool, "proof").await;
    assert_eq!(count().await.unwrap(), 5);
    let (id, hash) = actor(&pool, "space-owner", crate::users::Role::User).await;
    crate::permissions::set(&pool, id, "proof", "space-admin")
        .await
        .unwrap();
    let mut writer = writer(&pool, id, &hash).await;
    assert!(writer.make_files_public());
    let row = with_visibility(&writer, SpaceVisibility::Unlisted);
    let left = writer
        .save(&row, ThemeChange::Unchanged, Some(id))
        .await
        .unwrap();
    assert_eq!(left, Some(3));
    let made = ["proof/draft.png", "proof/sketch.png"];
    let expected = PRIVATE_FILES
        .into_iter()
        .filter(|name| !made.contains(name));
    assert_eq!(private_files(&pool).await, expected.collect::<Vec<_>>());
    assert_eq!(count().await.unwrap(), 3);
    let audit = crate::audit::list(&pool, 1, 0).await.unwrap();
    assert_eq!(
        audit[0].detail.as_deref(),
        Some("Made 2 files public, 3 files stay private")
    );
}

/// A file named after such a space belongs to its uploader.
#[tokio::test]
async fn the_files_named_after_a_space_with_a_dot_stay_private() {
    let pool = crate::test_support::pool().await;
    let _upload = files(&pool, "private").await;
    for sql in [
        "UPDATE media SET filename = 'pro.of/draft.png' WHERE filename = 'proof/draft.png'",
        "UPDATE spaces SET slug = 'pro.of' WHERE slug = 'proof'",
    ] {
        sqlx::query(crate::sq(sql)).execute(&pool).await.unwrap();
    }
    let count = crate::media::count_private_in_space(&pool, "pro.of").await;
    assert_eq!(count.unwrap(), 0);
    let mut tx = crate::begin_write(&pool).await.unwrap();
    let made = crate::media::make_public_in_space(&mut tx, "pro.of").await;
    assert_eq!(made.unwrap(), 0);
}

#[tokio::test]
async fn a_save_without_its_audit_entry_changes_neither_the_space_nor_its_files() {
    let pool = crate::test_support::pool().await;
    let _upload = files(&pool, "private").await;
    let (id, hash) = actor(&pool, "space-owner", crate::users::Role::User).await;
    crate::permissions::set(&pool, id, "proof", "space-admin")
        .await
        .unwrap();
    crate::test_support::reject_write(&pool, "audit_log", "INSERT").await;
    let mut writer = writer(&pool, id, &hash).await;
    assert!(writer.make_files_public());
    let row = with_visibility(&writer, SpaceVisibility::Public);
    writer
        .save(&row, ThemeChange::Unchanged, Some(id))
        .await
        .unwrap_err();
    assert_eq!(private_files(&pool).await, PRIVATE_FILES);
    let saved = crate::spaces::get(&pool, "proof").await.unwrap().unwrap();
    assert_eq!(saved.visibility, SpaceVisibility::Private);
}

#[tokio::test]
async fn a_save_that_does_not_ask_leaves_the_files_private() {
    let pool = crate::test_support::pool().await;
    let _upload = files(&pool, "private").await;
    let (id, hash) = actor(&pool, "space-owner", crate::users::Role::User).await;
    crate::permissions::set(&pool, id, "proof", "space-admin")
        .await
        .unwrap();
    let writer = writer(&pool, id, &hash).await;
    let row = with_visibility(&writer, SpaceVisibility::Public);
    let left = writer
        .save(&row, ThemeChange::Unchanged, Some(id))
        .await
        .unwrap();
    assert_eq!(left, None);
    assert_eq!(private_files(&pool).await, PRIVATE_FILES);
}

#[tokio::test]
async fn only_a_role_that_writes_in_the_space_makes_its_files_public() {
    let pool = crate::test_support::pool().await;
    let _upload = files(&pool, "unlisted").await;
    let (id, hash) = actor(&pool, "site-owner", crate::users::Role::Admin).await;
    for (role, allowed) in [
        (None, false),
        (Some("reader"), false),
        (Some("author"), true),
        (Some("editor"), true),
        (Some("space-admin"), true),
    ] {
        if let Some(role) = role {
            crate::permissions::set(&pool, id, "proof", role)
                .await
                .unwrap();
        }
        let mut writer = writer(&pool, id, &hash).await;
        assert_eq!(writer.make_files_public(), allowed, "{role:?}");
        if !allowed {
            let row = with_visibility(&writer, SpaceVisibility::Public);
            writer
                .save(&row, ThemeChange::Unchanged, Some(id))
                .await
                .unwrap();
        }
    }
    let BeginSpaceWrite::Granted(mut writer) =
        begin_authorized_write(&pool, GrantActor::GlobalToken, "proof")
            .await
            .unwrap()
    else {
        panic!("the global token may not save the space");
    };
    assert!(!writer.make_files_public());
    drop(writer);
    assert_eq!(private_files(&pool).await, PRIVATE_FILES);
}

#[tokio::test]
async fn the_files_of_a_space_that_stays_private_are_not_made_public() {
    let pool = crate::test_support::pool().await;
    let _upload = files(&pool, "private").await;
    let (id, hash) = actor(&pool, "space-owner", crate::users::Role::User).await;
    crate::permissions::set(&pool, id, "proof", "space-admin")
        .await
        .unwrap();
    let mut writer = writer(&pool, id, &hash).await;
    assert!(writer.make_files_public());
    let mut row = with_visibility(&writer, SpaceVisibility::Private);
    row.name = "Changed".into();
    writer
        .save(&row, ThemeChange::Unchanged, Some(id))
        .await
        .unwrap_err();
    assert_eq!(private_files(&pool).await, PRIVATE_FILES);
    let saved = crate::spaces::get(&pool, "proof").await.unwrap().unwrap();
    assert_eq!(saved.name, "Original");
}
