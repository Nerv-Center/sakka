//! Auth core — re-exports from `sakka_auth` crate plus DB-dependent impls.
//!
//! Portable types and helpers live in the `sakka-auth` crate (zero
//! framework deps). This module re-exports everything for backward
//! compatibility and adds implementations that depend on `sakka_db`.

// Re-export everything from the portable crate.
pub use sakka_auth::*;

// ── DB-dependent implementations ────────────────────────────────────────

/// OIDC implementation of `IdentityResolver` — delegates to `sakka_db::oidc`.
///
/// This is the reference implementation. EU eID, ActivityPub actor
/// resolution, and SSI will follow the same pattern with different
/// backing stores.
pub struct OidcIdentityResolver {
    pool: sakka_db::Pool,
}

impl OidcIdentityResolver {
    pub fn new(pool: sakka_db::Pool) -> Self {
        Self { pool }
    }
}

impl IdentityResolver for OidcIdentityResolver {
    async fn resolve(&self, provider: &str, subject: &str) -> Result<Option<i64>, AuthError> {
        sakka_db::oidc::find_by_subject(&self.pool, provider, subject)
            .await
            .map_err(|e| AuthError::Internal(e.to_string()))
    }

    async fn link(&self, provider: &str, subject: &str, user_id: i64) -> Result<(), AuthError> {
        sakka_db::oidc::link(&self.pool, user_id, provider, subject)
            .await
            .map_err(|e| AuthError::Internal(e.to_string()))
    }

    async fn unlink(&self, provider: &str, user_id: i64) -> Result<(), AuthError> {
        sakka_db::oidc::unlink(&self.pool, user_id, provider)
            .await
            .map(|_| ())
            .map_err(|e| AuthError::Internal(e.to_string()))
    }
}

// ── Session creation ────────────────────────────────────────────────────

/// Build an `AuthResponse` from a DB user row. This is the shared tail
/// of every auth flow (password login, TOTP verify, passkey auth, OIDC
/// callback). The caller is responsible for creating the DB session
/// beforehand — this function only formats the response.
pub fn build_auth_response(token: String, user: &sakka_db::users::UserRow) -> AuthResponse {
    AuthResponse {
        token,
        user: UserInfo {
            id:                   user.id,
            username:             user.username.clone(),
            role:                 user.role.clone(),
            display_name:         user.display_name.clone(),
            default_bundle:       default_bundle_for_role(&user.role),
            public_contributions: user.public_contributions,
        },
    }
}
