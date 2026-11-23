use super::*;
use crate::test_support::pool as test_database;
use crate::users::Role;

const PUBLIC: &str = "authorized-public";
const PRIVATE: &str = "authorized-private";

/// A user with a personal token; returns the id and the token hash.
async fn user_with_token(pool: &Pool, name: &str, role: Role) -> (i64, String) {
    let id = crate::users::create(pool, name, "$2b$hash", role)
        .await
        .unwrap();
    let hash = sakka_auth::sha256_hex(name);
    crate::api_tokens::create(pool, id, name, &hash, "user", None)
        .await
        .unwrap();
    (id, hash)
}

async fn seed_spaces(pool: &Pool) {
    for (slug, visibility) in [(PUBLIC, "public"), (PRIVATE, "private")] {
        sqlx::query(sq(
            "INSERT INTO spaces (slug,name,visibility) VALUES ($1,$1,$2)",
        ))
        .bind(slug)
        .bind(visibility)
        .execute(pool)
        .await
        .unwrap();
    }
}

/// Change the stored role without the role-change path, which also deletes
/// the user's sessions and tokens, so the credential stays current.
async fn set_role(pool: &Pool, user_id: i64, role: &str) {
    sqlx::query(sq("UPDATE users SET role=$1 WHERE id=$2"))
        .bind(role)
        .bind(user_id)
        .execute(pool)
        .await
        .unwrap();
}

fn personal(user_id: i64, presenting_hash: &str) -> GrantActor<'_> {
    GrantActor::Personal {
        user_id,
        presenting_hash,
    }
}

/// The outcome of `begin` as a name, dropping a granted transaction.
async fn outcome(pool: &Pool, actor: GrantActor<'_>, scope: Scope<'_>) -> &'static str {
    match begin(pool, actor, scope).await.unwrap() {
        Begin::Granted(_) => "granted",
        Begin::CredentialRevoked => "credential revoked",
        Begin::AuthorityRevoked => "authority revoked",
        Begin::Hidden => "hidden",
    }
}

#[tokio::test]
async fn credential_scope_needs_only_a_current_credential() {
    let pool = test_database().await;
    let (id, hash) = user_with_token(&pool, "authorized-credential", Role::User).await;
    assert_eq!(
        outcome(&pool, personal(id, &hash), Scope::Credential).await,
        "granted"
    );
    assert_eq!(
        outcome(&pool, personal(id, "not-presented"), Scope::Credential).await,
        "credential revoked"
    );
    assert_eq!(
        outcome(&pool, GrantActor::GlobalToken, Scope::Credential).await,
        "authority revoked"
    );
}

#[tokio::test]
async fn admin_and_operator_scopes_follow_the_current_role_and_assignment() {
    let pool = test_database().await;
    let (admin, admin_hash) = user_with_token(&pool, "authorized-admin", Role::Admin).await;
    let (user, user_hash) = user_with_token(&pool, "authorized-user", Role::User).await;
    assert_eq!(
        outcome(&pool, personal(admin, &admin_hash), Scope::Admin).await,
        "granted"
    );
    assert_eq!(
        outcome(&pool, personal(user, &user_hash), Scope::Admin).await,
        "authority revoked"
    );
    assert_eq!(
        outcome(&pool, personal(admin, &admin_hash), Scope::Operator).await,
        "authority revoked"
    );
    crate::operators::grant(&pool, admin).await.unwrap();
    assert_eq!(
        outcome(&pool, personal(admin, &admin_hash), Scope::Operator).await,
        "granted"
    );
    assert_eq!(
        outcome(&pool, GrantActor::GlobalToken, Scope::Operator).await,
        "authority revoked"
    );
    set_role(&pool, admin, "user").await;
    assert_eq!(
        outcome(&pool, personal(admin, &admin_hash), Scope::Admin).await,
        "authority revoked"
    );
}

#[tokio::test]
async fn admin_of_space_needs_space_admin_only_in_a_private_space() {
    let pool = test_database().await;
    seed_spaces(&pool).await;
    let (admin, hash) = user_with_token(&pool, "authorized-space-site-admin", Role::Admin).await;
    let actor = personal(admin, &hash);
    assert_eq!(
        outcome(&pool, actor, Scope::AdminOfSpace(PUBLIC)).await,
        "granted"
    );
    assert_eq!(
        outcome(&pool, actor, Scope::AdminOfSpace(PRIVATE)).await,
        "hidden"
    );
    assert_eq!(
        outcome(&pool, actor, Scope::AdminOfSpace("missing")).await,
        "hidden"
    );
    crate::permissions::set(&pool, admin, PRIVATE, "space-admin")
        .await
        .unwrap();
    assert_eq!(
        outcome(&pool, actor, Scope::AdminOfSpace(PRIVATE)).await,
        "granted"
    );
    // A space-admin who lost the site role is refused before the space.
    set_role(&pool, admin, "user").await;
    assert_eq!(
        outcome(&pool, actor, Scope::AdminOfSpace(PRIVATE)).await,
        "authority revoked"
    );
}

