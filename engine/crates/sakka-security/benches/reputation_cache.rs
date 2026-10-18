//! Measure provider-score insertions with a live cache and no provider traffic.
//! Includes the private production module directly to keep benchmark seams out
//! of the crate's public API. Cache preparation is excluded from measurements.

#[path = "../src/ip_reputation/cache.rs"]
mod cache;

use cache::ReputationCache;
use criterion::{BatchSize, BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use std::{
    hint::black_box,
    net::{IpAddr, Ipv4Addr},
    time::Duration,
};

const INSERTIONS: u32 = 1_000;

fn address(index: u32) -> IpAddr {
    IpAddr::V4(Ipv4Addr::from(index))
}

fn prepare(entries: u32) -> ReputationCache {
    let cache = ReputationCache::new(Duration::from_secs(24 * 60 * 60));
    for index in 0..entries {
        cache.set(address(index), 0, "benchmark");
    }
    cache
}

fn bench_insertions(c: &mut Criterion) {
    let mut group = c.benchmark_group("reputation_cache_insert_1000");
    group.sample_size(10);
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));
    group.throughput(Throughput::Elements(u64::from(INSERTIONS)));

    for entries in [5_000, 10_000, 20_000] {
        group.bench_with_input(
            BenchmarkId::from_parameter(entries),
            &entries,
            |b, &entries| {
                b.iter_batched(
                    || prepare(entries),
                    |cache| {
                        for index in entries..entries + INSERTIONS {
                            cache.set(black_box(address(index)), black_box(42), "benchmark");
                        }
                        black_box(cache.get(&address(entries + INSERTIONS - 1)));
                        black_box(cache)
                    },
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

criterion_group!(benches, bench_insertions);
criterion_main!(benches);
