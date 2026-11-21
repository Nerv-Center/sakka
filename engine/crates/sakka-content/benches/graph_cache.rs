//! Benchmark the home-preview graph load: rebuilding the whole `ContentGraph`
//! from disk every call (the pre-cache behaviour, on every debounced editor
//! keystroke) vs. a warm `load_cached` hit (signature check + `Arc::clone`).
//!
//! Run: `cargo bench -p sakka-content --bench graph_cache`
//! (add `-- --quick` on a tight RAM disk to shrink sample time).

#![allow(
    clippy::unwrap_used,
    reason = "benchmark code; a failed setup should abort the run"
)]

use std::{hint::black_box, path::Path};

use criterion::{Criterion, criterion_group, criterion_main};
use sakka_content::config::SiteConfig;
use sakka_content::content::graph::ContentGraph;

/// Build a synthetic site of `spaces × cats_per_space × posts_per_cat` posts so
/// the cold-load path does a realistic amount of directory walking, file
/// reading, and frontmatter parsing — the cost a warm cache avoids.
fn build_synthetic_site(root: &Path, spaces: usize, cats_per_space: usize, posts_per_cat: usize) {
    std::fs::create_dir_all(root).unwrap();
    std::fs::write(
        root.join("sakka.toml"),
        "title = \"Bench\"\nbase_url = \"\"\n",
    )
    .unwrap();
    let content = root.join("content");
    for s in 0..spaces {
        for c in 0..cats_per_space {
            let cat = content.join(format!("space{s}")).join(format!("cat{c}"));
            std::fs::create_dir_all(&cat).unwrap();
            for p in 0..posts_per_cat {
                let body = format!(
                    "---\ntitle = \"Post {s}-{c}-{p}\"\ndate = \"2026-01-{:02}\"\n\
                     tags = [\"alpha\", \"beta\"]\nsummary = \"Synthetic post for benching.\"\n---\n\
                     = Heading {p}\n\nSome body text for post {p} in category {c} of space {s}. \
                     Lorem ipsum dolor sit amet, consectetur adipiscing elit.",
                    (p % 28) + 1
                );
                std::fs::write(cat.join(format!("post{p}.typ")), body).unwrap();
            }
        }
    }
}

fn bench_graph_load(c: &mut Criterion) {
    // 2 spaces × 5 categories × 20 posts = 200 posts.
    let tmp = std::env::temp_dir().join(format!("sakka-graph-bench-{}", std::process::id()));
    std::fs::remove_dir_all(&tmp).ok();
    build_synthetic_site(&tmp, 2, 5, 20);
    let content_dir = tmp.join("content");

    let mut group = c.benchmark_group("graph_load_200_posts");

    // Baseline: rebuild the entire graph from disk every iteration — what the
    // home-preview endpoints did on every debounced keystroke before caching.
    group.bench_function("cold_load", |b| {
        b.iter(|| {
            let config = SiteConfig::load(&tmp).unwrap();
            let graph = ContentGraph::load(black_box(&content_dir), config, false, None).unwrap();
            black_box(graph);
        });
    });

    // Warm cache: SiteConfig::load (paid by both paths) + signature walk/stat of
    // every input + a HashMap lookup + Arc::clone. Prime the cache once first.
    let config = SiteConfig::load(&tmp).unwrap();
    let _ = ContentGraph::load_cached(&tmp, config, false, None).unwrap();
    group.bench_function("warm_cached", |b| {
        b.iter(|| {
            let config = SiteConfig::load(&tmp).unwrap();
            let graph = ContentGraph::load_cached(black_box(&tmp), config, false, None).unwrap();
            black_box(graph);
        });
    });

    group.finish();
    std::fs::remove_dir_all(&tmp).ok();
}

criterion_group!(benches, bench_graph_load);
criterion_main!(benches);
