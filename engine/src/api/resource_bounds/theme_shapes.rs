//! Theme stylesheets past the parser limits, saved by the operator through
//! `PUT /themes/{name}/files/{path}`, which does not check CSS. The site build
//! minifies each theme stylesheet and must refuse the shapes while the server
//! keeps answering; the editor preview bundles the theme's imports and must
//! refuse imports nested too deep. The largest bundle the import cap allows is
//! measured in the preview and in the build.

use super::support::{
    Instance, MEMORY_BUDGET, MIB, PROBE_DELAY, STALL_BUDGET, alone_with, default_theme_source,
    health, json_request, peak_growth, probe_while, request, send,
};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use sakka_css::imports::{MAX_BUNDLE_BYTES, MAX_IMPORT_DEPTH, inline_local_imports};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const THEME: &str = "rb-shapes";
/// How long the build may take; past it the test fails rather than hangs.
const BUILD_LIMIT: Duration = Duration::from_secs(600);

/// The shapes past the parser limits, one file each, named for the limit.
fn past_limits() -> Vec<(&'static str, String)> {
    let grid = format!("a{{grid:{}x{}}}", "calc(".repeat(10), ")".repeat(10));
    vec![
        (
            "depth.css",
            format!("{}{}", "a{".repeat(33), "}".repeat(33)),
        ),
        (
            "parens.css",
            format!("a{{width:{}1px{}}}", "calc(".repeat(11), ")".repeat(11)),
        ),
        (
            "terms.css",
            format!("a{{width:calc({}1px)}}", "1px + ".repeat(33)),
        ),
        (
            "cost.css",
            grid.repeat((2 * MIB as usize - 1024) / grid.len()),
        ),
    ]
}

/// `style.css` importing a chain of `depth` files, each importing the next.
fn import_chain(depth: usize) -> Vec<(String, String)> {
    let mut files = Vec::new();
    for level in 1..=depth {
        let next = if level < depth {
            format!(
                "@import \"chain-{}.css\" layer(chain{});\n",
                level + 1,
                level + 1
            )
        } else {
            String::new()
        };
        files.push((
            format!("chain-{level}.css"),
            format!("{next}.chain-{level}{{color:red}}\n"),
        ));
    }
    files
}

/// An instance whose public space uses [`THEME`], a copy of the default theme.
async fn themed() -> Instance {
    let instance = Instance::build().await;
    instance.install_default_theme();
    instance.install_space_theme(THEME).await;
    instance
}

/// The default theme's stylesheet with `imports` as its leading statements.
fn entry_sheet(imports: &str) -> String {
    let base = std::fs::read_to_string(default_theme_source().join("static/style.css"))
        .expect("default theme stylesheet");
    format!("{imports}{base}")
}

