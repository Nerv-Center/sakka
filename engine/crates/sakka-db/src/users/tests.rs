use super::*;
use crate::test_support::pool as test_database;

async fn make_user(pool: &Pool, username: &str) -> i64 {
    create(pool, username, "$2b$hash", Role::User)
        .await
        .unwrap()
}

#[tokio::test]
async fn test_create_and_find_by_id() {
    let pool = test_database().await;
    let id = make_user(&pool, "alice").await;
    let user = find_by_id(&pool, id)
        .await
        .unwrap()
        .expect("user must exist");
    assert_eq!(user.username, "alice");
    assert_eq!(user.role, "user");
    assert_eq!(user.password_hash, "$2b$hash");
}

#[tokio::test]
async fn test_find_by_username() {
    let pool = test_database().await;
    make_user(&pool, "bob").await;
    let user = find_by_username(&pool, "bob")
        .await
        .unwrap()
        .expect("must find bob");
    assert_eq!(user.username, "bob");
}

#[tokio::test]
async fn test_find_nonexistent_returns_none() {
    let pool = test_database().await;
    assert!(find_by_id(&pool, 999).await.unwrap().is_none());
    assert!(find_by_username(&pool, "ghost").await.unwrap().is_none());
}

#[tokio::test]
async fn test_duplicate_username_is_error() {
    let pool = test_database().await;
    make_user(&pool, "carol").await;
    // Duplicate username is rejected regardless of role
    let result = create(&pool, "carol", "$2b$hash2", Role::User).await;
    assert!(result.is_err(), "duplicate username must be rejected");
}

#[tokio::test]
async fn test_list_returns_all_in_insertion_order() {
    let pool = test_database().await;
    make_user(&pool, "alpha").await;
    make_user(&pool, "beta").await;
    make_user(&pool, "gamma").await;

    let users = list(&pool).await.unwrap();
    assert_eq!(users.len(), 3);
    assert_eq!(users[0].username, "alpha");
    assert_eq!(users[1].username, "beta");
    assert_eq!(users[2].username, "gamma");
}

#[tokio::test]
async fn test_update_role() {
    let pool = test_database().await;
    let id = make_user(&pool, "dave").await;
    update_role(&pool, id, Role::Admin).await.unwrap();

    let user = find_by_id(&pool, id).await.unwrap().unwrap();
    assert_eq!(user.role, "admin");
}

#[tokio::test]
async fn credential_role_change_revokes_existing_sessions() {
    let pool = test_database().await;
    let id = make_user(&pool, "promoted-session").await;
    crate::sessions::create(&pool, "before-promotion", id, 3600)
        .await
        .unwrap();
    update_role(&pool, id, Role::Admin).await.unwrap();
    assert_eq!(
        crate::sessions::find_for_user(&pool, "before-promotion")
            .await
            .unwrap(),
        None,
        "a pre-promotion session must not acquire admin privileges without fresh policy admission"
    );
}

#[tokio::test]
async fn credential_role_change_rolls_back_if_session_revocation_fails() {
    let pool = test_database().await;
    let id = make_user(&pool, "role-rollback").await;
    crate::sessions::create(&pool, "role-rollback-token", id, 3600)
        .await
        .unwrap();
    crate::test_support::reject_write(&pool, "sessions", "DELETE").await;
    let result = update_role(&pool, id, Role::Admin).await;
    let user = find_by_id(&pool, id).await.unwrap().unwrap();
    assert_eq!(
        user.role, "user",
        "role changed despite failed session revocation"
    );
    assert!(result.is_err());
    assert_eq!(
        crate::sessions::find_for_user(&pool, "role-rollback-token")
            .await
            .unwrap(),
        Some(id)
    );
}

