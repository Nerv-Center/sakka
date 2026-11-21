//! Reproducible parser/projection costs on the same representative source.

#![allow(
    clippy::unwrap_used,
    reason = "benchmark code; a failed setup should abort the run"
)]

use criterion::{BatchSize, Criterion, Throughput, criterion_group, criterion_main};
use sakka_editor_syntax::{ByteRange, EditorSource, RawEdit};
use std::hint::black_box;
use std::time::Duration;

fn parser_projection(criterion: &mut Criterion) {
    let paragraph = "Hello Typst with words, emoji 😀 and retained source.\n\n";
    let body = paragraph.repeat(100 * 1024 / paragraph.len());
    let edits = [RawEdit {
        range: ByteRange { from: 0, to: 1 },
        expected: "H".into(),
        insert: "J".into(),
    }];
    let mut group = criterion.benchmark_group("editor_projection");
    group
        .sample_size(50)
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(3));
    group.throughput(Throughput::Bytes(body.len() as u64));
    group.bench_function("full_100k", |bench| {
        bench.iter(|| {
            let source = EditorSource::open(1, black_box(body.clone())).unwrap();
            black_box(source.project());
        });
    });
    group.bench_function("incremental_100k", |bench| {
        bench.iter_batched(
            || EditorSource::open(1, body.clone()).unwrap(),
            |mut source| {
                black_box(source.apply(1, 2, black_box(&edits)).unwrap());
            },
            BatchSize::PerIteration,
        );
    });
    let code = "#let f(x) = [#x]\n#f(42)\n\n".repeat(100 * 1024 / 25);
    let source = EditorSource::open(1, code).unwrap();
    group.bench_function("opaque_projection_100k", |bench| {
        bench.iter(|| {
            black_box(serde_json::to_vec(&source.project()).unwrap());
        });
    });
    group.finish();
}
criterion_group!(benches, parser_projection);
criterion_main!(benches);
