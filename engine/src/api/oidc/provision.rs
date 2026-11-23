//! Resolve an OIDC identity or provision its local account.

use super::{AppState, derive_username};
use crate::api::auth_core::{IdentityResolver, OidcIdentityResolver};

pub(super) enum AccountResolution {
    Existing(i64),
    Created(i64),
    Refused(sakka_db::admission::Refusal),
    PreflightRefused,
}

pub(super) async fn find_or_create_user(
    state: &AppState,
    provider: &str,
    sub: &str,
    userinfo: &serde_json::Value,
    may_create_account: bool,
    origin: sakka_db::admission::Origin,
) -> anyhow::Result<AccountResolution> {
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
            return Ok(AccountResolution::Existing(uid));
        }
        // User deleted but identity row remains — clean it up and recreate
        resolver
            .unlink(provider, uid)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }

    if !may_create_account {
        return Ok(AccountResolution::PreflightRefused);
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
            #[cfg(test)]
            crate::api::auth::credential_race_tests::pause("oidc-provision", &candidate).await;
            // Account creation and identity linking share the registration
            // policy lock. A completed close cannot be followed by a new
            // local account from a callback already in flight.
            let admission = sakka_db::admission::admit(
                &state.pool,
                state.firewall_gate(),
                origin,
                sakka_db::admission::Grant::Account(
                    sakka_db::admission::NewAccount::OidcProvision {
                        username: &candidate,
                        provider,
                        subject: sub,
                    },
                ),
            )
            .await?;
            let uid = match admission.account() {
                Ok(account) => account.user_id(),
                Err(refusal) => return Ok(AccountResolution::Refused(refusal)),
            };
            tracing::info!("OIDC: created new user '{candidate}' for {provider}:{sub}");
            return Ok(AccountResolution::Created(uid));
        }
    }

    anyhow::bail!(
        "cannot derive a unique username from OIDC identity '{sub}' (tried '{base_username}' and variants)"
    )
}