#[tokio::test]
async fn credential_username_password_rolls_back_if_session_revocation_fails() {
    let pool = test_database().await;
    let id = make_user(&pool, "username-rollback").await;
    crate::sessions::create(&pool, "username-rollback-token", id, 3600)
        .await
        .unwrap();
    crate::test_support::reject_write(&pool, "sessions", "DELETE").await;
    let result = update_password(&pool, "username-rollback", "new-credential-hash").await;
    let user = find_by_id(&pool, id).await.unwrap().unwrap();
    assert_eq!(
        user.password_hash, "$2b$hash",
        "password changed despite failed session revocation"
    );
    assert!(result.is_err());
    assert_eq!(
        crate::sessions::find_for_user(&pool, "username-rollback-token")
            .await
            .unwrap(),
        Some(id)
    );
}

#[tokio::test]
async fn password_change_rolls_back_if_api_token_revocation_fails() {
    let pool = test_database().await;
    let id = make_user(&pool, "token-rollback").await;
    crate::sessions::create(&pool, "token-rollback-session", id, 3600)
        .await
        .unwrap();
    crate::api_tokens::create(&pool, id, "automation", "token-rollback-hash", "user", None)
        .await
        .unwrap();
    crate::test_support::reject_write(&pool, "api_tokens", "DELETE").await;

    let result = update_password(&pool, "token-rollback", "new-credential-hash").await;
    assert!(result.is_err());
    let user = find_by_id(&pool, id).await.unwrap().unwrap();
    assert_eq!(user.password_hash, "$2b$hash");
    assert_eq!(
        crate::sessions::find_for_user(&pool, "token-rollback-session")
            .await
            .unwrap(),
        Some(id)
    );
    assert!(
        crate::api_tokens::find_by_hash(&pool, "token-rollback-hash")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn test_delete_removes_user() {
    let pool = test_database().await;
    let id = make_user(&pool, "eve").await;
    delete(&pool, id).await.unwrap();
    assert!(find_by_id(&pool, id).await.unwrap().is_none());
}

#[tokio::test]
async fn test_delete_nonexistent_is_noop() {
    let pool = test_database().await;
    delete(&pool, 999).await.unwrap(); // must not error
}

/// SQL metacharacters in username must be stored and matched exactly.
#[tokio::test]
async fn test_sql_injection_in_username() {
    let pool = test_database().await;
    let injection = "'; DROP TABLE users; --";
    let id = create(&pool, injection, "$2b$hash", Role::User)
        .await
        .unwrap();

    // Table must survive and the user must be findable.
    let user = find_by_id(&pool, id)
        .await
        .unwrap()
        .expect("user must exist after injection");
    assert_eq!(user.username, injection);

    // A legitimately different username must not match.
    assert!(
        find_by_username(&pool, "legit-user")
            .await
            .unwrap()
            .is_none()
    );
}

/// Unicode in username must round-trip correctly.
#[tokio::test]
async fn test_unicode_username() {
    let pool = test_database().await;
    let username = "用户-🦀-المستخدم";
    let id = create(&pool, username, "$2b$hash", Role::User)
        .await
        .unwrap();
    let user = find_by_id(&pool, id).await.unwrap().unwrap();
    assert_eq!(user.username, username);
    assert_eq!(user.role, "user");

    // Partial match must not succeed.
    assert!(find_by_username(&pool, "用户").await.unwrap().is_none());
}

#[tokio::test]
async fn test_update_password() {
    let pool = test_database().await;
    let id = make_user(&pool, "grace").await;

    let updated = update_password(&pool, "grace", "$2b$newhash")
        .await
        .unwrap();
    assert!(updated);
    let user = find_by_id(&pool, id).await.unwrap().unwrap();
    assert_eq!(user.password_hash, "$2b$newhash");

    // Non-existent user returns false
    let not_found = update_password(&pool, "nobody", "$2b$x").await.unwrap();
    assert!(!not_found);
}

async fn password_change_rows(pool: &Pool, user_id: i64) -> i64 {
    sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM audit_log WHERE action = $1 AND user_id = $2",
    ))
    .bind(crate::audit::actions::PASSWORD_CHANGE)
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Change `id`'s own password under the credential write of a fresh token
/// of its own, committing when the change wins.
async fn change_own_password(pool: &Pool, id: i64, expected: &str, new: &str) -> bool {
    let hash = sakka_auth::sha256_hex(&sakka_auth::generate_token());
    crate::api_tokens::create(pool, id, "password", &hash, "user", None)
        .await
        .unwrap();
    let crate::authorized::Begin::Granted(mut write) = crate::authorized::begin(
        pool,
        crate::grant_authority::GrantActor::Personal {
            user_id: id,
            presenting_hash: &hash,
        },
        crate::authorized::Scope::Credential,
    )
    .await
    .unwrap() else {
        panic!("the user's own token opens a credential write");
    };
    let replaced = update_password_if_current(&mut write, expected, new)
        .await
        .unwrap();
    if replaced {
        write.commit().await.unwrap();
    }
    replaced
}

/// A verified password change writes its audit row in its own transaction:
/// the row exists when the change returns, and a change that lost to
/// another credential change writes none.
#[tokio::test]
async fn password_change_writes_its_audit_row_in_the_same_transaction() {
    let pool = test_database().await;
    let id = make_user(&pool, "heidi").await;

    assert!(change_own_password(&pool, id, "$2b$hash", "$2b$second").await);
    assert_eq!(password_change_rows(&pool, id).await, 1);

    assert!(!change_own_password(&pool, id, "$2b$hash", "$2b$third").await);
    assert_eq!(password_change_rows(&pool, id).await, 1);
}

/// Role enum Display must produce the column string exactly.
#[tokio::test]
async fn test_role_display() {
    assert_eq!(Role::Admin.as_str(), "admin");
    assert_eq!(Role::User.as_str(), "user");
    assert_eq!(Role::Admin.to_string(), "admin");
    assert_eq!(Role::User.to_string(), "user");
}

/// created_at and updated_at are set on create; updated_at advances on role change.
#[tokio::test]
async fn test_timestamps() {
    let pool = test_database().await;
    let before = sakka_content::dates::now_seconds();
    let id = make_user(&pool, "frank").await;
    let after = sakka_content::dates::now_seconds();

    let user = find_by_id(&pool, id).await.unwrap().unwrap();
    assert!(user.created_at >= before && user.created_at <= after);
    assert!(user.updated_at >= before && user.updated_at <= after);

    // update_role must advance updated_at
    update_role(&pool, id, Role::Admin).await.unwrap();
    let updated = find_by_id(&pool, id).await.unwrap().unwrap();
    assert!(updated.updated_at >= user.updated_at);
}

// ── 2-tier role migration regression tests ───────────────────────────

/// Regression: the `role` column must only accept 'admin' and 'user' after
/// the 0015/0050 migration. Attempting to insert a legacy role string must
/// be rejected by the CHECK constraint.
#[tokio::test]
async fn regression_legacy_role_rejected_by_constraint() {
    let pool = test_database().await;

    // Attempt to bypass the Role enum and INSERT a legacy role string directly.
    let now = sakka_content::dates::now_seconds();
    for legacy_role in &["author", "editor", "moderator", "viewer"] {
        let result = sqlx::query(crate::sq(
            "INSERT INTO users (username, password_hash, role, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5)",
        ))
        .bind(format!("legacy-{legacy_role}"))
        .bind("$2b$hash")
        .bind(legacy_role)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await;

        let error = result.expect_err("legacy role must be rejected");
        assert_eq!(
            error.as_database_error().map(|error| error.kind()),
            Some(sqlx::error::ErrorKind::CheckViolation),
            "legacy role '{legacy_role}' must be rejected by the CHECK constraint: {error}"
        );
    }
}

/// Regression: 'user' is accepted as a valid role (new base role name).
#[tokio::test]
async fn regression_user_role_accepted() {
    let pool = test_database().await;
    let id = create(&pool, "newuser", "$2b$hash", Role::User)
        .await
        .unwrap();
    let user = find_by_id(&pool, id).await.unwrap().unwrap();
    assert_eq!(user.role, "user");
}

// ── Scalability regression tests ────────────────────────────────────

/// Scalability regression: `list()` returns ALL users with no
/// pagination — no limit/offset parameters. With thousands of users,
/// this loads the entire table into memory in one query.
///
/// After fix: `list()` will accept limit/offset for pagination.
#[tokio::test]
async fn scalability_list_returns_all_users_no_pagination() {
    let pool = test_database().await;

    for i in 0..50 {
        make_user(&pool, &format!("user_{i:03}")).await;
    }

    let all = list(&pool).await.unwrap();
    assert_eq!(all.len(), 50, "list() returns all 50 users — no LIMIT");
}

#[tokio::test]
async fn test_count_admins() {
    let pool = test_database().await;
    assert_eq!(count_admins(&pool).await.unwrap(), 0);

    let id1 = create(&pool, "admin1", "$2b$hash", Role::Admin)
        .await
        .unwrap();
    assert_eq!(count_admins(&pool).await.unwrap(), 1);

    let _id2 = create(&pool, "admin2", "$2b$hash", Role::Admin)
        .await
        .unwrap();
    assert_eq!(count_admins(&pool).await.unwrap(), 2);

    // Non-admin doesn't affect count
    make_user(&pool, "regular").await;
    assert_eq!(count_admins(&pool).await.unwrap(), 2);

    // Demoting an admin reduces the count
    update_role(&pool, id1, Role::User).await.unwrap();
    assert_eq!(count_admins(&pool).await.unwrap(), 1);
}

#[tokio::test]
async fn database_demotions_cannot_remove_every_administrator() {
    let pool = test_database().await;
    let a = create(&pool, "ctf-admin-a", "$2b$hash", Role::Admin)
        .await
        .unwrap();
    let b = create(&pool, "ctf-admin-b", "$2b$hash", Role::Admin)
        .await
        .unwrap();
    let (first, second) = tokio::join!(
        update_role(&pool, a, Role::User),
        update_role(&pool, b, Role::User),
    );
    eprintln!("direct concurrent demotions: {first:?} {second:?}");
    assert_eq!(count_admins(&pool).await.unwrap(), 1);
}

#[tokio::test]
async fn database_deletions_cannot_remove_every_administrator() {
    let pool = test_database().await;
    let a = create(&pool, "ctf-delete-admin-a", "$2b$hash", Role::Admin)
        .await
        .unwrap();
    let b = create(&pool, "ctf-delete-admin-b", "$2b$hash", Role::Admin)
        .await
        .unwrap();
    let (first, second) = tokio::join!(
        delete_preserving_admin(&pool, a),
        delete_preserving_admin(&pool, b),
    );
    assert_eq!(count_admins(&pool).await.unwrap(), 1);
    assert_eq!(
        [first.unwrap(), second.unwrap()]
            .iter()
            .filter(|v| matches!(v, PreservingDelete::Deleted(_)))
            .count(),
        1
    );
}

// ── Public contributions opt-in flag (migration 0054) ───────────────

#[tokio::test]
async fn public_contributions_defaults_to_false() {
    let pool = crate::test_support::pool().await;
    let uid = create(
        &pool,
        "alice",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        Role::Admin,
    )
    .await
    .unwrap();
    let row = find_by_id(&pool, uid).await.unwrap().expect("user exists");
    assert!(!row.public_contributions, "default must be opt-out");
}

#[tokio::test]
async fn set_public_contributions_toggles_value() {
    let pool = crate::test_support::pool().await;
    let uid = create(
        &pool,
        "alice",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        Role::Admin,
    )
    .await
    .unwrap();

    set_public_contributions(&pool, uid, true).await.unwrap();
    let row1 = find_by_id(&pool, uid).await.unwrap().unwrap();
    assert!(
        row1.public_contributions,
        "should be opted in after toggle on"
    );

    set_public_contributions(&pool, uid, false).await.unwrap();
    let row2 = find_by_id(&pool, uid).await.unwrap().unwrap();
    assert!(
        !row2.public_contributions,
        "should be opted out after toggle off"
    );
}

#[tokio::test]
async fn is_public_contributor_returns_false_for_missing_user() {
    let pool = crate::test_support::pool().await;
    assert!(
        !is_public_contributor(&pool, 9999).await.unwrap(),
        "missing user should return false (deny by default)"
    );
}

#[tokio::test]
async fn is_public_contributor_returns_true_after_opt_in() {
    let pool = crate::test_support::pool().await;
    let uid = create(
        &pool,
        "alice",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        Role::Admin,
    )
    .await
    .unwrap();
    assert!(
        !is_public_contributor(&pool, uid).await.unwrap(),
        "default false"
    );
    set_public_contributions(&pool, uid, true).await.unwrap();
    assert!(
        is_public_contributor(&pool, uid).await.unwrap(),
        "true after opt-in"
    );
}

/// The batched lookup must agree with N individual `is_public_contributor`
/// calls: it returns exactly the opted-in user ids, omitting opted-out and
/// missing ids (deny by default).  Locks the contract that replaces the
/// per-contributor N+1 in the post handlers.
#[tokio::test]
async fn public_contributor_ids_matches_per_user_check() {
    let pool = crate::test_support::pool().await;
    let opted_in_a = create(&pool, "in_a", "$2b$hash", Role::User).await.unwrap();
    let opted_in_b = create(&pool, "in_b", "$2b$hash", Role::User).await.unwrap();
    let opted_out_c = create(&pool, "out_c", "$2b$hash", Role::User)
        .await
        .unwrap();
    set_public_contributions(&pool, opted_in_a, true)
        .await
        .unwrap();
    set_public_contributions(&pool, opted_in_b, true)
        .await
        .unwrap();
    // opted_out_c left at default (false).

    let ids = [opted_in_a, opted_in_b, opted_out_c, 9999 /* missing */];
    let set = public_contributor_ids(&pool, &ids).await.unwrap();

    assert_eq!(set.len(), 2, "only the two opted-in users");
    assert!(set.contains(&opted_in_a));
    assert!(set.contains(&opted_in_b));
    assert!(!set.contains(&opted_out_c), "opted-out omitted");
    assert!(!set.contains(&9999), "missing user omitted");

    // Equivalence with the per-user check.
    for &id in &ids {
        assert_eq!(
            set.contains(&id),
            is_public_contributor(&pool, id).await.unwrap()
        );
    }
}

/// Empty input returns an empty set without issuing a query.
#[tokio::test]
async fn public_contributor_ids_empty_input() {
    let pool = crate::test_support::pool().await;
    assert!(public_contributor_ids(&pool, &[]).await.unwrap().is_empty());
}

// ── Display name (profile self-service) ─────────────────────────────

#[tokio::test]
async fn set_display_name_stores_value() {
    let pool = crate::test_support::pool().await;
    let uid = create(&pool, "alice", "$2b$hash", Role::User)
        .await
        .unwrap();
    set_display_name(&pool, uid, Some("Alice W."))
        .await
        .unwrap();
    let row = find_by_id(&pool, uid).await.unwrap().unwrap();
    assert_eq!(row.display_name.as_deref(), Some("Alice W."));
}

#[tokio::test]
async fn set_display_name_none_clears_to_null() {
    let pool = crate::test_support::pool().await;
    let uid = create(&pool, "alice", "$2b$hash", Role::User)
        .await
        .unwrap();
    set_display_name(&pool, uid, Some("Alice W."))
        .await
        .unwrap();
    set_display_name(&pool, uid, None).await.unwrap();
    let row = find_by_id(&pool, uid).await.unwrap().unwrap();
    assert_eq!(row.display_name, None);
}

#[tokio::test]
async fn set_display_name_defaults_to_null() {
    let pool = crate::test_support::pool().await;
    let uid = create(&pool, "alice", "$2b$hash", Role::User)
        .await
        .unwrap();
    let row = find_by_id(&pool, uid).await.unwrap().unwrap();
    assert_eq!(row.display_name, None, "no display name set at creation");
}
