use super::*;

// ── instance scope: reputation settings hot-apply ────────────────
//
// Regression tests for the bug this feature fixes: `patch_instance_settings`
// used to persist reputation/geoip settings to the DB and stop there — the
// already-running `IpReputationChecker` never learned about the change, so
// every intel setting (master switch, threshold, providers, tor/vpn,
// country rules) silently required a process restart while the settings
// UI reported "Saved".
//
// Most of these tests seed a provider key (`security.abuseipdb_key`)
// rather than enabling `security.block_tor`/`security.block_vpn`:
// constructing a Tor/VPN list from scratch (`IpReputationChecker::
// new_with_carried` with nothing carried) performs a real, synchronous
// network fetch (`TorExitList`/`VpnList::refresh()`), which would make
// these tests flaky or hang without network access. A provider key
// alone activates the checker (`has_any_protection`) with no fetch at
// construction time — see `firewall_handler.rs`'s
// `test_get_status_reflects_swapped_checker` for the same avoidance.
// `hot_apply_carries_tor_list_across_swap` below is the one exception:
// it enables `block_tor` but always carries an already-loaded list in,
// so it only ever takes the fetch-free REUSE branch — see its own doc
// comment.

#[tokio::test]
async fn instance_patch_hot_applies_reputation_settings() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_settings(
        &state,
        &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ],
    )
    .await;
    *state.ip_reputation.write().await = crate::serve::build_ip_reputation_checker(&state.pool)
        .await
        .unwrap()
        .map(Arc::new);
    assert!(
        state.ip_reputation.read().await.is_some(),
        "precondition: checker built at 'startup'"
    );

    // PATCH: turn the master off through the real handler.
    patch_instance(
        &state,
        &[("security.ip_reputation_enabled", serde_json::json!(false))],
    )
    .await;
    assert!(
        state.ip_reputation.read().await.is_none(),
        "hot-apply must drop the checker"
    );

    // PATCH: back on with a changed threshold.
    patch_instance(
        &state,
        &[
            ("security.ip_reputation_enabled", serde_json::json!(true)),
            ("security.ip_reputation_threshold", serde_json::json!(65)),
        ],
    )
    .await;
    let checker = state.ip_reputation.read().await.clone().expect("rebuilt");
    assert_eq!(
        checker.threshold(),
        65,
        "new threshold live without restart"
    );
}

/// Hot-apply swaps in a brand-new checker, but must hand it the outgoing
/// checker's `block_log` — otherwise every counter and the hourly ring
/// would silently reset to zero each time an admin tunes a threshold.
#[tokio::test]
async fn hot_apply_carries_counters_across_swap() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_settings(
        &state,
        &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ],
    )
    .await;
    *state.ip_reputation.write().await = crate::serve::build_ip_reputation_checker(&state.pool)
        .await
        .unwrap()
        .map(Arc::new);
    let before = state
        .ip_reputation
        .read()
        .await
        .clone()
        .expect("checker built");
    before.block_log.record_block_at(
        "203.0.113.9".parse().unwrap(),
        mamori::ip_reputation::BlockReason::TorExit,
        None,
        1_700_000_000,
    );

    patch_instance(
        &state,
        &[("security.ip_reputation_threshold", serde_json::json!(50))],
    )
    .await;

    let after = state.ip_reputation.read().await.clone().expect("rebuilt");
    assert!(
        !Arc::ptr_eq(&before, &after),
        "hot-apply must swap in a genuinely new checker, not a no-op"
    );
    assert!(
        Arc::ptr_eq(&before.block_log, &after.block_log),
        "the block log itself must carry over, not just its current counts"
    );
    assert_eq!(
        after.block_log.counters().tor,
        1,
        "counters must survive the swap"
    );
    assert!(
        !after.block_log.hourly_blocks().is_empty(),
        "hourly ring must survive the swap"
    );
}

