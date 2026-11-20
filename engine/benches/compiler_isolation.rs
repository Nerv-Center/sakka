//! Measures article compilation and bounded protocol transfer separately.

#![allow(
    clippy::unwrap_used,
    reason = "benchmark code; a failed setup should abort the run"
)]

use criterion::Criterion;
use sakka_content::compiler::typst_compiler::{compile_typst, default_spoiler_labels_json};
use std::hint::black_box;
use std::time::Duration;

#[path = "../src/compiler_process/mod.rs"]
// The benchmark intentionally uses the production compile path and SVG validation.
#[allow(
    dead_code,
    unused_imports,
    reason = "the bench compiles the whole compiler_process module but uses only part of it"
)]
mod compiler_process;

// Measure the production codec over real anonymous pipes, separately from
// sandbox creation and Typst. Transfer includes EOF and thread cleanup.
fn transport(c: &mut Criterion) {
    let mut group = c.benchmark_group("compiler_transport");
    group.sample_size(30);
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));
    for (name, body, modules) in [
        ("small", "= Hello".to_owned(), vec![]),
        (
            "many_helpers",
            "= Hello".to_owned(),
            (0..256)
                .map(|n| (format!("helper{n}.typ"), "#let x = 1".repeat(16)))
                .collect(),
        ),
        (
            "maximum_source",
            "x".repeat(compiler_process::MAX_DOCUMENT_BYTES),
            vec![(
                "helper.typ".to_owned(),
                "x".repeat(compiler_process::MAX_DOCUMENT_BYTES),
            )],
        ),
    ] {
        let request = compiler_process::CompileRequest {
            data: vec![],
            body,
            modules,
            spoiler_labels_json: "{}".into(),
            media_base: "/media".into(),
        };
        group.bench_function(name, |b| {
            b.iter(|| {
                let (mut input, mut output) = std::io::pipe().unwrap();
                std::thread::scope(|scope| {
                    let reader = scope.spawn(move || {
                        compiler_process::protocol::read_request(&mut input).unwrap()
                    });
                    compiler_process::protocol::write_request(&mut output, black_box(&request))
                        .unwrap();
                    drop(output);
                    assert_eq!(reader.join().unwrap(), request);
                });
            });
        });
    }
    group.finish();
}

fn compilation(c: &mut Criterion) {
    let isolated = std::env::var_os("SAKKA_BENCH_ISOLATED").is_some();
    let labels = default_spoiler_labels_json();
    let modules = vec![(
        "helpers.typ".to_owned(),
        "#let greet(name) = [Hello, #name!]".to_owned(),
    )];
    let small = include_str!("fixtures/compiler/small.typ");
    let large = (0..60)
        .map(|n| format!("\n== Section {n}\n{small}\n"))
        .collect::<String>();
    let mut group = c.benchmark_group("compiler");
    group.sample_size(10);
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));
    for (name, source) in [("small", small), ("large", large.as_str())] {
        group.bench_function(name, |b| {
            b.iter(|| {
                let html = if isolated {
                    compiler_process::supervisor::shared()
                        .compile(
                            compiler_process::CompileRequest {
                                data: vec![],
                                body: black_box(source).to_owned(),
                                modules: modules.clone(),
                                spoiler_labels_json: labels.clone(),
                                media_base: "/media".into(),
                            },
                            compiler_process::supervisor::CancelSignal::default(),
                        )
                        .unwrap()
                } else {
                    compile_typst(black_box(source), &modules, &labels, "/media").unwrap()
                };
                black_box(html)
            });
        });
    }
    group.finish();
    if isolated {
        c.bench_function("compiler_process_startup", |b| {
            b.iter(|| {
                let workspace = tempfile::tempdir().unwrap();
                let mut process = compiler_process::os::spawn(compiler_process::os::LaunchSpec {
                    executable: std::env::current_exe().unwrap(),
                    args: vec![compiler_process::worker::WORKER_ARGUMENT.into()],
                    policy: compiler_process::ProcessPolicy::Compiler,
                    limits: compiler_process::ProcessLimits::COMPILER,
                    workspace: workspace.path().to_owned(),
                    runtime_reads: vec![],
                })
                .unwrap();
                // Invalid protocol input exits before Typst runs. Include full
                // launch/reap/ACL cleanup cost, not just CreateProcess time.
                drop(process.take_stdin());
                let deadline = std::time::Instant::now() + Duration::from_secs(30);
                while !process.poll().unwrap().exited && std::time::Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(1));
                }
                process.terminate_and_reap().unwrap();
            });
        });
    }
}

// The worker case adds launch, IPC and reap to the same validation, so the
// difference between the two is the cost of isolating one upload.
fn svg_validation(c: &mut Criterion) {
    let svg: &'static [u8] =
        include_bytes!("../scaffold/themes/vanilla-base/static/licenses/gfdl.svg");
    // An accepted file walks every element; a refused one can stop at the first.
    assert!(sakka_content::svg::is_static_svg(svg));
    let mut group = c.benchmark_group("svg_validation");
    group.sample_size(30);
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));
    group.bench_function("in_process", |b| {
        b.iter(|| black_box(sakka_content::svg::is_static_svg(black_box(svg))));
    });
    if std::env::var_os("SAKKA_BENCH_ISOLATED").is_some() {
        group.bench_function("worker", |b| {
            b.iter(|| {
                black_box(
                    compiler_process::supervisor::svg_validator()
                        .validate_svg(
                            black_box(svg),
                            compiler_process::supervisor::CancelSignal::default(),
                        )
                        .unwrap(),
                )
            });
        });
    }
    group.finish();
}

fn main() {
    if let Some(result) =
        compiler_process::worker::dispatch_worker(&std::env::args_os().collect::<Vec<_>>())
    {
        if let Err(error) = result {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    let mut criterion = Criterion::default().configure_from_args();
    transport(&mut criterion);
    compilation(&mut criterion);
    svg_validation(&mut criterion);
    criterion.final_summary();
}
