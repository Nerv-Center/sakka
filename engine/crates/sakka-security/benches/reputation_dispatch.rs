//! What `tokio::task::spawn_blocking` costs on the firewall's per-request
//! hot path, versus running the same check inline.
//!
//! The API middleware (`engine/src/api/mod.rs`) offloads every reputation
//! check to the blocking pool, because on a cache miss the check reaches a
//! provider over the network and must not stall a tokio worker. But the miss
//! is the rare case: most requests are decided entirely from local state —
//! the Tor/VPN sets, the GeoIP database, or a warm reputation-cache entry —
//! and those pay the dispatch tax for nothing. Worse than the microseconds,
//! every request briefly occupies a blocking-pool thread, and that pool is
//! shared with argon2id login hashing.
//!
//! Both arms run the *same* local check, so the delta between them is the
//! dispatch tax alone, isolated from whatever the check itself costs:
//!
//! - `spawn_blocking` — the whole check offloaded (what the middleware did
//!   before `check_local` existed).
//! - `inline` — the same check run directly on the caller's thread (what the
//!   middleware does now for a locally-decidable request).
//!
//! Run with `cargo bench -p sakka-security --bench reputation_dispatch`.

use std::hint::black_box;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Instant;

use criterion::{criterion_group, criterion_main, Criterion};
use sakka_security::ip_reputation::{
    CarriedState, IpReputationChecker, IpReputationConfig, LocalVerdict, TorExitList,
};

/// A checker that never touches the network, built only through public API.
///
/// Tor blocking on with an *already-constructed* list handed over via
/// `CarriedState`: `new_with_carried` reuses a carried list as-is, so the
/// initial blocking fetch a from-scratch build would do never happens. No
/// reputation providers are configured, so no call can escape to a provider
/// either — every `is_allowed` here is decided from local state, which is
/// exactly the request shape being measured.
///
/// The carried list is empty. That does not skew the comparison: both arms
/// run the identical check, and a `HashSet` membership test costs the same
/// hash-and-probe whether the set holds zero entries or the ~1,400 a live
/// Tor list holds. The number this bench exists to produce is the *gap*
/// between the arms, not the absolute cost of the check.
fn make_local_only_checker() -> Arc<IpReputationChecker> {
    let config = IpReputationConfig {
        enabled: true,
        block_tor: true,
        // Keep the public IP below on the real path rather than short-
        // circuiting at the private-IP skip, so the measured work is the
        // full local layer walk.
        skip_private: false,
        ..Default::default()
    };
    let carried = CarriedState {
        tor_list: Some(Arc::new(TorExitList::new())),
        ..Default::default()
    };
    Arc::new(
        IpReputationChecker::new_with_carried(&config, carried)
            .expect("tor blocking alone activates the checker"),
    )
}

fn bench_dispatch(c: &mut Criterion) {
    let checker = make_local_only_checker();
    // TEST-NET-3 (RFC 5737) — documentation range, never routable, and not
    // private, so `skip_private` has nothing to short-circuit on.
    let ip: IpAddr = "203.0.113.7".parse().expect("valid test-net address");

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .build()
        .expect("tokio runtime");

    let mut group = c.benchmark_group("reputation_local_check");

    // `iter_custom` rather than `iter` so the whole measured batch runs
    // inside one `block_on`: the runtime entry cost is paid once per batch
    // instead of landing in every sample, and both arms are timed from
    // inside the same runtime.
    group.bench_function("spawn_blocking", |b| {
        b.iter_custom(|iters| {
            let checker = checker.clone();
            rt.block_on(async move {
                let start = Instant::now();
                for _ in 0..iters {
                    let checker = checker.clone();
                    let allowed = tokio::task::spawn_blocking(move || checker.is_allowed(ip))
                        .await
                        .expect("check task");
                    black_box(allowed);
                }
                start.elapsed()
            })
        })
    });

    group.bench_function("inline", |b| {
        b.iter_custom(|iters| {
            let checker = checker.clone();
            rt.block_on(async move {
                let start = Instant::now();
                for _ in 0..iters {
                    black_box(checker.is_allowed(black_box(ip)));
                }
                start.elapsed()
            })
        })
    });

    // The shape the middleware actually runs now: `check_local` inline, with
    // `spawn_blocking` reached for only when the verdict comes back
    // `NeedsProvider`. With no providers configured it never does, so this
    // measures the real fast path end to end — including the match the
    // middleware pays on every request.
    group.bench_function("check_local_inline", |b| {
        b.iter_custom(|iters| {
            let checker = checker.clone();
            rt.block_on(async move {
                let start = Instant::now();
                for _ in 0..iters {
                    let allowed = match checker.check_local(black_box(ip)) {
                        LocalVerdict::Decided(allowed) => allowed,
                        LocalVerdict::NeedsProvider => {
                            let checker = checker.clone();
                            tokio::task::spawn_blocking(move || checker.check_provider(ip))
                                .await
                                .expect("provider task")
                        }
                    };
                    black_box(allowed);
                }
                start.elapsed()
            })
        })
    });

    group.finish();
}

criterion_group!(benches, bench_dispatch);
criterion_main!(benches);
