//! Hot-apply for the IP-reputation settings: which instance keys shape the
//! running `IpReputationChecker`, and the coalesced rebuild every write path
//! that saves one of them calls.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::serve::AppState;

/// Instance-settings keys that shape a running `IpReputationChecker`.
/// Changing any of these used to require a process restart even though the
/// settings UI reported "Saved" — `patch_instance_settings` rebuilds the
/// checker from the DB whenever a PATCH touches one of them, so none of the
/// thirteen carries `SettingFlag::RestartRequired` in the manifest (hot-apply
/// supersedes that flag; see `reputation_keys_are_not_restart_required`).
pub(super) const REPUTATION_KEYS: &[&str] = &[
    "security.ip_reputation_enabled",
    "security.ip_reputation_threshold",
    "security.abuseipdb_key",
    "security.crowdsec_url",
    "security.crowdsec_key",
    "security.getipintel_email",
    "security.abuseipdb_daily_quota",
    "security.getipintel_minute_quota",
    "security.block_tor",
    "security.block_vpn",
    "geoip.mmdb_path",
    "geoip.blocked_countries",
    "geoip.allowed_countries",
];

/// Rebuild the `IpReputationChecker` from the current DB state and swap it
/// into `state.ip_reputation`, carrying the outgoing checker's `block_log`
/// AND its already-loaded Tor/VPN lists forward (`IpReputationChecker::
/// carry_state`), read under one momentary lock acquisition before the
/// rebuild starts. The block log keeps its counters and hourly ring across
/// the swap; the Tor/VPN lists are reused as-is (no re-fetch) as long as
/// the corresponding flag stays enabled — so tuning an unrelated key like
/// the threshold doesn't re-download the Tor exit list or the X4BNet VPN
/// list inside this request. Every write path that can touch a
/// `REPUTATION_KEYS` value calls this: the instance PATCH handler,
/// the write-only secrets endpoints (the three provider keys are
/// `Secret`-flagged and never reach the PATCH handler — `validate_patch`
/// rejects `Secret` keys there by design, so `put_instance_secret`/
/// `delete_instance_secret` are their only write path), and settings import
/// (`settings::import_settings`).
///
/// On a settings-read failure (e.g. a transient DB error), logs a warning
/// and leaves the current checker in place instead of swapping in `None` —
/// for a firewall, keeping the last-known-good checker running beats
/// silently going dark because a read hiccuped.
///
/// The entire read -> build -> swap sequence runs under
/// `state.ip_reputation_rebuild`, held for the whole function body, so two
/// concurrent calls (e.g. two admin PATCHes landing close together) can't
/// interleave. Without this, a checker built from an OLDER database read
/// could finish its swap AFTER a checker built from a NEWER read — since
/// every caller commits its own DB write before invoking this function,
/// serializing the sequence guarantees whichever call acquires the lock
/// last reads a database that already contains every write from every call
/// ahead of it, so the live checker can never permanently lose a committed
/// setting change. The lock is scoped to this function only: it never
/// wraps `apply_patch` or the HTTP handler.
///
/// **Coalescing (`state.rebuild_requested`).** Serializing alone still
/// leaves a cancellation gap: a caller commits its DB write, then calls
/// this function, and its own future can be dropped while still queued on
/// `ip_reputation_rebuild.lock()` — a client disconnect or proxy timeout
/// cancels the in-flight request. The already-committed write is real, but
/// nothing ever rebuilds the live checker from it until some later,
/// unrelated rebuild happens to run. `rebuild_requested` closes this: every
/// caller sets it BEFORE trying to acquire the mutex (so the flag survives
/// the caller's own future being dropped), and the loop below keeps
/// rebuilding for as long as the flag is set at the top of each pass.
///
/// Two separate guarantees combine to make this safe: (1) the database
/// itself, independent of anything below — once a caller's write commits
/// (which every caller awaits, in program order, before ever calling this
/// function), that write is durably visible to every subsequent read
/// against the database, from any task, forever after; and (2) the flag's
/// `Release`/`AcqRel` ordering, which only has to guarantee the SIGNAL
/// itself is never lost or reordered away between the `store` that sets it
/// and the `swap` that later observes and consumes it. Combined: whichever
/// task's loop iteration consumes a `true` it didn't set itself is
/// guaranteed to be reacting to a caller whose write already committed
/// before that `store` ran — so that iteration's DB read, happening after
/// the `swap` in program order, sees a database that already contains
/// every such write. The write is never permanently lost, regardless of
/// whether the request that made it ever resumes. This also coalesces: N
/// requests that land while a rebuild is in flight (or while the mutex is
/// simply busy) collapse into exactly one extra rebuild once the current
/// pass finishes, not N redundant ones.
///
/// Every external caller sets `rebuild_requested` before trying to acquire
/// the mutex (the very first statement below). Inside the loop, only the
/// failure arm touches it, and only to re-assert it immediately before an
/// unconditional `break` — never inside a path the `while` re-checks — so
/// the loop still cannot spin on its own; it advances only once per
/// distinct trigger, and a persistent DB outage never causes a hot retry
/// loop here.
///
/// On a settings-read failure the loop re-stores the flag before it
/// breaks, rather than dropping it. The pass that just failed may have
/// consumed a flag set by a DIFFERENT caller's already-committed write —
/// coalescing collapses every pending caller into the same single bit, so
/// there is no way to tell, from inside the loop, whether the `true` this
/// pass consumed was only this call's own, or also covered a write this
/// pass never got to service. Treating it as the latter and re-storing is
/// the safe choice: dropping it instead would mean a transient failure
/// (a momentary `SQLITE_BUSY`, say) could silently discard whichever
/// caller's change that pass was supposed to cover — the caller's write
/// already committed and its handler already returned success, so nothing
/// would ever retry it, and it would sit unenforced until some unrelated
/// later change happened to trigger a rebuild. Re-storing costs nothing
/// when nothing was actually missed: a caller with no pending peer just
/// leaves a harmless `true` for the next trigger — of which there might
/// be none for a while, exactly the same as any other uncontended,
/// nothing-new-pending call already behaves.
pub(crate) async fn rebuild_ip_reputation(state: &AppState) {
    // Record that a rebuild covering everything committed to the DB up to
    // this point is owed — BEFORE attempting to acquire the mutex. See the
    // "Coalescing" section above for why this ordering is what closes the
    // cancellation gap.
    state.rebuild_requested.store(true, Ordering::Release);

    let _rebuild_guard = state.ip_reputation_rebuild.lock().await;

    // `swap(false, ..)` both reads and consumes the flag atomically, so a
    // request landing *during* this loop's own read-build-swap sets it
    // again and buys one more pass instead of being lost.
    while state.rebuild_requested.swap(false, Ordering::AcqRel) {
        let carried = state
            .ip_reputation
            .read()
            .await
            .as_ref()
            .map(|c| c.carry_state())
            .unwrap_or_default();
        match crate::serve::build_ip_reputation_checker_with_carried(&state.pool, carried).await {
            Ok(rebuilt) => *state.ip_reputation.write().await = rebuilt.map(Arc::new),
            Err(e) => {
                tracing::warn!(
                    "IP reputation hot-apply: settings read failed, keeping the current checker: {e}"
                );
                // This pass's consumed flag might have covered a DIFFERENT
                // caller's already-committed write, not just this call's
                // own — re-assert it before giving up so that write is
                // still owed, not silently dropped. See the doc comment
                // above for why this can never cause the loop to spin.
                state.rebuild_requested.store(true, Ordering::Release);
                break;
            }
        }
    }
}
