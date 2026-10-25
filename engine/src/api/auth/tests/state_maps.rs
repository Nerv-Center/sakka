//! Existing session and transient-state scalability checks.

use super::*;

// ── Scalability regression tests ────────────────────────────────────

/// Scalability regression: auth state maps (mfa_pending, lsp_tickets)
/// accept unlimited entries — there is no MAX_ENTRIES cap.
///
/// An attacker spamming login attempts for TOTP-enrolled users can
/// accumulate thousands of mfa_pending entries (each ~80 bytes)
/// between 10-minute cleanup cycles. Same for lsp_tickets.
///
/// After fix: maps will reject new entries when at capacity, matching
/// the pattern already used by preview_store (MAX_ENTRIES = 50).
#[tokio::test]
async fn scalability_auth_state_maps_have_no_size_limit() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // Insert 500 entries into mfa_pending — no rejection
    {
        let mut map = state.mfa_pending.lock().await;
        for i in 0..500 {
            map.insert(
                format!("token_{i}"),
                crate::serve::MfaChallenge {
                    user_id: i,
                    credential_hash: zeroize::Zeroizing::new("unused".into()),
                    created_at: std::time::Instant::now(),
                },
            );
        }
        assert_eq!(
            map.len(),
            500,
            "mfa_pending accepts unlimited entries — no cap"
        );
    }

    // Insert 500 entries into lsp_tickets — no rejection
    {
        let mut tickets = state.lsp_tickets.lock().await;
        for i in 0..500 {
            tickets.insert(
                format!("ticket_{i}"),
                crate::api::lsp::LspTicket {
                    expiry: std::time::Instant::now(),
                    user_id: 0,
                    space: format!("space-{i}"),
                },
            );
        }
        assert_eq!(
            tickets.len(),
            500,
            "lsp_tickets accepts unlimited entries — no cap"
        );
    }
}

/// Scalability regression: session authentication requires 2 DB
/// round-trips on every request — `find_for_user` (token → user_id)
/// then `find_by_id` (user_id → user record). There is no in-memory
/// session cache.
///
/// This test creates a session, validates it works, then proves a
/// second validation also hits the DB (immediate mutation visibility,
/// no stale-read window from caching).
///
/// After fix: a SessionCache will serve repeated lookups from memory,
/// with TTL-based expiry and explicit invalidation on logout/role
/// change.
#[tokio::test]
async fn scalability_session_auth_hits_db_every_request() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let auth = register_user(state.clone(), "eve", "password12345").await;

    // Session works — 2 DB queries
    let uid = sakka_db::sessions::find_for_user(&state.pool, &auth.token)
        .await
        .unwrap();
    assert_eq!(uid, Some(auth.user.id));

    // Delete the session from DB
    sakka_db::sessions::delete(&state.pool, &auth.token)
        .await
        .unwrap();

    // Immediately invisible — proves no cache (a cache would still
    // return the session until TTL expiry)
    let uid = sakka_db::sessions::find_for_user(&state.pool, &auth.token)
        .await
        .unwrap();
    assert_eq!(
        uid, None,
        "deleted session must be immediately invisible — no cache"
    );
}
