use super::*;
use crate::grant_authority::GrantActor;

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
