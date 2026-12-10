use super::*;
use crate::test_support::{cleanup, pool};
use crate::users::Role;

async fn fixture() -> (crate::Pool, i64) {
    let p = pool().await;
    sqlx::query(
        "INSERT INTO spaces(slug,name,visibility) VALUES('open','Open','public'),('link','Link','unlisted'),('closed','Closed','private')",
    )
    .execute(&p)
    .await
    .unwrap();
    let user = crate::users::create(&p, "writer", "test", Role::User)
        .await
        .unwrap();
    (p, user)
}

#[tokio::test]
async fn space_grant_hides_private_and_missing_spaces() {
    let (p, user) = fixture().await;
    let mut tx = p.begin().await.unwrap();
    for space in ["closed", "no-such-space"] {
        assert!(matches!(
            space_grant(&mut tx, user, space).await,
            Err(GrantError::Hidden)
        ));
    }
    tx.rollback().await.unwrap();
    cleanup(p).await;
}

#[tokio::test]
async fn space_grant_denies_in_public_and_unlisted_spaces() {
    let (p, user) = fixture().await;
    let mut tx = p.begin().await.unwrap();
    for space in ["open", "link"] {
        assert!(matches!(
            space_grant(&mut tx, user, space).await,
            Err(GrantError::Denied)
        ));
    }
    tx.rollback().await.unwrap();
    cleanup(p).await;
}

#[tokio::test]
async fn space_grant_returns_the_row_even_in_a_private_space() {
    let (p, user) = fixture().await;
    crate::permissions::set(&p, user, "closed", "reader")
        .await
        .unwrap();
    let mut tx = p.begin().await.unwrap();
    let grant = space_grant(&mut tx, user, "closed").await.ok().unwrap();
    assert!(!grant.can_write());
    assert!(!grant.is_space_admin());
    assert!(grant.is_blog());
    assert!(grant.owns_or_admin(user, Some(user)));
    assert!(!grant.owns_or_admin(user, Some(user + 1)));
    assert!(!grant.owns_or_admin(user, None));
    tx.rollback().await.unwrap();
    cleanup(p).await;
}

#[tokio::test]
async fn space_grant_reads_site_and_space_roles() {
    let (p, _) = fixture().await;
    let admin = crate::users::create(&p, "site-admin", "test", Role::Admin)
        .await
        .unwrap();
    crate::permissions::set(&p, admin, "open", "space-admin")
        .await
        .unwrap();
    sqlx::query("UPDATE spaces SET space_type='wiki' WHERE slug='open'")
        .execute(&p)
        .await
        .unwrap();
    let mut tx = p.begin().await.unwrap();
    let grant = space_grant(&mut tx, admin, "open").await.ok().unwrap();
    assert!(grant.can_write());
    assert!(grant.is_space_admin());
    assert!(!grant.is_blog());
    assert!(grant.owns_or_admin(admin, Some(admin + 1)));
    assert!(!grant.may_write_post(admin, Some(admin)));
    tx.rollback().await.unwrap();
    cleanup(p).await;
}

async fn held(p: &crate::Pool, actor: GrantActor<'_>) -> Result<i64, GrantError> {
    let mut tx = crate::begin_write(p).await.unwrap();
    let result = WriteActor::hold(&mut tx, actor)
        .await
        .map(|actor| actor.user_id());
    drop(tx);
    result
}

fn presenting(user_id: i64, hash: &str) -> GrantActor<'_> {
    GrantActor::Personal {
        user_id,
        presenting_hash: hash,
    }
}

#[tokio::test]
async fn hold_refuses_expired_session() {
    let (p, user) = fixture().await;
    crate::sessions::create(&p, "live", user, 3600)
        .await
        .unwrap();
    crate::sessions::create(&p, "expired", user, -60)
        .await
        .unwrap();
    let live = sakka_auth::sha256_hex("live");
    let expired = sakka_auth::sha256_hex("expired");
    assert!(matches!(held(&p, presenting(user, &live)).await, Ok(id) if id == user));
    assert!(matches!(
        held(&p, presenting(user, &expired)).await,
        Err(GrantError::CredentialRevoked)
    ));
    cleanup(p).await;
}

#[tokio::test]
async fn hold_refuses_another_users_hash() {
    let (p, user) = fixture().await;
    let other = crate::users::create(&p, "other", "test", Role::User)
        .await
        .unwrap();
    crate::sessions::create(&p, "theirs", other, 3600)
        .await
        .unwrap();
    let theirs = sakka_auth::sha256_hex("theirs");
    assert!(matches!(held(&p, presenting(other, &theirs)).await, Ok(id) if id == other));
    assert!(matches!(
        held(&p, presenting(user, &theirs)).await,
        Err(GrantError::CredentialRevoked)
    ));
    cleanup(p).await;
}

#[tokio::test]
async fn hold_refuses_deleted_user() {
    let (p, user) = fixture().await;
    crate::sessions::create(&p, "gone", user, 3600)
        .await
        .unwrap();
    let gone = sakka_auth::sha256_hex("gone");
    sqlx::query(sq("DELETE FROM users WHERE id=$1"))
        .bind(user)
        .execute(&p)
        .await
        .unwrap();
    assert!(matches!(
        held(&p, presenting(user, &gone)).await,
        Err(GrantError::CredentialRevoked)
    ));
    cleanup(p).await;
}

#[tokio::test]
async fn hold_gives_global_token_user_zero() {
    let (p, _) = fixture().await;
    assert!(matches!(held(&p, GrantActor::GlobalToken).await, Ok(0)));
    cleanup(p).await;
}

#[tokio::test]
async fn an_unlocked_site_wide_check_gives_the_locked_answers() {
    let (p, user) = fixture().await;
    let admin = crate::users::create(&p, "site-admin", "test", Role::Admin)
        .await
        .unwrap();
    let gone = crate::users::create(&p, "gone-admin", "test", Role::Admin)
        .await
        .unwrap();
    for (token, id) in [("writer", user), ("admin", admin), ("gone", gone)] {
        crate::sessions::create(&p, token, id, 3600).await.unwrap();
    }
    sqlx::query(sq("DELETE FROM users WHERE id=$1"))
        .bind(gone)
        .execute(&p)
        .await
        .unwrap();
    let writer_hash = sakka_auth::sha256_hex("writer");
    let admin_hash = sakka_auth::sha256_hex("admin");
    let gone_hash = sakka_auth::sha256_hex("gone");
    let revoked_hash = sakka_auth::sha256_hex("never-issued");

    for (actor, expected) in [
        (GrantActor::GlobalToken, GrantStatus::Current),
        (presenting(admin, &admin_hash), GrantStatus::Current),
        (
            presenting(user, &writer_hash),
            GrantStatus::AuthorityRevoked,
        ),
        (
            presenting(admin, &revoked_hash),
            GrantStatus::CredentialRevoked,
        ),
        (presenting(gone, &gone_hash), GrantStatus::CredentialRevoked),
    ] {
        assert_eq!(current_unlocked(&p, actor).await.unwrap(), expected);
        let mut tx = p.begin().await.unwrap();
        assert_eq!(current(&mut tx, actor, None).await.unwrap(), expected);
        tx.rollback().await.unwrap();
    }
    cleanup(p).await;
}