/// Hot-apply must also carry the outgoing checker's Tor exit list
/// forward when `security.block_tor` stays enabled — otherwise an
/// unrelated settings change (bumping the threshold) would force a
/// synchronous re-fetch of `check.torproject.org` inside this PATCH.
///
/// Seeds the precondition through `IpReputationChecker::new_with_carried`
/// with an already-loaded (never `.refresh()`d) Tor list carried in —
/// which takes the REUSE branch, not the fetch branch — so this test
/// never touches the network, same as why every other reputation
/// hot-apply test in this file avoids `block_tor`/`block_vpn` with a
/// from-scratch build in favor of a provider key.
///
/// Also asserts `!Arc::ptr_eq(before, after)`: without it, a rebuild
/// that silently no-op'd — e.g. took the settings-read-failure branch
/// and kept the OLD checker instead of installing a new one — would
/// still pass the Tor-list assertion below, since the old checker
/// trivially carries its own list forward unchanged. Requiring BOTH "a
/// genuinely new checker was installed" AND "it has the same list
/// allocation" is what actually proves a real rebuild reused the list,
/// rather than nothing happening at all.
#[tokio::test]
async fn hot_apply_carries_tor_list_across_swap() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_settings(
        &state,
        &[
            ("security.ip_reputation_enabled", "true"),
            ("security.block_tor", "true"),
        ],
    )
    .await;

    let seed_list = Arc::new(mamori::ip_reputation::TorExitList::new());
    let config = mamori::ip_reputation::IpReputationConfig {
        enabled: true,
        block_tor: true,
        ..Default::default()
    };
    let carried = mamori::ip_reputation::CarriedState {
        tor_list: Some(seed_list.clone()),
        ..Default::default()
    };
    let seeded = mamori::ip_reputation::IpReputationChecker::new_with_carried(&config, carried)
        .expect("tor blocking alone activates the checker");
    let before = Arc::new(seeded);
    *state.ip_reputation.write().await = Some(before.clone());

    patch_instance(
        &state,
        &[("security.ip_reputation_threshold", serde_json::json!(50))],
    )
    .await;

    let after = state.ip_reputation.read().await.clone().expect("rebuilt");
    assert!(
        !Arc::ptr_eq(&before, &after),
        "hot-apply must install a genuinely new checker, not silently no-op and keep the old one"
    );
    let after_carried = after.carry_state();
    assert!(
        Arc::ptr_eq(&seed_list, after_carried.tor_list.as_ref().unwrap()),
        "an unrelated settings PATCH must reuse the outgoing checker's Tor list, not re-fetch it"
    );
}

/// Mirrors `hot_apply_carries_tor_list_across_swap` above for
/// `security.block_vpn` — the carry pipeline is list-agnostic
/// (`CarriedState` carries `tor_list` and `vpn_list` identically, and
/// `IpReputationChecker::new_with_carried` applies the same
/// reuse-while-enabled rule to both), so the same proof applies to the
/// VPN list: an unrelated settings change must not force a synchronous
/// re-fetch of the X4BNet VPN list.
///
/// Same network-free construction as the Tor test: an already-loaded
/// (never `.refresh()`d) VPN list is carried in via
/// `IpReputationChecker::new_with_carried`, which takes the REUSE
/// branch, not the fetch branch.
///
/// Also asserts `!Arc::ptr_eq(before, after)` for the same reason as
/// the Tor test above: without it, a rebuild that silently no-op'd
/// (e.g. the settings-read-failure branch keeping the OLD checker)
/// would still pass the VPN-list assertion below, since the old
/// checker trivially carries its own list forward unchanged.
#[tokio::test]
async fn hot_apply_carries_vpn_list_across_swap() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_settings(
        &state,
        &[
            ("security.ip_reputation_enabled", "true"),
            ("security.block_vpn", "true"),
        ],
    )
    .await;

    let seed_list = Arc::new(mamori::ip_reputation::VpnList::new());
    let config = mamori::ip_reputation::IpReputationConfig {
        enabled: true,
        block_vpn: true,
        ..Default::default()
    };
    let carried = mamori::ip_reputation::CarriedState {
        vpn_list: Some(seed_list.clone()),
        ..Default::default()
    };
    let seeded = mamori::ip_reputation::IpReputationChecker::new_with_carried(&config, carried)
        .expect("vpn blocking alone activates the checker");
    let before = Arc::new(seeded);
    *state.ip_reputation.write().await = Some(before.clone());

    patch_instance(
        &state,
        &[("security.ip_reputation_threshold", serde_json::json!(50))],
    )
    .await;

    let after = state.ip_reputation.read().await.clone().expect("rebuilt");
    assert!(
        !Arc::ptr_eq(&before, &after),
        "hot-apply must install a genuinely new checker, not silently no-op and keep the old one"
    );
    let after_carried = after.carry_state();
    assert!(
        Arc::ptr_eq(&seed_list, after_carried.vpn_list.as_ref().unwrap()),
        "an unrelated settings PATCH must reuse the outgoing checker's VPN list, not re-fetch it"
    );
}

