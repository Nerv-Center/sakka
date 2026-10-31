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