/// Request a site build through `POST /build` and wait for it, sending
/// `GET /health` every [`PROBE_DELAY`] meanwhile. Returns the build's final
/// state and the latest any probe was answered after it was due.
async fn build_while_probing(instance: &Instance) -> (serde_json::Value, Duration) {
    let (status, started) = send_json(
        instance,
        json_request(&instance.admin, "POST", "/build", &serde_json::json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    let id = started["id"].as_str().expect("build id").to_owned();
    let began = Instant::now();
    let mut latest = Duration::ZERO;
    loop {
        let due = tokio::time::Instant::now() + PROBE_DELAY;
        tokio::time::sleep_until(due).await;
        let probe = send(&instance.app, health()).await;
        assert!(probe.status.is_success(), "probe: {probe:?}");
        latest = latest.max(due.elapsed());
        let (status, operation) = send_json(
            instance,
            request(
                &instance.admin,
                "GET",
                &format!("/build/{id}"),
                None,
                Body::empty(),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{operation}");
        if matches!(operation["status"].as_str(), Some("succeeded" | "failed")) {
            return (operation, latest);
        }
        assert!(
            began.elapsed() < BUILD_LIMIT,
            "build still running: {operation}"
        );
    }
}

async fn send_json(instance: &Instance, sent: Request<Body>) -> (StatusCode, serde_json::Value) {
    use http_body_util::BodyExt;
    use tower::ServiceExt;
    let response = instance.app.clone().oneshot(sent).await.expect("router");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

/// The bytes of each file named `name` that the build wrote outside the
/// project's `themes/`.
fn built(instance: &Instance, name: &str) -> Vec<Vec<u8>> {
    let themes = instance.state.project_dir.join("themes");
    walkdir::WalkDir::new(&instance.state.project_dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry.file_type().is_file()
                && entry.file_name() == name
                && !entry.path().starts_with(&themes)
        })
        .map(|entry| std::fs::read(entry.path()).expect("built file"))
        .collect()
}

#[tokio::test]
async fn a_build_refuses_theme_css_past_the_parser_limits_while_the_server_answers() {
    let instance = themed().await;
    for (name, css) in past_limits() {
        instance
            .save_theme_file(THEME, &format!("static/{name}"), &css)
            .await;
    }
    let (operation, latest) = build_while_probing(&instance).await;
    eprintln!("build {operation}; slowest probe answer {latest:?}");
    assert_eq!(operation["status"], "succeeded", "{operation}");
    for (name, css) in past_limits() {
        let copies = built(&instance, name);
        assert!(!copies.is_empty(), "the build did not publish {name}");
        for copy in copies {
            assert!(
                copy == css.as_bytes(),
                "{name} was rewritten by the minifier"
            );
        }
    }
    assert!(
        latest <= STALL_BUDGET,
        "a probe waited {latest:?} while the build ran"
    );
}

#[tokio::test]
async fn a_preview_refuses_theme_imports_nested_too_deep() {
    let instance = themed().await;
    let chain = import_chain(MAX_IMPORT_DEPTH + 1);
    for (name, css) in &chain {
        instance
            .save_theme_file(THEME, &format!("static/{name}"), css)
            .await;
    }
    instance
        .save_theme_file(
            THEME,
            "static/style.css",
            &entry_sheet("@import \"chain-1.css\" layer(chain1);\n"),
        )
        .await;
    let probed = probe_while(&instance.app, instance.theme_preview(THEME)).await;
    eprintln!(
        "{} nested imports: preview {} after {:?}, probe {:?} late",
        chain.len(),
        probed.answer.status,
        probed.took,
        probed.probe_late
    );
    assert!(probed.answer.status.is_success(), "{}", probed.answer.start);
    assert!(
        probed.took < Duration::from_secs(2),
        "preview took {:?}",
        probed.took
    );
    assert!(
        !probed.stalled(),
        "held the thread {:?}",
        probed.thread_held
    );
}

/// How many files the largest bundle has besides the entry sheet.
const LEVELS: usize = 14;
/// The rule the last of those files repeats.
const LEAF_RULE: &str = ".leaf{color:red}\n";
/// The imports put ahead of the default theme's own.
const BUNDLE_ENTRY: &str =
    "@import \"chain-1.css\" layer(a1);\n@import \"chain-1.css\" layer(b1);\n";
/// Where the parent process passes [`largest_leaf_rules`] to the child that
/// measures, so the search's own allocations stay out of the child's peak.
const LEAF_RULES: &str = "SAKKA_RESOURCE_BOUNDS_LEAF_RULES";

/// The files [`BUNDLE_ENTRY`] loads, the last holding `leaf_rules` copies of
/// [`LEAF_RULE`].
fn bundle_files(leaf_rules: usize) -> Vec<(String, String)> {
    (1..=LEVELS)
        .map(|level| {
            let next = level + 1;
            let body = if level < LEVELS {
                format!(
                    "@import \"chain-{next}.css\" layer(a{next});\n\
                     @import \"chain-{next}.css\" layer(b{next});\n"
                )
            } else {
                LEAF_RULE.repeat(leaf_rules)
            };
            (format!("chain-{level}.css"), body)
        })
        .collect()
}

/// The most leaf rules for which the theme still bundles with `MARGIN` bytes
/// to spare. The bundler counts every inlined file in full, the import lines
/// it replaces included, so the count is found by asking it rather than from
/// the output's length.
fn largest_leaf_rules() -> usize {
    /// Room left under the cap for the layer the build wraps loose rules in.
    const MARGIN: usize = 64 * 1024;
    let static_dir = default_theme_source().join("static");
    let padded_entry = format!("{}{}", entry_sheet(BUNDLE_ENTRY), " ".repeat(MARGIN));
    let fits = |leaf_rules: usize| {
        let by_path: HashMap<_, _> = bundle_files(leaf_rules).into_iter().collect();
        inline_local_imports(&padded_entry, "theme", &|path| {
            by_path
                .get(path)
                .cloned()
                .or_else(|| std::fs::read_to_string(static_dir.join(path)).ok())
        })
        .is_ok()
    };
    let per_rule = (1_usize << LEVELS) * LEAF_RULE.len();
    let (mut fitting, mut too_many) = (0, MAX_BUNDLE_BYTES / per_rule + 1);
    assert!(
        fits(fitting),
        "the chain without leaf rules does not bundle"
    );
    assert!(
        !fits(too_many),
        "{too_many} leaf rules bundle within the cap"
    );
    while too_many - fitting > 1 {
        let middle = (fitting + too_many) / 2;
        if fits(middle) {
            fitting = middle;
        } else {
            too_many = middle;
        }
    }
    fitting
}

/// Run `test` alone, passing it [`largest_leaf_rules`] found in this process.
fn alone_with_leaf_rules(test: &str) -> bool {
    alone_with(module_path!(), test, || {
        vec![(LEAF_RULES, largest_leaf_rules().to_string())]
    })
}

/// Save the largest bundle's files, with the leaf rule count the parent
/// process passed, then the entry sheet that imports them.
async fn save_largest_bundle(instance: &Instance) {
    let leaf_rules = std::env::var(LEAF_RULES)
        .expect("the parent process passes the leaf rule count")
        .parse()
        .expect("leaf rule count");
    for (name, css) in &bundle_files(leaf_rules) {
        instance
            .save_theme_file(THEME, &format!("static/{name}"), css)
            .await;
    }
    instance
        .save_theme_file(THEME, "static/style.css", &entry_sheet(BUNDLE_ENTRY))
        .await;
}

#[tokio::test]
async fn a_preview_of_the_largest_theme_bundle_leaves_server_memory_flat() {
    if !alone_with_leaf_rules("a_preview_of_the_largest_theme_bundle_leaves_server_memory_flat") {
        return;
    }
    let instance = themed().await;
    save_largest_bundle(&instance).await;
    let (growth, answer) = peak_growth(send(&instance.app, instance.theme_preview(THEME))).await;
    eprintln!(
        "preview of a {} MiB bundle: status {}, peak memory grew by {} MiB",
        MAX_BUNDLE_BYTES as u64 / MIB,
        answer.status,
        growth / MIB
    );
    assert!(answer.status.is_success(), "{}", answer.start);
    // The bundle itself is held, by design up to the import cap.
    assert!(
        growth < MEMORY_BUDGET + MAX_BUNDLE_BYTES as u64,
        "peak memory grew by {} MiB",
        growth / MIB
    );
}

#[tokio::test]
async fn a_build_of_the_largest_theme_bundle_leaves_server_memory_flat() {
    if !alone_with_leaf_rules("a_build_of_the_largest_theme_bundle_leaves_server_memory_flat") {
        return;
    }
    let instance = themed().await;
    // A build of the default theme first, so the growth below is what the
    // bundle adds to a build, not the build itself.
    let (first, _) = build_while_probing(&instance).await;
    assert_eq!(first["status"], "succeeded", "{first}");
    save_largest_bundle(&instance).await;
    let (growth, (operation, latest)) = peak_growth(build_while_probing(&instance)).await;
    eprintln!(
        "build with a {} MiB bundle: {operation}; peak memory grew by {} MiB past the \
         first build; slowest probe answer {latest:?}",
        MAX_BUNDLE_BYTES as u64 / MIB,
        growth / MIB
    );
    assert_eq!(operation["status"], "succeeded", "{operation}");
    // The bundle itself is held, by design up to the import cap.
    assert!(
        growth < MEMORY_BUDGET + MAX_BUNDLE_BYTES as u64,
        "peak memory grew by {} MiB",
        growth / MIB
    );
}