/// The DDoS case at the config level: PATCHing `geoip.blocked_countries`
/// must reach the rebuilt config even with no MMDB configured. `GeoIpDb`
/// enforcement given a config is `mamori`'s own concern (covered
/// by its geoip tests); this only proves hot-apply's rebuild reads the
/// freshly-patched value rather than whatever config the stale checker
/// was built from — so no MMDB fixture is needed here.
#[tokio::test]
async fn hot_apply_applies_blocked_countries_config() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_settings(
        &state,
        &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ],
    )
    .await;
    *state.ip_reputation.write().await = crate::serve::build_ip_reputation_checker(&state.pool)
        .await
        .unwrap()
        .map(Arc::new);
    let before = state
        .ip_reputation
        .read()
        .await
        .clone()
        .expect("checker built");

    patch_instance(
        &state,
        &[("geoip.blocked_countries", serde_json::json!("CN,RU"))],
    )
    .await;

    let after = state
        .ip_reputation
        .read()
        .await
        .clone()
        .expect("still enabled via the provider key");
    assert!(
        !Arc::ptr_eq(&before, &after),
        "a blocked-countries change must trigger a rebuild too"
    );

    let config = crate::serve::build_ip_reputation_config(&state.pool)
        .await
        .unwrap()
        .expect("master switch is still on");
    assert_eq!(
        config.geoip_blocked_countries,
        vec!["CN".to_string(), "RU".to_string()]
    );
    assert!(
        config.geoip_path.is_none(),
        "no MMDB fixture needed for this test"
    );
}

/// A provider call allowance is only useful if changing it takes effect
/// on the plan the admin is actually on — an operator who upgrades
/// their AbuseIPDB tier and then has to restart the server to stop
/// being throttled to the free rate would reasonably call that broken.
#[tokio::test]
async fn hot_apply_applies_provider_call_quotas() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_settings(
        &state,
        &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ],
    )
    .await;
    *state.ip_reputation.write().await = crate::serve::build_ip_reputation_checker(&state.pool)
        .await
        .unwrap()
        .map(Arc::new);
    let before = state
        .ip_reputation
        .read()
        .await
        .clone()
        .expect("checker built");

    patch_instance(
        &state,
        &[
            ("security.abuseipdb_daily_quota", serde_json::json!(50_000)),
            ("security.getipintel_minute_quota", serde_json::json!(500)),
        ],
    )
    .await;

    let after = state
        .ip_reputation
        .read()
        .await
        .clone()
        .expect("still enabled via the provider key");
    assert!(
        !Arc::ptr_eq(&before, &after),
        "a quota change must trigger a rebuild"
    );

    let config = crate::serve::build_ip_reputation_config(&state.pool)
        .await
        .unwrap()
        .expect("master switch is still on");
    assert_eq!(config.abuseipdb_daily_quota, Some(50_000));
    assert_eq!(config.getipintel_minute_quota, Some(500));
    assert_eq!(
        config.getipintel_daily_quota,
        Some(u32::MAX),
        "the per-minute allowance is the only GetIPIntel limit Sakka applies"
    );
}

/// Negative case: a PATCH that touches no `REPUTATION_KEYS` entry must
/// not rebuild the checker at all — proving the trigger is scoped to
/// exactly those keys, not "any instance PATCH".
#[tokio::test]
async fn patch_instance_settings_unrelated_key_does_not_touch_checker() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_settings(
        &state,
        &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ],
    )
    .await;
    *state.ip_reputation.write().await = crate::serve::build_ip_reputation_checker(&state.pool)
        .await
        .unwrap()
        .map(Arc::new);
    let before = state
        .ip_reputation
        .read()
        .await
        .clone()
        .expect("checker built");

    patch_instance(&state, &[("site.title", serde_json::json!("Unrelated"))]).await;

    let after = state
        .ip_reputation
        .read()
        .await
        .clone()
        .expect("still present");
    assert!(
        Arc::ptr_eq(&before, &after),
        "a non-reputation key must not trigger a rebuild"
    );
}

