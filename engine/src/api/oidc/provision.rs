//! Resolve an OIDC identity or provision its local account.

use super::{AppState, derive_username};
use crate::api::auth_core::{IdentityResolver, OidcIdentityResolver};

pub(super) async fn find_or_create_user(
    state: &AppState,
    provider: &str,
    sub: &str,
    userinfo: &serde_json::Value,
    may_create_account: bool,
) -> anyhow::Result<Option<i64>> {
    let resolver = OidcIdentityResolver::new(state.pool.clone());

    // Fast path: identity already linked
    if let Some(uid) = resolver
        .resolve(provider, sub)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?
    {
        // Verify the user row still exists (shouldn't be deleted, but be safe)
        if sakka_db::users::find_by_id(&state.pool, uid)
            .await?
            .is_some()
        {
            return Ok(Some(uid));
        }
        // User deleted but identity row remains — clean it up and recreate
        resolver
            .unlink(provider, uid)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }

    if !may_create_account {
        return Ok(None);
    }

    // Derive a username from userinfo claims
    let base_username = derive_username(userinfo);

    // Try up to 10 candidates to avoid conflicts
    for i in 0_u32..=9 {
        let candidate = if i == 0 {
            base_username.clone()
        } else {
            format!("{base_username}_{i}")
        };
        if candidate.len() < 3 {
            continue;
        }
        if sakka_db::users::find_by_username(&state.pool, &candidate)
            .await?
            .is_none()
        {
            // Account creation and identity linking share the registration
            // policy lock. A completed close cannot be followed by a new
            // local account from a callback already in flight.
            let Some(uid) =
                sakka_db::oidc::create_if_registration_open(&state.pool, &candidate, provider, sub)
                    .await?
            else {
                return Ok(None);
            };
            tracing::info!("OIDC: created new user '{candidate}' for {provider}:{sub}");
            return Ok(Some(uid));
        }
    }

    anyhow::bail!(
        "cannot derive a unique username from OIDC identity '{sub}' (tried '{base_username}' and variants)"
    )
}
