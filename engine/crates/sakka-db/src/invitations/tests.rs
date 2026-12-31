//! Invitation creation, expiry and atomic redemption regression tests.

use super::*;
use crate::grant_authority::{GrantActor, GrantStatus};
use crate::test_support::pool as test_database;

mod identity_binding;
mod revocation;

async fn make_user(pool: &Pool) -> i64 {
    crate::users::create(pool, "inviter", "$2b$hash", crate::users::Role::Admin)
        .await
        .unwrap()
}

fn default_params(token_hash: &str) -> CreateParams<'_> {
    CreateParams {
        token_hash,
        email: None,
        role: "author",
        invited_by: None,
        issuer: crate::invitations::Issuer::GlobalToken,
        ttl_secs: 3600,
        identity_type: None,
        identity_value: None,
        scope_type: "site",
        scope_value: None,
        max_uses: 1,
        theme: None,
        message: None,
    }
}

#[tokio::test]
async fn authorized_update_checks_both_old_and_new_private_scopes() {
    let pool = test_database().await;
    sqlx::query(crate::sq(
        "INSERT INTO spaces (slug,name,visibility) VALUES ('invite-private','Private','private')",
    ))
    .execute(&pool)
    .await
    .unwrap();
    create(
        &pool,
        &CreateParams {
            role: "user",
            ..default_params("site-to-private-update")
        },
    )
    .await
    .unwrap();
    create(
        &pool,
        &CreateParams {
            role: "user",
            scope_type: "space",
            scope_value: Some("invite-private"),
            ..default_params("private-to-site-update")
        },
    )
    .await
    .unwrap();
    let from_site = UpdateParams {
        role: None,
        scope_type: Some("space".into()),
        scope_value: Some("invite-private".into()),
        max_uses: None,
        theme: None,
        message: None,
    };
    assert!(matches!(
        update_authorized(
            &pool,
            "site-to-private-update",
            &from_site,
            GrantActor::GlobalToken
        )
        .await
        .unwrap(),
        AuthorizedUpdate::AuthorityRevoked
    ));
    let from_private = UpdateParams {
        scope_type: Some("site".into()),
        scope_value: None,
        ..from_site
    };
    assert!(matches!(
        update_authorized(
            &pool,
            "private-to-site-update",
            &from_private,
            GrantActor::GlobalToken
        )
        .await
        .unwrap(),
        AuthorizedUpdate::AuthorityRevoked
    ));
    assert_eq!(
        find_by_token_hash(&pool, "site-to-private-update")
            .await
            .unwrap()
            .unwrap()
            .scope_type,
        "site"
    );
    assert_eq!(
        find_by_token_hash(&pool, "private-to-site-update")
            .await
            .unwrap()
            .unwrap()
            .scope_type,
        "space"
    );
}

#[tokio::test]
async fn active_personal_token_can_create_invitation() {
    let pool = test_database().await;
    let user_id = make_user(&pool).await;
    let presenting_hash = sakka_auth::sha256_hex("synthetic-active-personal-token");
    crate::api_tokens::create(
        &pool,
        user_id,
        "active-token",
        &presenting_hash,
        "user",
        None,
    )
    .await
    .unwrap();
    let params = CreateParams {
        role: "admin",
        invited_by: Some(user_id),
        issuer: crate::invitations::Issuer::User,
        ..default_params("synthetic-active-invitation")
    };
    assert_eq!(
        create_if_authorized(
            &pool,
            &params,
            GrantActor::Personal {
                user_id,
                presenting_hash: &presenting_hash
            },
            None
        )
        .await
        .unwrap(),
        GrantStatus::Current,
        "an active personal token must be able to create an invitation"
    );
    assert!(
        find_valid(&pool, params.token_hash)
            .await
            .unwrap()
            .is_some(),
        "the invitation must be durable"
    );
}

