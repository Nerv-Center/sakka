//! What `declare_layer_order` costs on a theme stylesheet that names many
//! layers in one `@layer` statement. The site build and every editor preview
//! in a theme run it on the whole bundled stylesheet, which may reach
//! `imports::MAX_BUNDLE_BYTES`; one theme file saved through the editor may
//! hold about 300,000 names.

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use sakka_css::layering::declare_layer_order;
use std::hint::black_box;

/// One `@layer` statement naming `names` layers, then one rule.
fn named_layers(names: usize) -> String {
    let list = (0..names)
        .map(|index| format!("l{index}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("@layer {list};\na{{color:red}}\n")
}

fn bench_layer_order(c: &mut Criterion) {
    let mut group = c.benchmark_group("declare_layer_order");
    group.sample_size(10);
    for names in [20_000, 60_000] {
        let css = named_layers(names);
        group.bench_with_input(BenchmarkId::from_parameter(names), &css, |b, css| {
            b.iter(|| black_box(declare_layer_order(css)));
        });
    }
    group.finish();
}

criterion_group!(benches, bench_layer_order);
criterion_main!(benches);