/// Hot-apply supersedes `SettingFlag::RestartRequired` for all eleven
/// reputation/geoip keys — a restart flag next to a live hot-apply
/// trigger would be a stale, misleading UI badge.
#[test]
fn reputation_keys_are_not_restart_required() {
    for key in REPUTATION_KEYS {
        let def = find(SettingScope::Instance, key)
            .unwrap_or_else(|| panic!("unknown manifest key '{key}'"));
        assert!(
            !def.has(SettingFlag::RestartRequired),
            "'{key}' is hot-applied now — must not also be RestartRequired",
        );
    }
}

/// The three reputation provider secrets
/// (`security.abuseipdb_key`/`crowdsec_key`/`getipintel_email`) are
/// `Secret`-flagged, so they never reach `patch_instance_settings` —
/// `validate_patch` 400s a `Secret` key on the generic instance PATCH by
/// design. Their only write path is `put_instance_secret`/
/// `delete_instance_secret`, so hot-apply has to live there too, or
/// rotating/clearing a provider credential silently requires a restart —
/// the exact bug this feature exists to close, through a door the PATCH
/// trigger alone can't reach.
#[tokio::test]
async fn put_and_delete_instance_secret_hot_apply_reputation_provider_keys() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_settings(&state, &[("security.ip_reputation_enabled", "true")]).await;
    // Master switch on but nothing configured yet -> no checker.
    *state.ip_reputation.write().await = crate::serve::build_ip_reputation_checker(&state.pool)
        .await
        .unwrap()
        .map(Arc::new);
    assert!(
        state.ip_reputation.read().await.is_none(),
        "precondition: enabled but unconfigured"
    );

    let _ = put_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state.clone()),
        Extension(admin_auth()),
        Path("security.abuseipdb_key".to_string()),
        Json(SecretBody {
            value: "test-key".to_string(),
        }),
    )
    .await
    .unwrap();
    assert!(
        state.ip_reputation.read().await.is_some(),
        "PUTting the only provider key must hot-apply a checker"
    );

    let _ = delete_instance_secret(
        crate::api::settings_scoped::test_headers_for(&state, 1).await,
        State(state.clone()),
        Extension(admin_auth()),
        Path("security.abuseipdb_key".to_string()),
    )
    .await
    .unwrap();
    assert!(
        state.ip_reputation.read().await.is_none(),
        "DELETEing the only provider key must drop the checker again"
    );
}

/// A settings-read failure during a hot-apply rebuild must never be
/// mistaken for "the admin turned it off" — that would silently take
/// the firewall offline while the triggering write still reports
/// success. Closing the pool makes every subsequent query return an
/// error (`sqlx::Error::PoolClosed`), the minimal way to force a real
/// read failure against the in-memory sqlite test DB without touching
/// any production code path.
#[tokio::test]
async fn rebuild_keeps_the_old_checker_on_a_settings_read_failure() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_settings(
        &state,
        &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ],
    )
    .await;
    *state.ip_reputation.write().await = crate::serve::build_ip_reputation_checker(&state.pool)
        .await
        .unwrap()
        .map(Arc::new);
    let before = state
        .ip_reputation
        .read()
        .await
        .clone()
        .expect("checker built");

    state.pool.close().await;

    rebuild_ip_reputation(&state).await;

    let after = state
        .ip_reputation
        .read()
        .await
        .clone()
        .expect("a settings-read failure must not drop the checker to None");
    assert!(
        Arc::ptr_eq(&before, &after),
        "a settings-read failure during rebuild must keep the exact old checker, not rebuild or drop it",
    );
}

