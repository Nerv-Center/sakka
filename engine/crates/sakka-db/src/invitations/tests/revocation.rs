//! Current credential and scope controls for invitation deletion.

use super::*;

#[tokio::test]
async fn site_invitation_delete_requires_current_credential() {
    let pool = test_database().await;
    let user_id = make_user(&pool).await;
    let token = "synthetic-invite-delete-session";
    crate::sessions::create(&pool, token, user_id, 3600)
        .await
        .unwrap();
    let hash = sakka_auth::sha256_hex(token);
    let actor = GrantActor::Personal {
        user_id,
        presenting_hash: &hash,
    };
    create(&pool, &default_params("active-invite-delete"))
        .await
        .unwrap();
    assert!(matches!(
        delete_one_authorized(&pool, "active-invite-delete", actor, None)
            .await
            .unwrap(),
        AuthorizedDelete::Deleted
    ));
    create(&pool, &default_params("revoked-invite-delete"))
        .await
        .unwrap();
    crate::users::update_password_by_id(&pool, user_id, "new-hash")
        .await
        .unwrap();
    assert!(matches!(
        delete_one_authorized(&pool, "revoked-invite-delete", actor, None)
            .await
            .unwrap(),
        AuthorizedDelete::CredentialRevoked
    ));
    assert!(
        find_by_token_hash(&pool, "revoked-invite-delete")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn space_invitation_delete_preserves_scope_and_private_policy() {
    let pool = test_database().await;
    sqlx::query(crate::sq(
        "INSERT INTO spaces(slug,name,visibility) VALUES
         ('public-invite','Public','public'),('private-invite','Private','private')",
    ))
    .execute(&pool)
    .await
    .unwrap();
    for (hash, space) in [
        ("public-invite-delete", "public-invite"),
        ("private-invite-delete", "private-invite"),
    ] {
        create(
            &pool,
            &CreateParams {
                scope_type: "space",
                scope_value: Some(space),
                ..default_params(hash)
            },
        )
        .await
        .unwrap();
    }
    assert!(matches!(
        delete_one_authorized(
            &pool,
            "public-invite-delete",
            GrantActor::GlobalToken,
            Some("private-invite")
        )
        .await
        .unwrap(),
        AuthorizedDelete::Missing
    ));
    assert!(matches!(
        delete_one_authorized(
            &pool,
            "private-invite-delete",
            GrantActor::GlobalToken,
            Some("private-invite")
        )
        .await
        .unwrap(),
        AuthorizedDelete::AuthorityRevoked
    ));
    assert!(matches!(
        delete_one_authorized(
            &pool,
            "public-invite-delete",
            GrantActor::GlobalToken,
            Some("public-invite")
        )
        .await
        .unwrap(),
        AuthorizedDelete::Deleted
    ));
    assert!(
        find_by_token_hash(&pool, "private-invite-delete")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn expired_purge_requires_current_admin_credential() {
    let pool = test_database().await;
    let user_id = make_user(&pool).await;
    let token = "synthetic-expired-purge-session";
    crate::sessions::create(&pool, token, user_id, 3600)
        .await
        .unwrap();
    let hash = sakka_auth::sha256_hex(token);
    create(&pool, &default_params("expired-invite-purge"))
        .await
        .unwrap();
    sqlx::query(crate::sq(
        "UPDATE invitations SET expires_at=1 WHERE token_hash='expired-invite-purge'",
    ))
    .execute(&pool)
    .await
    .unwrap();
    crate::users::update_password_by_id(&pool, user_id, "new-hash")
        .await
        .unwrap();
    assert_eq!(
        delete_expired_authorized(
            &pool,
            GrantActor::Personal {
                user_id,
                presenting_hash: &hash,
            },
        )
        .await
        .unwrap(),
        GrantStatus::CredentialRevoked
    );
    assert!(
        find_by_token_hash(&pool, "expired-invite-purge")
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(
        delete_expired_authorized(&pool, GrantActor::GlobalToken)
            .await
            .unwrap(),
        GrantStatus::Current
    );
    assert!(
        find_by_token_hash(&pool, "expired-invite-purge")
            .await
            .unwrap()
            .is_none()
    );
}