#[tokio::test]
async fn space_scopes_follow_the_space_role() {
    let pool = test_database().await;
    seed_spaces(&pool).await;
    let (member, hash) = user_with_token(&pool, "authorized-space-member", Role::User).await;
    let actor = personal(member, &hash);
    assert_eq!(
        outcome(&pool, actor, Scope::SpaceWriter(PUBLIC)).await,
        "authority revoked"
    );
    assert_eq!(
        outcome(&pool, actor, Scope::SpaceWriter(PRIVATE)).await,
        "hidden"
    );
    assert_eq!(
        outcome(&pool, actor, Scope::SpaceAdmin(PRIVATE)).await,
        "hidden"
    );
    crate::permissions::set(&pool, member, PRIVATE, "author")
        .await
        .unwrap();
    assert_eq!(
        outcome(&pool, actor, Scope::SpaceWriter(PRIVATE)).await,
        "granted"
    );
    assert_eq!(
        outcome(&pool, actor, Scope::SpaceAdmin(PRIVATE)).await,
        "authority revoked"
    );
    crate::permissions::set(&pool, member, PRIVATE, "space-admin")
        .await
        .unwrap();
    assert_eq!(
        outcome(&pool, actor, Scope::SpaceAdmin(PRIVATE)).await,
        "granted"
    );
    assert_eq!(
        outcome(
            &pool,
            personal(member, "not-presented"),
            Scope::SpaceAdmin(PRIVATE)
        )
        .await,
        "credential revoked"
    );

    let (admin, admin_hash) = user_with_token(&pool, "authorized-space-admin", Role::Admin).await;
    let admin = personal(admin, &admin_hash);
    assert_eq!(
        outcome(&pool, admin, Scope::SpaceAdmin(PUBLIC)).await,
        "granted"
    );
    assert_eq!(
        outcome(&pool, admin, Scope::SpaceAdmin(PRIVATE)).await,
        "hidden"
    );
    assert_eq!(
        outcome(&pool, admin, Scope::SpaceWriter(PUBLIC)).await,
        "authority revoked"
    );
}

#[tokio::test]
async fn an_audit_row_commits_with_the_write_or_not_at_all() {
    let pool = test_database().await;
    let (admin, hash) = user_with_token(&pool, "authorized-audit", Role::Admin).await;
    let count = |pool: Pool| async move {
        sqlx::query_scalar::<_, i64>(sq(
            "SELECT COUNT(*) FROM audit_log WHERE action='authorized.test'",
        ))
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let Begin::Granted(mut write) = begin(&pool, personal(admin, &hash), Scope::Admin)
        .await
        .unwrap()
    else {
        panic!("current administrator denied");
    };
    assert_eq!(write.user_id(), Some(admin));
    write
        .audit("authorized.test", None, None, Some("dropped"))
        .await
        .unwrap();
    drop(write);
    assert_eq!(count(pool.clone()).await, 0);

    let Begin::Granted(mut write) = begin(&pool, personal(admin, &hash), Scope::Admin)
        .await
        .unwrap()
    else {
        panic!("current administrator denied");
    };
    write
        .audit("authorized.test", None, None, Some("committed"))
        .await
        .unwrap();
    write.commit().await.unwrap();
    assert_eq!(count(pool.clone()).await, 1);
}

#[tokio::test]
async fn role_change_waits_for_an_authorized_write() {
    let pool = test_database().await;
    let (admin, hash) = user_with_token(&pool, "authorized-held-admin", Role::Admin).await;
    // The last administrator cannot be demoted.
    user_with_token(&pool, "authorized-standing-admin", Role::Admin).await;
    let Begin::Granted(write) = begin(&pool, personal(admin, &hash), Scope::Admin)
        .await
        .unwrap()
    else {
        panic!("current administrator denied");
    };
    let other = pool.clone();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let mut demotion = tokio::spawn(async move {
        let _ = started_tx.send(());
        crate::users::update_role(&other, admin, Role::User).await
    });
    started_rx.await.unwrap();
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), &mut demotion)
            .await
            .is_err(),
        "role change completed while an authorized write was open"
    );
    write.commit().await.unwrap();
    assert!(demotion.await.unwrap().unwrap());
}