/// A settings-read failure must leave `rebuild_requested` set, not
/// consume it silently. The pass that just failed may have been
/// servicing a DIFFERENT caller's already-committed write (coalescing
/// collapses every pending caller into the same bit, so there is no
/// way to tell whose `true` this was) — dropping the flag here would
/// let that write sit committed-but-unenforced until some unrelated
/// later rebuild happened to run, the exact "saved but not enforced"
/// class this whole flag exists to close. Same failure injection as
/// `rebuild_keeps_the_old_checker_on_a_settings_read_failure` above
/// (`state.pool.close()`), checking the flag instead of the checker
/// identity. Covers the failure path; `rebuild_ip_reputation_settles_the_flag_after_completing`
/// below covers the success path — the two assert opposite flag states
/// on purpose, for different scenarios, and do not conflict.
#[tokio::test]
async fn rebuild_ip_reputation_leaves_the_flag_set_on_a_settings_read_failure() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_settings(
        &state,
        &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ],
    )
    .await;
    *state.ip_reputation.write().await = crate::serve::build_ip_reputation_checker(&state.pool)
        .await
        .unwrap()
        .map(Arc::new);

    state.pool.close().await;

    rebuild_ip_reputation(&state).await;

    assert!(
        state
            .rebuild_requested
            .load(std::sync::atomic::Ordering::Acquire),
        "a settings-read failure must leave the flag set — a write it may have been \
         covering is still owed, and dropping the flag here would silently lose it"
    );
}

/// `rebuild_ip_reputation` must serialize its entire read -> build ->
/// swap sequence behind `state.ip_reputation_rebuild`, so two concurrent
/// rebuilds (e.g. two admin PATCHes landing close together) can't
/// interleave — otherwise a checker built from an OLDER database read
/// could finish its swap AFTER one built from a NEWER read, permanently
/// discarding whichever setting committed in between.
///
/// Proves mutual exclusion directly and deterministically, not via a
/// sleep-and-hope race: the test itself takes the rebuild mutex, then
/// spawns a concurrent `rebuild_ip_reputation` call and asserts — via a
/// bounded `timeout`, which can only elapse or succeed, never flake —
/// that the call has NOT completed while the mutex is held. Because the
/// mutex is exclusive, that assertion cannot spuriously pass: the
/// spawned call literally cannot reach its swap until the guard is
/// dropped, regardless of scheduling speed. Releasing the guard and then
/// awaiting the same call with a generous timeout proves the lock is
/// correctly released afterward (no deadlock) and the rebuild completes.
///
/// `flavor = "multi_thread"` lets the spawned call actually run
/// concurrently on another worker thread, matching how two real admin
/// requests would race, rather than only interleaving cooperatively on
/// one thread.
#[tokio::test(flavor = "multi_thread")]
async fn rebuild_ip_reputation_serializes_concurrent_calls() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_settings(
        &state,
        &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ],
    )
    .await;

    // Simulate "a rebuild is already in flight" by holding the
    // serialization mutex ourselves, from the test task.
    let guard = state.ip_reputation_rebuild.lock().await;

    let state2 = state.clone();
    let mut handle = tokio::spawn(async move {
        rebuild_ip_reputation(&state2).await;
    });

    // Bounded wait, not a poll-and-hope race: as long as `guard` is
    // held, the spawned rebuild cannot acquire the mutex, so this can
    // never spuriously observe completion — it only ever times out,
    // deterministically, for as long as the guard lives.
    let still_blocked =
        tokio::time::timeout(std::time::Duration::from_millis(200), &mut handle).await;
    assert!(
        still_blocked.is_err(),
        "a concurrent rebuild must not complete while another rebuild holds the serialization mutex"
    );

    drop(guard);

    let completed = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, handle)
        .await
        .expect("rebuild must complete promptly once the mutex is released");
    completed.expect("rebuild task must not panic");

    assert!(
        state.ip_reputation.read().await.is_some(),
        "the blocked rebuild must still have run to completion once unblocked"
    );
}

