//! Measures production image sanitization and unrelated-task response latency.
//! Fixtures and runtimes are prepared outside measurements; no files are written.
//! The scheduler probe uses a single async worker and one admitted CPU job.

#![allow(
    clippy::unwrap_used,
    reason = "benchmark code; a failed setup should abort the run"
)]

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use sakka_media::convert::sanitize_image;
use std::{
    hint::black_box,
    io::Cursor,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::Semaphore};

fn fixture(side: u32) -> Arc<Vec<u8>> {
    // Stable textured pixels avoid a tiny, uniformly colored compressed input.
    let pixels = image::RgbImage::from_fn(side, side, |x, y| {
        let mixed = x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663);
        image::Rgb([mixed as u8, (mixed >> 8) as u8, (mixed >> 16) as u8])
    });
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(pixels)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    Arc::new(bytes.into_inner())
}

fn bench_sanitize(c: &mut Criterion) {
    let mut group = c.benchmark_group("image_sanitize_cpu");
    group.sample_size(10);
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));
    for side in [1024_u32, 4096] {
        let png = fixture(side);
        group.throughput(Throughput::Elements(u64::from(side) * u64::from(side)));
        group.bench_with_input(BenchmarkId::new("png", side), &png, |b, png| {
            b.iter(|| black_box(sanitize_image(black_box(png), "fixture.png").unwrap()));
        });
    }
    group.finish();
}

async fn response_latency(
    png: Arc<Vec<u8>>,
    admission: Arc<Semaphore>,
    blocking: bool,
) -> Duration {
    let (started, ready) = tokio::sync::oneshot::channel();
    let before = Instant::now();
    let job = tokio::spawn(async move {
        let permit = admission.acquire_owned().await.unwrap();
        // Wakes the unrelated waiting task immediately before CPU work starts.
        // On a single-thread runtime inline work prevents that task resuming.
        started.send(()).unwrap();
        if blocking {
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                black_box(sanitize_image(&png, "fixture.png").unwrap());
            })
            .await
            .unwrap();
        } else {
            let _permit = permit;
            black_box(sanitize_image(&png, "fixture.png").unwrap());
        }
    });
    ready.await.unwrap();
    let latency = before.elapsed();
    // Complete every job before the next sample: no accumulating work queue.
    job.await.unwrap();
    latency
}

fn bench_scheduler(c: &mut Criterion) {
    let runtime: Runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let admission = Arc::new(Semaphore::new(1));
    let mut group = c.benchmark_group("image_sanitize_async_job_completion");
    group.sample_size(10);
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));
    // Criterion measures full job completion, so its iteration calibration is
    // proportional to real wall time even when unrelated-task latency is tiny.
    // Record that separate probe metric with bounded, constant storage.
    for side in [1024_u32, 4096] {
        let png = fixture(side);
        for (name, blocking) in [("inline", false), ("spawn_blocking_admission_1", true)] {
            let mut probes = 0_u64;
            let mut total_latency = Duration::ZERO;
            let mut max_latency = Duration::ZERO;
            group.bench_function(BenchmarkId::new(name, side), |b| {
                b.iter(|| {
                    let latency = runtime.block_on(response_latency(
                        png.clone(),
                        admission.clone(),
                        blocking,
                    ));
                    probes += 1;
                    total_latency += latency;
                    max_latency = max_latency.max(latency);
                });
            });
            eprintln!(
                "probe {name}/{side}: n={probes}, mean={:?}, max={max_latency:?} (includes warmup)",
                total_latency.div_f64(probes as f64),
            );
        }
    }
    group.finish();
}

criterion_group!(benches, bench_sanitize, bench_scheduler);
criterion_main!(benches);
