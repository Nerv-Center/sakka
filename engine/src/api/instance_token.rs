//! The check of an instance API token a client presents, in the
//! `Authorization` header or on the LSP WebSocket.
//!
//! The configuration holds an Argon2 hash of the token, so checking one takes
//! time and memory. Each check spends an attempt of the client address. Once a
//! request has presented the right token, the server recognizes it by its
//! SHA-256 digest: a client with that token spends no attempts, and wrong
//! tokens from its address do not stop it.
//!
//! This does not decide whether the token may be used from the client's
//! network. The callers ask `sakka_db::admission` for that.

use std::net::IpAddr;

use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use super::auth::{sha256_hex, verify_password};
use super::auth_quota::{AttemptBudget, Refusal};
use crate::serve::AppState;

/// Whether `token`, presented from `ip`, is the instance API token.
pub(super) async fn verify(
    state: &AppState,
    attempts: AttemptBudget,
    ip: IpAddr,
    token: &str,
) -> Result<bool, Refusal> {
    let Some(hash) = &state.api_token_hash else {
        return Ok(false);
    };
    let digest = sha256_hex(token);
    if let Some(known) = state.instance_token_digest.get()
        && bool::from(known.as_bytes().ct_eq(digest.as_bytes()))
    {
        return Ok(true);
    }
    attempts.spend_instance_token(&state.pool, ip).await?;
    let token = Zeroizing::new(token.to_owned());
    let hash = Zeroizing::new(hash.clone());
    let valid = tokio::task::spawn_blocking(move || verify_password(&token, &hash))
        .await
        .unwrap_or(false);
    if valid {
        // Another request may have stored the same digest first.
        let _ = state.instance_token_digest.set(digest);
    }
    Ok(valid)
}