#[tokio::test]
async fn demoted_admin_cannot_finish_prior_invitation_with_personal_token() {
    let pool = test_database().await;
    let user_id = make_user(&pool).await;
    crate::users::create(
        &pool,
        "standing-admin",
        "$2b$hash",
        crate::users::Role::Admin,
    )
    .await
    .unwrap();
    let presenting_hash = sakka_auth::sha256_hex("synthetic-pre-demotion-token");
    crate::api_tokens::create(
        &pool,
        user_id,
        "pre-demotion-token",
        &presenting_hash,
        "user",
        None,
    )
    .await
    .unwrap();

    crate::users::update_role(&pool, user_id, crate::users::Role::User)
        .await
        .unwrap();
    let params = CreateParams {
        role: "admin",
        invited_by: Some(user_id),
        issuer: crate::invitations::Issuer::User,
        ..default_params("synthetic-demoted-admin-invitation")
    };
    assert_eq!(
        create_if_authorized(
            &pool,
            &params,
            GrantActor::Personal {
                user_id,
                presenting_hash: &presenting_hash
            },
            None
        )
        .await
        .unwrap(),
        GrantStatus::CredentialRevoked,
        "a role change must revoke a token admitted before demotion"
    );
    assert!(
        find_valid(&pool, params.token_hash)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn removed_space_admin_cannot_finish_prior_space_invitation() {
    let pool = test_database().await;
    sqlx::query(crate::sq(
        "INSERT INTO spaces (slug,name,visibility) VALUES ('proof','Proof','private')",
    ))
    .execute(&pool)
    .await
    .unwrap();
    let actor_id = crate::users::create(
        &pool,
        "former-space-admin",
        "$2b$hash",
        crate::users::Role::User,
    )
    .await
    .unwrap();
    crate::permissions::set(&pool, actor_id, "proof", "space-admin")
        .await
        .unwrap();
    let hash = sakka_auth::sha256_hex("synthetic-space-inviter");
    crate::api_tokens::create(&pool, actor_id, "inviter-token", &hash, "user", None)
        .await
        .unwrap();
    let current = CreateParams {
        token_hash: "current-space-invitation",
        invited_by: Some(actor_id),
        issuer: crate::invitations::Issuer::User,
        role: "editor",
        scope_type: "space",
        scope_value: Some("proof"),
        ..default_params("current-space-invitation")
    };
    assert_eq!(
        create_if_authorized(
            &pool,
            &current,
            GrantActor::Personal {
                user_id: actor_id,
                presenting_hash: &hash
            },
            None
        )
        .await
        .unwrap(),
        GrantStatus::Current
    );
    crate::permissions::delete(&pool, actor_id, "proof")
        .await
        .unwrap();
    let stale = CreateParams {
        token_hash: "stale-space-invitation",
        ..current
    };
    assert_eq!(
        create_if_authorized(
            &pool,
            &stale,
            GrantActor::Personal {
                user_id: actor_id,
                presenting_hash: &hash
            },
            None
        )
        .await
        .unwrap(),
        GrantStatus::AuthorityRevoked
    );
    assert!(find_valid(&pool, stale.token_hash).await.unwrap().is_none());
}

#[tokio::test]
async fn system_admin_without_private_membership_cannot_create_space_invitation() {
    let pool = test_database().await;
    sqlx::query(crate::sq(
        "INSERT INTO spaces (slug,name,visibility) VALUES ('private-proof','Proof','private')",
    ))
    .execute(&pool)
    .await
    .unwrap();
    let actor_id = make_user(&pool).await;
    let hash = sakka_auth::sha256_hex("synthetic-private-admin-token");
    crate::api_tokens::create(&pool, actor_id, "private-admin-token", &hash, "user", None)
        .await
        .unwrap();
    let params = CreateParams {
        invited_by: Some(actor_id),
        issuer: crate::invitations::Issuer::User,
        scope_type: "space",
        scope_value: Some("private-proof"),
        ..default_params("private-admin-space-invitation")
    };
    assert_eq!(
        create_if_authorized(
            &pool,
            &params,
            GrantActor::Personal {
                user_id: actor_id,
                presenting_hash: &hash
            },
            None
        )
        .await
        .unwrap(),
        GrantStatus::AuthorityRevoked
    );
    assert!(
        find_valid(&pool, params.token_hash)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn configured_global_token_keeps_public_but_not_private_invitation_authority() {
    let pool = test_database().await;
    sqlx::query(crate::sq("INSERT INTO spaces (slug,name,visibility) VALUES ('public-proof','Public','public'), ('private-proof','Private','private')"))
        .execute(&pool)
        .await
        .unwrap();
    let public = CreateParams {
        scope_type: "space",
        scope_value: Some("public-proof"),
        ..default_params("global-public-space-invitation")
    };
    assert_eq!(
        create_if_authorized(&pool, &public, GrantActor::GlobalToken, None)
            .await
            .unwrap(),
        GrantStatus::Current
    );
    let private = CreateParams {
        scope_type: "space",
        scope_value: Some("private-proof"),
        ..default_params("global-private-space-invitation")
    };
    assert_eq!(
        create_if_authorized(&pool, &private, GrantActor::GlobalToken, None)
            .await
            .unwrap(),
        GrantStatus::AuthorityRevoked
    );
    let site = default_params("global-site-invitation");
    assert_eq!(
        create_if_authorized(&pool, &site, GrantActor::GlobalToken, None)
            .await
            .unwrap(),
        GrantStatus::Current
    );
}

#[tokio::test]
async fn test_create_and_find_valid() {
    let pool = test_database().await;
    let uid = make_user(&pool).await;
    let p = CreateParams {
        email: Some("user@example.com"),
        invited_by: Some(uid),
        issuer: crate::invitations::Issuer::User,
        ..default_params("goodhash")
    };
    create(&pool, &p).await.unwrap();
    let inv = find_valid(&pool, "goodhash")
        .await
        .unwrap()
        .expect("must find invitation");
    assert_eq!(inv.email.as_deref(), Some("user@example.com"));
    assert_eq!(inv.role, "author");
    assert!(inv.used_at.is_none());
    assert_eq!(inv.scope_type, "site");
    assert_eq!(inv.max_uses, 1);
    assert_eq!(inv.use_count, 0);
}

#[tokio::test]
async fn test_expired_invitation_not_found() {
    let pool = test_database().await;
    let p = CreateParams {
        ttl_secs: -1,
        ..default_params("exphash")
    };
    create(&pool, &p).await.unwrap();
    assert!(find_valid(&pool, "exphash").await.unwrap().is_none());
}

#[tokio::test]
async fn test_used_invitation_not_found() {
    let pool = test_database().await;
    create(&pool, &default_params("usedhash")).await.unwrap();
    claim(&pool, "usedhash").await.unwrap();
    assert!(find_valid(&pool, "usedhash").await.unwrap().is_none());
}

#[tokio::test]
async fn test_claim_then_find_valid_returns_none() {
    let pool = test_database().await;
    let p = CreateParams {
        email: Some("a@b.com"),
        role: "editor",
        ..default_params("markhash")
    };
    create(&pool, &p).await.unwrap();
    assert!(find_valid(&pool, "markhash").await.unwrap().is_some());
    let claimed = claim(&pool, "markhash").await.unwrap();
    assert!(claimed.is_some(), "claim must return the invitation");
    let c = claimed.unwrap();
    assert!(
        c.used_at.is_some(),
        "single-use claimed invitation must have used_at set"
    );
    assert_eq!(c.use_count, 1);
    assert!(find_valid(&pool, "markhash").await.unwrap().is_none());
}

#[tokio::test]
async fn test_multi_use_token() {
    let pool = test_database().await;
    let p = CreateParams {
        max_uses: 3,
        ..default_params("multihash")
    };
    create(&pool, &p).await.unwrap();

    // First two claims should succeed and keep the token valid
    let c1 = claim(&pool, "multihash").await.unwrap().unwrap();
    assert_eq!(c1.use_count, 1);
    assert!(c1.used_at.is_none(), "multi-use not fully consumed yet");
    assert!(find_valid(&pool, "multihash").await.unwrap().is_some());

    let c2 = claim(&pool, "multihash").await.unwrap().unwrap();
    assert_eq!(c2.use_count, 2);
    assert!(c2.used_at.is_none());
    assert!(find_valid(&pool, "multihash").await.unwrap().is_some());

    // Third claim fully consumes
    let c3 = claim(&pool, "multihash").await.unwrap().unwrap();
    assert_eq!(c3.use_count, 3);
    assert!(c3.used_at.is_some(), "fully consumed — used_at must be set");
    assert!(find_valid(&pool, "multihash").await.unwrap().is_none());

    // Fourth claim fails
    assert!(claim(&pool, "multihash").await.unwrap().is_none());
}

#[tokio::test]
async fn test_identity_based_invitation() {
    let pool = test_database().await;
    let p = CreateParams {
        identity_type: Some("email"),
        identity_value: Some("alice@example.com"),
        ..default_params("idhash")
    };
    create(&pool, &p).await.unwrap();

    let found = find_by_identity(&pool, "email", "alice@example.com")
        .await
        .unwrap();
    assert!(found.is_some());
    assert_eq!(found.unwrap().token_hash, "idhash");

    // Wrong identity should not find it
    let nope = find_by_identity(&pool, "email", "bob@example.com")
        .await
        .unwrap();
    assert!(nope.is_none());
}

#[tokio::test]
async fn test_scoped_invitation() {
    let pool = test_database().await;
    let p = CreateParams {
        scope_type: "space",
        scope_value: Some("tech"),
        ..default_params("scopehash")
    };
    create(&pool, &p).await.unwrap();
    let inv = find_valid(&pool, "scopehash").await.unwrap().unwrap();
    assert_eq!(inv.scope_type, "space");
    assert_eq!(inv.scope_value.as_deref(), Some("tech"));
}

#[tokio::test]
async fn test_theme_and_message() {
    let pool = test_database().await;
    let p = CreateParams {
        theme: Some("prism"),
        message: Some("Welcome aboard!"),
        ..default_params("themehash")
    };
    create(&pool, &p).await.unwrap();
    let inv = find_valid(&pool, "themehash").await.unwrap().unwrap();
    assert_eq!(inv.theme.as_deref(), Some("prism"));
    assert_eq!(inv.message.as_deref(), Some("Welcome aboard!"));
}

#[tokio::test]
async fn test_delete_expired_removes_only_expired() {
    let pool = test_database().await;
    let p1 = CreateParams {
        ttl_secs: -1,
        ..default_params("exphash2")
    };
    create(&pool, &p1).await.unwrap();
    create(&pool, &default_params("validhash")).await.unwrap();

    delete_expired(&pool).await.unwrap();

    assert!(find_valid(&pool, "exphash2").await.unwrap().is_none());
    assert!(find_valid(&pool, "validhash").await.unwrap().is_some());
}

#[tokio::test]
async fn test_list_all() {
    let pool = test_database().await;
    create(&pool, &default_params("h1")).await.unwrap();
    let p2 = CreateParams {
        role: "editor",
        ..default_params("h2")
    };
    create(&pool, &p2).await.unwrap();

    let invs = list(&pool, 1000, 0).await.unwrap();
    assert_eq!(invs.len(), 2);
}

#[tokio::test]
async fn test_count_by_status() {
    let pool = test_database().await;
    // Active
    create(&pool, &default_params("active1")).await.unwrap();
    create(&pool, &default_params("active2")).await.unwrap();
    // Used
    create(&pool, &default_params("used1")).await.unwrap();
    claim(&pool, "used1").await.unwrap();
    // Expired
    let exp = CreateParams {
        ttl_secs: -1,
        ..default_params("exp1")
    };
    create(&pool, &exp).await.unwrap();

    let counts = count_by_status(&pool).await.unwrap();
    assert_eq!(counts.active, 2);
    assert_eq!(counts.used, 1);
    assert_eq!(counts.expired, 1);
}

#[tokio::test]
async fn test_claim_is_atomic_no_double_use() {
    let pool = test_database().await;
    create(&pool, &default_params("atomichash")).await.unwrap();

    let first = claim(&pool, "atomichash").await.unwrap();
    assert!(first.is_some(), "first claim must succeed");

    let second = claim(&pool, "atomichash").await.unwrap();
    assert!(
        second.is_none(),
        "second claim must fail — invitation already consumed"
    );
}

#[tokio::test]
async fn test_claim_expired_returns_none() {
    let pool = test_database().await;
    let p = CreateParams {
        ttl_secs: -1,
        ..default_params("expclaimhash")
    };
    create(&pool, &p).await.unwrap();
    assert!(claim(&pool, "expclaimhash").await.unwrap().is_none());
}

#[tokio::test]
async fn test_claim_nonexistent_returns_none() {
    let pool = test_database().await;
    assert!(claim(&pool, "ghost").await.unwrap().is_none());
}

#[tokio::test]
async fn test_list_pagination() {
    let pool = test_database().await;
    for i in 0..5 {
        create(&pool, &default_params(&format!("page{i}")))
            .await
            .unwrap();
    }

    let page1 = list(&pool, 2, 0).await.unwrap();
    assert_eq!(page1.len(), 2);

    let page2 = list(&pool, 2, 2).await.unwrap();
    assert_eq!(page2.len(), 2);

    let page3 = list(&pool, 2, 4).await.unwrap();
    assert_eq!(page3.len(), 1);

    let empty = list(&pool, 10, 100).await.unwrap();
    assert!(empty.is_empty());
}

#[tokio::test]
async fn test_sql_injection_in_token_hash() {
    let pool = test_database().await;
    let injection = "'; DROP TABLE invitations; --";
    create(&pool, &default_params(injection)).await.unwrap();
    let inv = find_valid(&pool, injection)
        .await
        .unwrap()
        .expect("must survive injection");
    assert_eq!(inv.token_hash, injection);
}

#[tokio::test]
async fn test_unicode_in_email() {
    let pool = test_database().await;
    let p = CreateParams {
        email: Some("用户@example.日本語"),
        ..default_params("unihash")
    };
    create(&pool, &p).await.unwrap();
    let inv = find_valid(&pool, "unihash").await.unwrap().unwrap();
    assert_eq!(inv.email.as_deref(), Some("用户@example.日本語"));
}

// ── Update tests ──

#[tokio::test]
async fn test_update_role() {
    let pool = test_database().await;
    create(&pool, &default_params("upd1")).await.unwrap();

    let inv = update(
        &pool,
        "upd1",
        &UpdateParams {
            role: Some("admin".into()),
            scope_type: None,
            scope_value: None,
            max_uses: None,
            theme: None,
            message: None,
        },
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(inv.role, "admin");

    // Other fields unchanged
    assert_eq!(inv.scope_type, "site");
    assert_eq!(inv.max_uses, 1);
}

#[tokio::test]
async fn test_update_multiple_fields() {
    let pool = test_database().await;
    create(&pool, &default_params("upd2")).await.unwrap();

    let inv = update(
        &pool,
        "upd2",
        &UpdateParams {
            role: Some("editor".into()),
            scope_type: Some("space".into()),
            scope_value: Some("blog".into()),
            max_uses: Some(10),
            theme: Some("dark".into()),
            message: Some("Welcome!".into()),
        },
    )
    .await
    .unwrap()
    .unwrap();

    assert_eq!(inv.role, "editor");
    assert_eq!(inv.scope_type, "space");
    assert_eq!(inv.scope_value.as_deref(), Some("blog"));
    assert_eq!(inv.max_uses, 10);
    assert_eq!(inv.theme.as_deref(), Some("dark"));
    assert_eq!(inv.message.as_deref(), Some("Welcome!"));
}

#[tokio::test]
async fn test_update_no_fields_returns_existing() {
    let pool = test_database().await;
    create(&pool, &default_params("upd3")).await.unwrap();

    let inv = update(
        &pool,
        "upd3",
        &UpdateParams {
            role: None,
            scope_type: None,
            scope_value: None,
            max_uses: None,
            theme: None,
            message: None,
        },
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(inv.role, "author"); // unchanged default
}

#[tokio::test]
async fn test_update_nonexistent_returns_none() {
    let pool = test_database().await;

    let inv = update(
        &pool,
        "doesnotexist",
        &UpdateParams {
            role: Some("admin".into()),
            scope_type: None,
            scope_value: None,
            max_uses: None,
            theme: None,
            message: None,
        },
    )
    .await
    .unwrap();
    assert!(inv.is_none());
}

#[tokio::test]
async fn test_delete_one_removes_invitation() {
    let pool = test_database().await;
    create(&pool, &default_params("del1")).await.unwrap();
    assert!(find_valid(&pool, "del1").await.unwrap().is_some());

    let found = delete_one(&pool, "del1").await.unwrap();
    assert!(found, "delete_one must return true for existing invitation");
    assert!(find_valid(&pool, "del1").await.unwrap().is_none());

    // Second delete returns false (already gone)
    let found2 = delete_one(&pool, "del1").await.unwrap();
    assert!(
        !found2,
        "delete_one must return false when invitation is already deleted"
    );
}

#[tokio::test]
async fn test_delete_one_nonexistent_returns_false() {
    let pool = test_database().await;
    let found = delete_one(&pool, "nosuchhash").await.unwrap();
    assert!(!found);
}

#[tokio::test]
async fn test_record_and_list_redemptions() {
    let pool = test_database().await;
    let uid = make_user(&pool).await;
    create(&pool, &default_params("redeemhash")).await.unwrap();

    // No redemptions yet.
    assert!(
        list_redemptions(&pool, "redeemhash")
            .await
            .unwrap()
            .is_empty()
    );

    // Record one redemption.
    record_redemption(&pool, "redeemhash", uid, Some("203.0.113.7"))
        .await
        .unwrap();

    let rows = list_redemptions(&pool, "redeemhash").await.unwrap();
    assert_eq!(rows.len(), 1, "exactly one redemption recorded");
    assert_eq!(rows[0].token_hash, "redeemhash");
    assert_eq!(rows[0].user_id, uid);
    assert_eq!(rows[0].ip_addr.as_deref(), Some("203.0.113.7"));
    assert!(
        rows[0].redeemed_at > 0,
        "redeemed_at must be a real timestamp"
    );
}

#[tokio::test]
async fn test_list_redeemers_resolves_usernames() {
    let pool = test_database().await;
    let uid = make_user(&pool).await; // username "inviter"
    create(&pool, &default_params("rdz")).await.unwrap();
    record_redemption(&pool, "rdz", uid, None).await.unwrap();

    let redeemers = list_redeemers(&pool, "rdz").await.unwrap();
    assert_eq!(redeemers.len(), 1);
    assert_eq!(redeemers[0].user_id, uid);
    assert_eq!(redeemers[0].username, "inviter");
}

#[tokio::test]
async fn test_list_for_scope_filters_to_space() {
    let pool = test_database().await;
    // Two space-scoped invites for "tech", one for "cooking", one site-wide.
    create(
        &pool,
        &CreateParams {
            scope_type: "space",
            scope_value: Some("tech"),
            ..default_params("t1")
        },
    )
    .await
    .unwrap();
    create(
        &pool,
        &CreateParams {
            scope_type: "space",
            scope_value: Some("tech"),
            ..default_params("t2")
        },
    )
    .await
    .unwrap();
    create(
        &pool,
        &CreateParams {
            scope_type: "space",
            scope_value: Some("cooking"),
            ..default_params("c1")
        },
    )
    .await
    .unwrap();
    create(&pool, &default_params("site1")).await.unwrap();

    let tech = list_for_scope(&pool, "space", "tech", 100, 0)
        .await
        .unwrap();
    assert_eq!(tech.len(), 2, "only the two tech invites");
    assert!(
        tech.iter()
            .all(|r| r.scope_value.as_deref() == Some("tech"))
    );

    let cooking = list_for_scope(&pool, "space", "cooking", 100, 0)
        .await
        .unwrap();
    assert_eq!(cooking.len(), 1);
}

#[tokio::test]
async fn test_find_by_token_hash_returns_any_status() {
    let pool = test_database().await;
    // An already-expired invite — find_valid rejects it, but revoke must
    // still be able to find (and delete) it.
    create(
        &pool,
        &CreateParams {
            ttl_secs: -10,
            ..default_params("dead")
        },
    )
    .await
    .unwrap();
    assert!(
        find_valid(&pool, "dead").await.unwrap().is_none(),
        "expired → not valid"
    );
    assert!(
        find_by_token_hash(&pool, "dead").await.unwrap().is_some(),
        "find_by_token_hash must return an expired invite regardless of status",
    );
    assert!(
        find_by_token_hash(&pool, "nope").await.unwrap().is_none(),
        "missing → None"
    );
}

#[tokio::test]
async fn test_find_by_token_hash_finds_invite_beyond_the_scan_window() {
    // Regression: revoke_for_space used to verify ownership by scanning only
    // the first 500 rows of a scope (list_for_scope limit 500). An invite
    // past that window was silently un-revokable. The point lookup finds
    // every invite regardless of position.
    let pool = test_database().await;
    let mut tokens = Vec::new();
    for i in 0..501 {
        let tok = format!("k{i:04}");
        create(
            &pool,
            &CreateParams {
                scope_type: "space",
                scope_value: Some("tech"),
                ..default_params(&tok)
            },
        )
        .await
        .unwrap();
        tokens.push(tok);
    }
    // The bounded scan the old revoke used sees only 500 of the 501.
    let scanned = list_for_scope(&pool, "space", "tech", 500, 0)
        .await
        .unwrap();
    assert_eq!(scanned.len(), 500, "scan is capped at the page window");
    let seen: std::collections::HashSet<&str> =
        scanned.iter().map(|r| r.token_hash.as_str()).collect();
    let missed = tokens.iter().filter(|t| !seen.contains(t.as_str())).count();
    assert_eq!(
        missed, 1,
        "exactly one invite falls outside the 500-row window"
    );
    // The point lookup finds all 501, including the one the scan missed.
    for t in &tokens {
        assert!(
            find_by_token_hash(&pool, t).await.unwrap().is_some(),
            "find_by_token_hash must find {t} regardless of scan window",
        );
    }
}

#[tokio::test]
async fn test_list_redeemers_for_tokens_groups_by_token() {
    let pool = test_database().await;
    let u1 = make_user(&pool).await; // "inviter"
    let u2 = crate::users::create(&pool, "joiner", "$2b$h", crate::users::Role::User)
        .await
        .unwrap();
    create(&pool, &default_params("inv_a")).await.unwrap();
    create(&pool, &default_params("inv_b")).await.unwrap();
    // inv_a redeemed by both users, inv_b by one, inv_none by nobody.
    record_redemption(&pool, "inv_a", u1, None).await.unwrap();
    record_redemption(&pool, "inv_a", u2, None).await.unwrap();
    record_redemption(&pool, "inv_b", u2, None).await.unwrap();

    let map = list_redeemers_for_tokens(
        &pool,
        &[
            "inv_a".to_string(),
            "inv_b".to_string(),
            "inv_none".to_string(),
        ],
    )
    .await
    .unwrap();

    assert_eq!(
        map.get("inv_a").map(|v| v.len()),
        Some(2),
        "inv_a has two redeemers"
    );
    assert_eq!(
        map.get("inv_b").map(|v| v.len()),
        Some(1),
        "inv_b has one redeemer"
    );
    assert!(
        !map.contains_key("inv_none"),
        "a token with no redemptions is absent"
    );

    // Empty input short-circuits to an empty map.
    assert!(
        list_redeemers_for_tokens(&pool, &[])
            .await
            .unwrap()
            .is_empty()
    );
}
