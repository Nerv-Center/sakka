//! Database regressions for account access, retained content and admin coverage.

use super::*;
use crate::{
    grant_authority::GrantActor,
    media::upload_limits::{self, Allowance, AllowanceUpdate},
    test_support, totp,
};

async fn account(pool: &Pool, name: &str, role: Role) -> i64 {
    create(pool, name, "fixture-password-hash", role)
        .await
        .unwrap()
}

async fn session(pool: &Pool, id: i64, token: &str) -> String {
    test_support::create_session(pool, token, id, 3600)
        .await
        .unwrap();
    sakka_auth::sha256_hex(token)
}

async fn access_state(pool: &Pool, id: i64) -> (bool, i64) {
    sqlx::query_as(crate::sq(
        "SELECT disabled, access_revision FROM users WHERE id = $1",
    ))
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn account_access_revokes_credentials_and_retains_authorship() {
    let pool = test_support::pool().await;
    let admin = account(&pool, "admin", Role::Admin).await;
    let other_admin = account(&pool, "other-admin", Role::Admin).await;
    crate::operators::grant(&pool, admin).await.unwrap();
    let author = account(&pool, "writer", Role::User).await;
    let actor_hash = session(&pool, admin, "admin-session").await;
    let actor = GrantActor::Personal {
        user_id: admin,
        presenting_hash: &actor_hash,
    };
    let author_hash = session(&pool, author, "writer-session").await;
    let allowance = Allowance::Bytes(2 * upload_limits::MIN_ALLOWANCE_BYTES);
    assert_eq!(
        upload_limits::set_allowance_authorized(&pool, author, allowance, actor)
            .await
            .unwrap(),
        AllowanceUpdate::Applied {
            previous: Allowance::Default,
        }
    );
    let totp_fixture = "SYNTHETIC-ACCOUNT-ACCESS-TOTP";
    assert_eq!(
        totp::enroll_secret_if_credential_active(&pool, author, &author_hash, totp_fixture)
            .await
            .unwrap(),
        totp::TotpEnrollmentOutcome::Created
    );
    let personal_hash = sakka_auth::sha256_hex("writer-api-token");
    test_support::create_api_token(&pool, author, "personal", &personal_hash, "user", None)
        .await
        .unwrap();
    let other_hash = session(&pool, other_admin, "other-admin-session").await;
    super::content_delete_tests::seed_authored_post(&pool, "retained", author).await;
    set_display_name(&pool, author, Some("Writer's Name"))
        .await
        .unwrap();
    set_public_contributions(&pool, author, true).await.unwrap();
    crate::user_preferences::set(&pool, author, "theme", "dark")
        .await
        .unwrap();
    crate::permissions::set(&pool, author, "kept", "space-admin")
        .await
        .unwrap();
    assert_eq!(access_state(&pool, author).await, (false, 0));
    assert!(
        credential_active(&pool, author, &author_hash)
            .await
            .unwrap()
    );
    assert!(
        credential_active(&pool, author, &personal_hash)
            .await
            .unwrap()
    );

    assert_eq!(
        set_disabled_authorized(&pool, author, true, actor)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    let (disabled, revision) = access_state(&pool, author).await;
    assert!(disabled);
    assert!(revision > 0);
    assert_eq!(
        set_disabled_authorized(&pool, author, true, actor)
            .await
            .unwrap(),
        AccessUpdate::Unchanged
    );
    assert_eq!(access_state(&pool, author).await, (true, revision));
    assert_eq!(
        upload_limits::allowance(&pool, author).await.unwrap(),
        allowance
    );
    assert_eq!(
        totp::get_secret(&pool, author).await.unwrap().as_deref(),
        Some(totp_fixture)
    );
    let row = list_paginated(&pool, 10, 0)
        .await
        .unwrap()
        .into_iter()
        .find(|row| row.id == author)
        .unwrap();
    assert!(row.disabled);
    assert_eq!(row.role, "user");
    assert_eq!(row.display_name.as_deref(), Some("Writer's Name"));
    assert_eq!(row.password_hash, "fixture-password-hash");
    assert!(row.public_contributions);
    let post_author: Option<i64> =
        sqlx::query_scalar(crate::sq("SELECT author_id FROM posts WHERE slug = $1"))
            .bind("retained")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(post_author, Some(author));
    assert_eq!(
        crate::user_preferences::get(&pool, author, "theme")
            .await
            .unwrap()
            .as_deref(),
        Some("dark")
    );
    assert_eq!(
        crate::permissions::get(&pool, author, "kept")
            .await
            .unwrap()
            .unwrap()
            .role,
        "space-admin"
    );
    assert!(
        !credential_active(&pool, author, &author_hash)
            .await
            .unwrap()
    );
    assert!(
        test_support::api_token_by_hash(&pool, &personal_hash)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        credential_active(&pool, other_admin, &other_hash)
            .await
            .unwrap()
    );

    assert_eq!(
        set_disabled_authorized(&pool, other_admin, true, actor)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    let (_, other_revision) = access_state(&pool, other_admin).await;
    assert!(other_revision > revision);
    assert_eq!(
        delete_preserving_admin_authorized(&pool, other_admin, actor)
            .await
            .unwrap(),
        AuthorizedDelete::Deleted(Vec::new())
    );
    assert_eq!(
        set_disabled_authorized(&pool, author, false, actor)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    let (disabled, enabled_revision) = access_state(&pool, author).await;
    assert!(!disabled);
    assert!(enabled_revision > other_revision);
    assert_eq!(
        set_disabled_authorized(&pool, author, false, actor)
            .await
            .unwrap(),
        AccessUpdate::Unchanged
    );
    assert_eq!(access_state(&pool, author).await, (false, enabled_revision));
    assert_eq!(
        upload_limits::allowance(&pool, author).await.unwrap(),
        allowance
    );
    assert_eq!(
        totp::get_secret(&pool, author).await.unwrap().as_deref(),
        Some(totp_fixture)
    );
    assert!(
        !credential_active(&pool, author, &author_hash)
            .await
            .unwrap()
    );
    assert!(
        !credential_active(&pool, author, &personal_hash)
            .await
            .unwrap()
    );

    let events: Vec<(i64, String)> = sqlx::query_as(crate::sq(
        "SELECT account_id, action FROM audit_log
         WHERE resource_type = 'user' AND resource_id = $1 ORDER BY id",
    ))
    .bind(author.to_string())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        events,
        [
            (admin, "user.upload_allowance_change".into()),
            (admin, "user.disable".into()),
            (admin, "user.enable".into())
        ]
    );
}

async fn worker_token(pool: &Pool, owner: i64, raw: &str) -> String {
    let hash = sakka_auth::sha256_hex(raw);
    test_support::create_api_token(pool, owner, raw, &hash, "baitai", None)
        .await
        .unwrap();
    hash
}

async fn submit_key(pool: &Pool, owner: i64, hash: &str) {
    crate::baitai_api_keys::create_submit(
        pool,
        hash,
        hash,
        crate::baitai_api_keys::SubmitScope {
            owner_user_id: owner,
            spaces: &[],
            space_scope: crate::baitai_api_keys::SpaceScope::OwnerReadable,
            instance_media: true,
        },
    )
    .await
    .unwrap();
}

/// Whether the worker token and the submit key authenticate.
async fn machine_access(pool: &Pool, worker: &str, submit: &str) -> (bool, bool) {
    (
        crate::api_tokens::find_admin_baitai_by_hash(pool, worker)
            .await
            .unwrap()
            .is_some(),
        crate::baitai_api_keys::find_by_hash(pool, submit)
            .await
            .unwrap()
            .is_some(),
    )
}

#[tokio::test]
async fn disabling_an_admin_revokes_its_worker_tokens_and_submit_keys_for_good() {
    let pool = test_support::pool().await;
    let other = account(&pool, "other", Role::Admin).await;
    let target = account(&pool, "target", Role::Admin).await;
    let other_worker = worker_token(&pool, other, "other-worker").await;
    let target_worker = worker_token(&pool, target, "target-worker").await;
    submit_key(&pool, other, "other-submit").await;
    submit_key(&pool, target, "target-submit").await;
    assert_eq!(
        machine_access(&pool, &target_worker, "target-submit").await,
        (true, true)
    );

    for disabled in [true, false] {
        assert_eq!(
            set_disabled_authorized(&pool, target, disabled, GrantActor::GlobalToken)
                .await
                .unwrap(),
            AccessUpdate::Applied
        );
        assert_eq!(
            machine_access(&pool, &target_worker, "target-submit").await,
            (false, false),
            "disabled: {disabled}"
        );
        assert_eq!(
            machine_access(&pool, &other_worker, "other-submit").await,
            (true, true),
            "disabled: {disabled}"
        );
    }
    assert!(
        test_support::api_token_by_hash(&pool, &target_worker)
            .await
            .unwrap()
            .is_none()
    );
    let revoked: Vec<(String, bool)> =
        sqlx::query_as("SELECT key_hash, revoked FROM baitai_api_keys ORDER BY key_hash")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        revoked,
        [
            ("other-submit".to_string(), false),
            ("target-submit".to_string(), true)
        ]
    );
}

#[tokio::test]
async fn worker_tokens_and_submit_keys_need_an_enabled_owner() {
    let pool = test_support::pool().await;
    let owner = account(&pool, "owner", Role::Admin).await;
    let worker = worker_token(&pool, owner, "worker").await;
    submit_key(&pool, owner, "submit").await;
    assert_eq!(machine_access(&pool, &worker, "submit").await, (true, true));

    sqlx::query("UPDATE users SET disabled = TRUE")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        machine_access(&pool, &worker, "submit").await,
        (false, false)
    );
}

#[tokio::test]
async fn account_access_checks_current_authority_for_every_request() {
    let pool = test_support::pool().await;
    let admin = account(&pool, "admin", Role::Admin).await;
    let operator = account(&pool, "operator", Role::Admin).await;
    crate::operators::grant(&pool, operator).await.unwrap();
    let author = account(&pool, "writer", Role::User).await;
    let admin_hash = session(&pool, admin, "admin-session").await;
    let actor = GrantActor::Personal {
        user_id: admin,
        presenting_hash: &admin_hash,
    };

    for (target, disabled, expected) in [
        (admin, true, AccessUpdate::SelfDisable),
        (i64::MAX, true, AccessUpdate::NotFound),
        (operator, true, AccessUpdate::AuthorityRevoked),
        (operator, false, AccessUpdate::AuthorityRevoked),
    ] {
        assert_eq!(
            set_disabled_authorized(&pool, target, disabled, actor)
                .await
                .unwrap(),
            expected
        );
    }
    assert!(update_role(&pool, admin, Role::User).await.unwrap());
    assert_eq!(
        set_disabled_authorized(&pool, author, false, actor)
            .await
            .unwrap(),
        AccessUpdate::CredentialRevoked
    );
    let new_hash = session(&pool, admin, "former-admin-session").await;
    let former_admin = GrantActor::Personal {
        user_id: admin,
        presenting_hash: &new_hash,
    };
    assert_eq!(
        set_disabled_authorized(&pool, author, false, former_admin)
            .await
            .unwrap(),
        AccessUpdate::AuthorityRevoked
    );
}

#[tokio::test]
async fn account_access_allows_an_operator_to_disable_and_enable_another_operator() {
    let pool = test_support::pool().await;
    let admin = account(&pool, "acting-operator", Role::Admin).await;
    let target = account(&pool, "target-operator", Role::Admin).await;
    crate::operators::grant(&pool, admin).await.unwrap();
    crate::operators::grant(&pool, target).await.unwrap();
    let assignment_time = crate::operators::list(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|account| account.user_id == target)
        .unwrap()
        .assigned_at;
    assert!(crate::operators::has(&pool, target).await.unwrap());
    let hash = session(&pool, admin, "acting-operator-session").await;
    let actor = GrantActor::Personal {
        user_id: admin,
        presenting_hash: &hash,
    };

    for disabled in [true, false] {
        assert_eq!(
            set_disabled_authorized(&pool, target, disabled, actor)
                .await
                .unwrap(),
            AccessUpdate::Applied
        );
        assert_eq!(
            find_by_id(&pool, target).await.unwrap().unwrap().disabled,
            disabled
        );
        assert!(crate::operators::assigned(&pool, target).await.unwrap());
        let listed = crate::operators::list(&pool)
            .await
            .unwrap()
            .into_iter()
            .find(|account| account.user_id == target)
            .unwrap();
        assert_eq!(listed.assigned_at, assignment_time);
        assert_eq!(
            crate::operators::has(&pool, target).await.unwrap(),
            !disabled
        );
    }
}

#[tokio::test]
async fn account_access_preserves_the_last_enabled_admin_across_operations() {
    let pool = test_support::pool().await;
    let admin = account(&pool, "admin", Role::Admin).await;
    let inactive = account(&pool, "inactive", Role::Admin).await;
    let actor = GrantActor::GlobalToken;
    assert_eq!(
        set_disabled_authorized(&pool, inactive, true, actor)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    assert_eq!(count_admins(&pool).await.unwrap(), 1);
    assert_eq!(count(&pool).await.unwrap(), 2);
    assert_eq!(
        set_disabled_authorized(&pool, admin, true, actor)
            .await
            .unwrap(),
        AccessUpdate::LastAdmin
    );
    assert_eq!(
        update_role_authorized(&pool, admin, Role::User, actor)
            .await
            .unwrap(),
        AuthorizedRoleUpdate::LastAdmin
    );
    assert_eq!(
        delete_preserving_admin_authorized(&pool, admin, actor)
            .await
            .unwrap(),
        AuthorizedDelete::LastAdmin
    );
    assert!(!update_role(&pool, admin, Role::User).await.unwrap());
    assert_eq!(
        delete_preserving_admin(&pool, admin).await.unwrap(),
        PreservingDelete::LastAdmin
    );
    assert_eq!(
        set_disabled_authorized(&pool, inactive, false, actor)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    assert_eq!(count_admins(&pool).await.unwrap(), 2);
    assert_eq!(
        set_disabled_authorized(&pool, inactive, true, actor)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    assert!(update_role(&pool, inactive, Role::User).await.unwrap());
}

#[tokio::test]
async fn account_access_serializes_with_admin_role_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let pool = test_support::concurrent_pool(tmp.path()).await;
    let first = account(&pool, "first", Role::Admin).await;
    let second = account(&pool, "second", Role::Admin).await;
    let actor = GrantActor::GlobalToken;
    let (access, role) = tokio::time::timeout(test_support::HANG_LIMIT, async {
        tokio::join!(
            set_disabled_authorized(&pool, first, true, actor),
            update_role_authorized(&pool, second, Role::User, actor),
        )
    })
    .await
    .unwrap();
    assert!(matches!(
        (access.unwrap(), role.unwrap()),
        (AccessUpdate::Applied, AuthorizedRoleUpdate::LastAdmin)
            | (AccessUpdate::LastAdmin, AuthorizedRoleUpdate::Applied)
    ));
    assert_eq!(count_admins(&pool).await.unwrap(), 1);
    test_support::cleanup(pool).await;
}

#[tokio::test]
async fn account_access_rolls_back_if_logging_fails() {
    let pool = test_support::pool().await;
    account(&pool, "admin", Role::Admin).await;
    let author = account(&pool, "writer", Role::User).await;
    let hash = session(&pool, author, "writer-session").await;
    let personal_hash = sakka_auth::sha256_hex("writer-api-token");
    test_support::create_api_token(&pool, author, "personal", &personal_hash, "user", None)
        .await
        .unwrap();
    submit_key(&pool, author, "writer-submit").await;

    sqlx::query("ALTER TABLE audit_log RENAME TO inaccessible_audit_log")
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        set_disabled_authorized(&pool, author, true, GrantActor::GlobalToken)
            .await
            .is_err()
    );
    assert_eq!(access_state(&pool, author).await, (false, 0));
    assert!(credential_active(&pool, author, &hash).await.unwrap());
    assert!(
        credential_active(&pool, author, &personal_hash)
            .await
            .unwrap()
    );
    assert!(
        crate::baitai_api_keys::find_by_hash(&pool, "writer-submit")
            .await
            .unwrap()
            .is_some()
    );
    sqlx::query("ALTER TABLE inaccessible_audit_log RENAME TO audit_log")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        set_disabled_authorized(&pool, author, true, GrantActor::GlobalToken)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    assert_eq!(access_state(&pool, author).await, (true, 1));
}

#[tokio::test]
async fn account_access_upgrade_defaults_existing_accounts_to_enabled() {
    let pool = test_support::pool_at_version(134).await;
    let admin = account(&pool, "existing", Role::Admin).await;
    sqlx::query("INSERT INTO bootstrap_claim (id, claimed_at) VALUES (1, 0)")
        .execute(&pool)
        .await
        .unwrap();
    test_support::finish_migrations(&pool).await;
    assert_eq!(access_state(&pool, admin).await, (false, 0));
    let revision: i64 = sqlx::query_scalar("SELECT access_revision FROM bootstrap_claim")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(revision, 0);

    let empty = test_support::pool_at_version(134).await;
    test_support::finish_migrations(&empty).await;
    let claims: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bootstrap_claim")
        .fetch_one(&empty)
        .await
        .unwrap();
    assert_eq!(claims, 0);
}
