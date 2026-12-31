//! Invitations bound to an identity that registration cannot check, stored
//! before the server refused to create them: the upgrade ends them, and
//! leaves every other invitation as it was.

use super::default_params;
use crate::invitations::{CreateParams, InvitationRow, create, find_by_token_hash};

async fn stored(pool: &crate::Pool, token_hash: &str) -> InvitationRow {
    find_by_token_hash(pool, token_hash)
        .await
        .unwrap()
        .unwrap_or_else(|| panic!("invitation {token_hash} is stored"))
}

#[tokio::test]
async fn the_upgrade_ends_invitations_bound_to_an_unchecked_identity() {
    let pool = crate::test_support::pool_at_version(141).await;
    for (token_hash, identity_type, ttl_secs) in [
        ("link", None, 3600),
        ("email", Some("email"), 3600),
        ("oauth", Some("oauth"), 3600),
        ("euid", Some("euid"), 3600),
        ("oauth-expired", Some("oauth"), -3600),
    ] {
        create(
            &pool,
            &CreateParams {
                ttl_secs,
                identity_type,
                identity_value: identity_type.map(|_| "someone"),
                ..default_params(token_hash)
            },
        )
        .await
        .unwrap();
    }
    let mut before = Vec::new();
    for token_hash in ["link", "email", "oauth-expired"] {
        before.push((token_hash, stored(&pool, token_hash).await.expires_at));
    }

    crate::test_support::finish_migrations(&pool).await;

    let now = sakka_content::dates::now_seconds();
    for token_hash in ["oauth", "euid"] {
        let expires_at = stored(&pool, token_hash).await.expires_at;
        assert!(
            expires_at <= now,
            "{token_hash} still lives {} seconds",
            expires_at - now
        );
    }
    for (token_hash, expires_at) in before {
        assert_eq!(
            stored(&pool, token_hash).await.expires_at,
            expires_at,
            "the end of {token_hash} changed"
        );
    }
}
