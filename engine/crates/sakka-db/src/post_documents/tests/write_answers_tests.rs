//! What each managed post write answers when its authority check fails. A revoked
//! credential is 401, a lost grant in a readable space 403, a private space 404,
//! and a post another author owns 404.
use super::write_paths::*;
use super::*;

/// One prepared post per write, so a test can change the space once and then try them all.
async fn prepare_all(
    p: &crate::Pool,
    owner: &crate::test_support::TestWriter,
) -> Vec<(ManagedWrite, Target)> {
    let mut prepared = Vec::with_capacity(ALL_WRITES.len());
    for (index, write) in ALL_WRITES.into_iter().enumerate() {
        let target = prepare(p, owner, write, &format!("post-{index}")).await;
        prepared.push((write, target));
    }
    prepared
}

async fn set_visibility(p: &crate::Pool, visibility: &str) {
    sqlx::query(sq("UPDATE spaces SET visibility=$1 WHERE slug='news'"))
        .bind(visibility)
        .execute(p)
        .await
        .unwrap();
}

#[tokio::test]
async fn every_write_succeeds_for_the_post_owner() {
    let (p, owner) = admin_owner().await;
    for (write, target) in prepare_all(&p, &owner).await {
        let result = run(&p, owner.grant(), write, &target).await;
        assert!(result.is_ok(), "{write:?}: {result:?}");
    }
    cleanup(p).await;
}

#[tokio::test]
async fn revoked_credential_answers_revoked_on_every_write() {
    let (p, owner) = admin_owner().await;
    let prepared = prepare_all(&p, &owner).await;
    sqlx::query(sq("DELETE FROM sessions WHERE user_id=$1"))
        .bind(owner.user_id)
        .execute(&p)
        .await
        .unwrap();
    for (write, target) in prepared {
        let result = run(&p, owner.grant(), write, &target).await;
        assert!(
            matches!(result, Err(DocumentError::CredentialRevoked)),
            "{write:?}: {result:?}"
        );
    }
    cleanup(p).await;
}

#[tokio::test]
async fn lost_grant_answers_denied_in_a_readable_space_on_every_write() {
    let (p, owner) = admin_owner().await;
    let prepared = prepare_all(&p, &owner).await;
    set_visibility(&p, "public").await;
    crate::permissions::delete(&p, owner.user_id, "news")
        .await
        .unwrap();
    for (write, target) in prepared {
        let result = run(&p, owner.grant(), write, &target).await;
        assert!(
            matches!(result, Err(DocumentError::Denied)),
            "{write:?}: {result:?}"
        );
    }
    cleanup(p).await;
}

#[tokio::test]
async fn lost_grant_answers_missing_in_a_private_space_on_every_write() {
    let (p, owner) = admin_owner().await;
    let prepared = prepare_all(&p, &owner).await;
    set_visibility(&p, "private").await;
    crate::permissions::delete(&p, owner.user_id, "news")
        .await
        .unwrap();
    for (write, target) in prepared {
        let result = run(&p, owner.grant(), write, &target).await;
        assert!(
            matches!(result, Err(DocumentError::Missing)),
            "{write:?}: {result:?}"
        );
    }
    cleanup(p).await;
}

#[tokio::test]
async fn another_author_finds_no_post_on_every_write() {
    let (p, owner) = admin_owner().await;
    let prepared = prepare_all(&p, &owner).await;
    let other = crate::users::create(&p, "other-author", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, other, "news", "author")
        .await
        .unwrap();
    let other = crate::test_support::writer(&p, other).await;
    for (write, target) in prepared {
        let result = run(&p, other.grant(), write, &target).await;
        assert!(
            matches!(result, Err(DocumentError::Missing)),
            "{write:?}: {result:?}"
        );
    }
    cleanup(p).await;
}

#[tokio::test]
async fn non_blog_space_answers_by_store_on_every_write() {
    let (p, owner) = admin_owner().await;
    let prepared = prepare_all(&p, &owner).await;
    sqlx::query("UPDATE spaces SET space_type='wiki' WHERE slug='news'")
        .execute(&p)
        .await
        .unwrap();
    for (write, target) in prepared {
        let result = run(&p, owner.grant(), write, &target).await;
        if write.is_publication() {
            assert!(
                matches!(result, Err(DocumentError::Denied)),
                "{write:?}: {result:?}"
            );
        } else {
            assert!(
                matches!(result, Err(DocumentError::Invalid(_))),
                "{write:?}: {result:?}"
            );
        }
    }
    cleanup(p).await;
}

/// A tombstone answers before the grant check on the writes that do not take one,
/// so a caller with no grant cannot tell a deleted post from a live one it may not write.
#[tokio::test]
async fn tombstone_answers_missing_without_a_grant_on_writes_that_do_not_take_one() {
    let (p, owner) = admin_owner().await;
    let prepared = prepare_all(&p, &owner).await;
    for (write, target) in &prepared {
        if *write != ManagedWrite::Purge {
            tombstone_document(&p, owner.grant(), &target.post, "2")
                .await
                .unwrap();
        }
    }
    set_visibility(&p, "public").await;
    crate::permissions::delete(&p, owner.user_id, "news")
        .await
        .unwrap();
    for (write, target) in prepared {
        let result = run(&p, owner.grant(), write, &target).await;
        if write.takes_tombstones() {
            assert!(
                matches!(result, Err(DocumentError::Denied)),
                "{write:?}: {result:?}"
            );
        } else {
            assert!(
                matches!(result, Err(DocumentError::Missing)),
                "{write:?}: {result:?}"
            );
        }
    }
    cleanup(p).await;
}

#[tokio::test]
async fn unknown_post_answers_missing_on_every_write() {
    let (p, owner) = admin_owner().await;
    for (write, target) in prepare_all(&p, &owner).await {
        let result = run(&p, owner.grant(), write, &target.with_unknown_post()).await;
        assert!(
            matches!(result, Err(DocumentError::Missing)),
            "{write:?}: {result:?}"
        );
    }
    cleanup(p).await;
}
