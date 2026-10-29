//! Final content-write admission follows the presenting credential and grant.

use super::*;

async fn writer(pool: &Pool, name: &str, visibility: &str) -> (i64, String) {
    let user_id = crate::users::create(pool, name, "old", crate::users::Role::User)
        .await
        .unwrap();
    sqlx::query(sq(
        "INSERT INTO spaces (slug,name,visibility) VALUES ($1,$2,$3)",
    ))
    .bind(name)
    .bind(name)
    .bind(visibility)
    .execute(pool)
    .await
    .unwrap();
    crate::permissions::set(pool, user_id, name, "author")
        .await
        .unwrap();
    let token = format!("{name}-session");
    crate::sessions::create(pool, &token, user_id, 3600)
        .await
        .unwrap();
    (user_id, sakka_auth::sha256_hex(&token))
}

async fn status<'a>(
    pool: &'a Pool,
    user_id: i64,
    hash: &str,
    space: &str,
) -> BeginContentWrite<'a> {
    begin(
        pool,
        GrantActor::Personal {
            user_id,
            presenting_hash: hash,
        },
        space,
        None,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn current_writer_can_hold_mutation_through_commit() {
    let pool = crate::test_support::pool().await;
    let (user_id, hash) = writer(&pool, "active-content", "public").await;
    let BeginContentWrite::Granted(tx) = status(&pool, user_id, &hash, "active-content").await
    else {
        panic!("current writer must be admitted");
    };
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn revoked_session_and_personal_token_cannot_write() {
    let pool = crate::test_support::pool().await;
    let (user_id, session_hash) = writer(&pool, "revoked-content", "public").await;
    let token_hash = sakka_auth::sha256_hex("revoked-content-token");
    crate::api_tokens::create(&pool, user_id, "content", &token_hash, "user", None)
        .await
        .unwrap();
    crate::users::update_password_by_id(&pool, user_id, "new")
        .await
        .unwrap();
    for hash in [&session_hash, &token_hash] {
        assert!(matches!(
            status(&pool, user_id, hash, "revoked-content").await,
            BeginContentWrite::CredentialRevoked
        ));
    }
}

#[tokio::test]
async fn removed_writer_grant_cannot_write() {
    let pool = crate::test_support::pool().await;
    let (user_id, hash) = writer(&pool, "removed-content", "public").await;
    crate::permissions::delete(&pool, user_id, "removed-content")
        .await
        .unwrap();
    assert!(matches!(
        status(&pool, user_id, &hash, "removed-content").await,
        BeginContentWrite::ScopeDenied(ref denied) if denied == "removed-content"
    ));
}

#[tokio::test]
async fn private_space_without_grant_is_hidden() {
    let pool = crate::test_support::pool().await;
    let (user_id, hash) = writer(&pool, "private-content", "private").await;
    crate::permissions::delete(&pool, user_id, "private-content")
        .await
        .unwrap();
    assert!(matches!(
        status(&pool, user_id, &hash, "private-content").await,
        BeginContentWrite::ScopeHidden
    ));
}

#[tokio::test]
async fn post_update_requires_current_author() {
    let pool = crate::test_support::pool().await;
    let (user_id, hash) = writer(&pool, "author-content", "public").await;
    let other_id = crate::users::create(&pool, "other-author", "old", crate::users::Role::User)
        .await
        .unwrap();
    sqlx::query(sq(
        "INSERT INTO posts (space,category,slug,title,date,tags,content_type,author_id,file_mtime)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,0)",
    ))
    .bind("author-content")
    .bind("general")
    .bind("owned")
    .bind("Owned")
    .bind("2026-01-01")
    .bind("[]")
    .bind("post")
    .bind(other_id)
    .execute(&pool)
    .await
    .unwrap();
    assert!(matches!(
        begin(
            &pool,
            GrantActor::Personal {
                user_id,
                presenting_hash: &hash,
            },
            "author-content",
            Some(("general", "owned")),
        )
        .await
        .unwrap(),
        BeginContentWrite::NotOwner
    ));
}

#[tokio::test]
async fn cross_space_write_requires_both_current_grants() {
    let pool = crate::test_support::pool().await;
    let (user_id, hash) = writer(&pool, "move-source", "public").await;
    writer(&pool, "move-target", "public").await;
    crate::permissions::set(&pool, user_id, "move-target", "author")
        .await
        .unwrap();
    let actor = GrantActor::Personal {
        user_id,
        presenting_hash: &hash,
    };
    let BeginContentWrite::Granted(tx) =
        begin_for_spaces(&pool, actor, "move-source", Some("move-target"), None)
            .await
            .unwrap()
    else {
        panic!("writer in both spaces must be admitted");
    };
    tx.commit().await.unwrap();
    crate::permissions::delete(&pool, user_id, "move-target")
        .await
        .unwrap();
    assert!(matches!(
        begin_for_spaces(&pool, actor, "move-source", Some("move-target"), None)
            .await
            .unwrap(),
        BeginContentWrite::ScopeDenied(ref denied) if denied == "move-target"
    ));
    crate::permissions::set(&pool, user_id, "move-target", "author")
        .await
        .unwrap();
    crate::users::update_password_by_id(&pool, user_id, "new")
        .await
        .unwrap();
    assert!(matches!(
        begin_for_spaces(&pool, actor, "move-source", Some("move-target"), None)
            .await
            .unwrap(),
        BeginContentWrite::CredentialRevoked
    ));
}

#[tokio::test]
async fn same_space_relocation_checks_one_current_grant() {
    let pool = crate::test_support::pool().await;
    let (user_id, hash) = writer(&pool, "same-space-move", "public").await;
    let BeginContentWrite::Granted(tx) = begin_for_spaces(
        &pool,
        GrantActor::Personal {
            user_id,
            presenting_hash: &hash,
        },
        "same-space-move",
        Some("same-space-move"),
        None,
    )
    .await
    .unwrap() else {
        panic!("same-space relocation must retain write access");
    };
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn hidden_private_destination_is_not_disclosed() {
    let pool = crate::test_support::pool().await;
    let (user_id, hash) = writer(&pool, "private-move-source", "public").await;
    writer(&pool, "private-move-target", "private").await;
    assert!(matches!(
        begin_for_spaces(
            &pool,
            GrantActor::Personal {
                user_id,
                presenting_hash: &hash,
            },
            "private-move-source",
            Some("private-move-target"),
            None,
        )
        .await
        .unwrap(),
        BeginContentWrite::ScopeHidden
    ));
}
