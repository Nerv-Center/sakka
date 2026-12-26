//! Bounded first-factor proofs shared by password, passkey, and OIDC login.
//!
//! A single account may refresh its own challenge without denying another
//! account's sign-in. The global store remains bounded at 200 entries.

use std::time::{Duration, Instant};

use crate::serve::{AppState, MfaChallenge};

use super::generate_token;

const CHALLENGE_TTL: Duration = Duration::from_secs(300);
const MAX_PER_USER: usize = 8;
const MAX_PENDING: usize = 200;

pub(crate) async fn issue_mfa_challenge(
    state: &AppState,
    user_id: i64,
    credential_hash: String,
    first: sakka_db::admission::FirstFactor,
    access_revision: i64,
) -> String {
    let token = generate_token();
    let now = Instant::now();
    let mut pending = state.mfa_pending.lock().await;
    pending.retain(|_, challenge| now.duration_since(challenge.created_at) < CHALLENGE_TTL);

    while pending
        .values()
        .filter(|challenge| challenge.user_id == user_id)
        .count()
        >= MAX_PER_USER
    {
        let oldest = pending
            .iter()
            .filter(|(_, challenge)| challenge.user_id == user_id)
            .min_by_key(|(_, challenge)| challenge.created_at)
            .map(|(token, _)| token.clone())
            .expect("the user's MFA challenge quota is full");
        pending.remove(&oldest);
    }

    while pending.len() >= MAX_PENDING {
        let oldest = pending
            .iter()
            .min_by_key(|(_, challenge)| challenge.created_at)
            .map(|(token, _)| token.clone())
            .expect("the MFA challenge store is full");
        pending.remove(&oldest);
    }

    pending.insert(
        token.clone(),
        MfaChallenge {
            user_id,
            access_revision,
            credential_hash: zeroize::Zeroizing::new(credential_hash),
            first,
            created_at: now,
        },
    );
    token
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn full_store_admits_a_fresh_account_without_growing() {
        let temporary = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = crate::serve::test_app_state(temporary.path(), pool).await;
        let now = Instant::now();
        {
            let mut pending = state.mfa_pending.lock().await;
            for index in 0..MAX_PENDING {
                pending.insert(
                    format!("existing-{index}"),
                    MfaChallenge {
                        user_id: index as i64,
                        access_revision: 0,
                        credential_hash: zeroize::Zeroizing::new("synthetic-hash".into()),
                        first: sakka_db::admission::FirstFactor::Password,
                        created_at: now - Duration::from_secs(200 - index as u64),
                    },
                );
            }
        }

        let fresh = issue_mfa_challenge(
            &state,
            1000,
            "fresh-hash".into(),
            sakka_db::admission::FirstFactor::Password,
            0,
        )
        .await;
        let pending = state.mfa_pending.lock().await;
        assert_eq!(pending.len(), MAX_PENDING);
        assert!(pending.contains_key(&fresh));
        assert!(!pending.contains_key("existing-0"));
    }
}