/// The bug `state.rebuild_requested` exists to close: a caller commits
/// its DB write, then calls `rebuild_ip_reputation`, and its own future
/// is dropped while still queued on `ip_reputation_rebuild` — a client
/// disconnect or reverse-proxy timeout cancelling the in-flight
/// request. Before this flag existed, that committed write just sat in
/// the DB, unreflected in the live checker, until some later,
/// unrelated rebuild happened to run.
///
/// Deterministic, not timing-based. The cancelled call's
/// `store(true, Release)` happens in its own task before it ever tries
/// to acquire the mutex (plain program order), so by the time this test
/// confirms — via the same bounded-`timeout` technique as the test
/// above — that the call is genuinely queued (not completed), the flag
/// is already set. The test holds `guard` throughout, so the queued
/// call cannot possibly make progress and complete on its own; only
/// then does the test `abort()` it, dropping its future while it's
/// still parked in the mutex's wait queue — literally the scenario
/// being guarded against — and `.await`s the aborted handle to prove
/// the drop has fully run (and really was a cancellation, not a
/// completion) before proceeding. Because nothing consumed the flag in
/// the meantime (the guard was never released while the cancelled call
/// was alive), it survives the drop, so the next caller to reach the
/// mutex — here, a plain direct call standing in for whichever request
/// gets there next, possibly much later — still performs one more pass
/// and picks up the cancelled call's already-committed change.
#[tokio::test(flavor = "multi_thread")]
async fn rebuild_ip_reputation_applies_change_from_a_request_cancelled_while_queued() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_settings(
        &state,
        &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
            ("security.ip_reputation_threshold", "10"),
        ],
    )
    .await;
    *state.ip_reputation.write().await = crate::serve::build_ip_reputation_checker(&state.pool)
        .await
        .unwrap()
        .map(Arc::new);
    assert_eq!(
        state
            .ip_reputation
            .read()
            .await
            .as_ref()
            .unwrap()
            .threshold(),
        10,
        "precondition"
    );

    // Simulate "a rebuild is already in flight" exactly like the
    // serialization test above.
    let guard = state.ip_reputation_rebuild.lock().await;

    // The DB write a real PATCH handler would already have committed
    // before calling `rebuild_ip_reputation` — the precondition the
    // whole design leans on.
    sakka_db::settings::set(&state.pool, "security.ip_reputation_threshold", "42")
        .await
        .unwrap();

    let state2 = state.clone();
    let mut handle = tokio::spawn(async move {
        rebuild_ip_reputation(&state2).await;
    });

    // Confirm it's genuinely queued on the mutex, not completed, before
    // cancelling it.
    let still_blocked =
        tokio::time::timeout(std::time::Duration::from_millis(200), &mut handle).await;
    assert!(
        still_blocked.is_err(),
        "precondition: the call must be queued on the mutex, not completed"
    );

    // Cancel it — stands in for the client disconnecting / the proxy
    // timing out while this request was still waiting for the mutex.
    handle.abort();
    let aborted = handle.await;
    assert!(
        aborted.is_err_and(|e| e.is_cancelled()),
        "the spawned call must have actually been cancelled, not completed, for this test to prove anything"
    );

    drop(guard);

    // Whichever task reaches the mutex next still owes one more pass —
    // stand in for that with a fresh, ordinary call.
    rebuild_ip_reputation(&state).await;

    let checker = state
        .ip_reputation
        .read()
        .await
        .clone()
        .expect("still enabled");
    assert_eq!(
        checker.threshold(),
        42,
        "a request cancelled while queued on the mutex must not lose its already-committed DB write"
    );
}

/// If the flag were ever left set after a rebuild pass consumed it —
/// say, a bug that stored instead of swapping, or consumed it in the
/// wrong order relative to the DB read — every subsequent call would
/// perform an extra redundant pass forever, and (worse) a caller could
/// spin hot against a failing DB. Proves the loop actually settles:
/// once a call's own pass completes, the flag it set is gone, not
/// stuck true.
#[tokio::test]
async fn rebuild_ip_reputation_settles_the_flag_after_completing() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    seed_settings(
        &state,
        &[
            ("security.ip_reputation_enabled", "true"),
            ("security.abuseipdb_key", "test-key"),
        ],
    )
    .await;

    rebuild_ip_reputation(&state).await;
    assert!(
        !state
            .rebuild_requested
            .load(std::sync::atomic::Ordering::Acquire),
        "the flag must be fully drained once the rebuild it triggered has completed"
    );

    // A second, ordinary call still owes its OWN pass (every caller's
    // own `store` guarantees at least one), even though nothing changed
    // and the first call's flag was already drained — and must settle
    // again afterward rather than leaving anything pending.
    let before = state
        .ip_reputation
        .read()
        .await
        .clone()
        .expect("checker built");
    rebuild_ip_reputation(&state).await;
    let after = state
        .ip_reputation
        .read()
        .await
        .clone()
        .expect("still enabled");
    assert!(
        !Arc::ptr_eq(&before, &after),
        "a caller's own store must still trigger its own pass even with nothing new pending"
    );
    assert!(
        !state
            .rebuild_requested
            .load(std::sync::atomic::Ordering::Acquire),
        "the flag must settle back to false after this call's own pass too, not stay stuck true"
    );
}
