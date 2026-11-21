//! Production local upload throughput and unrelated async-task wake latency.
//! Fixed source and runtime are prepared once. Each iteration gets a fresh
//! destination and fixed-cardinality manifest outside the measured operation.
//! Scratch occupancy is bounded below 160 MiB; results go to Cargo's target.

#![allow(
    clippy::unwrap_used,
    reason = "benchmark code; a failed setup should abort the run"
)]

use criterion::{BatchSize, BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use sakka_media::{MediaBackend, local::LocalBackend};
use std::{
    hint::black_box,
    path::PathBuf,
    time::{Duration, Instant},
};

fn scratch() -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join("target/criterion/local-upload-scratch");
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn bench_upload(c: &mut Criterion) {
    let scratch = scratch();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut group = c.benchmark_group("local_upload_new");
    group.sample_size(10);
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));
    for mib in [1_usize, 50] {
        let data = vec![42_u8; mib * 1024 * 1024];
        for manifest_entries in [0, 10_000] {
            let manifest: std::collections::HashMap<_, _> = (0..manifest_entries)
                .map(|index| (format!("fixture-{index}.bin"), "0".repeat(64)))
                .collect();
            let manifest_json =
                serde_json::to_vec(&serde_json::json!({"files": manifest})).unwrap();
            let mut probes = 0_u64;
            let mut total_latency = Duration::ZERO;
            let mut max_latency = Duration::ZERO;
            group.throughput(Throughput::Bytes(data.len() as u64));
            group.bench_function(
                BenchmarkId::new(format!("{mib}MiB"), manifest_entries),
                |b| {
                    b.iter_batched(
                        || {
                            let root = tempfile::tempdir_in(&scratch).unwrap();
                            std::fs::create_dir(root.path().join("media")).unwrap();
                            std::fs::write(
                                root.path().join("media/.manifest.json"),
                                &manifest_json,
                            )
                            .unwrap();
                            root
                        },
                        |root| {
                            let before = Instant::now();
                            let (ready, receive) = tokio::sync::oneshot::channel();
                            let source = &data;
                            let latency = runtime.block_on(async {
                                let upload = async {
                                    ready.send(()).unwrap();
                                    LocalBackend::new(root.path())
                                        .upload_new(
                                            "new.bin",
                                            black_box(source),
                                            "application/octet-stream",
                                        )
                                        .await
                                        .unwrap()
                                };
                                let probe = async {
                                    receive.await.unwrap();
                                    before.elapsed()
                                };
                                let (entry, latency) = tokio::join!(biased; upload, probe);
                                black_box(entry);
                                latency
                            });
                            probes += 1;
                            total_latency += latency;
                            max_latency = max_latency.max(latency);
                            // Return the directory so Criterion drops/cleans it
                            // outside its timing interval, never accumulate files.
                            black_box(root)
                        },
                        BatchSize::PerIteration,
                    );
                },
            );
            eprintln!(
                "wake probe {mib}MiB/manifest={manifest_entries}: n={probes}, mean={:?}, max={max_latency:?} (includes warmup)",
                total_latency.div_f64(probes as f64)
            );
        }
    }
    group.finish();
}

criterion_group!(benches, bench_upload);
criterion_main!(benches);
