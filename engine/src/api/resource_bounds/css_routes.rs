//! Page CSS at and past the parser limits, saved through the space portal
//! editor as its space admin, the lowest tier whose documents carry CSS. Every
//! page document route checks CSS through `PageDocument::validate`, which
//! `scan.rs` keeps the only way in to the parser.
//!
//! Sheets past a limit must be refused within [`REFUSAL_BUDGET`] while the
//! server keeps answering. The most costly accepted sheet is saved and its
//! timing reported: a debug build parses it many times slower than a release
//! build, so its budget is checked by the `sakka-css` `parse_limits` bench.

use super::support::{Instance, PUBLIC_SPACE, costly_sheet, json_request, probe_while};
use serde_json::json;
use std::time::Duration;

const REFUSAL_BUDGET: Duration = Duration::from_secs(2);
const PAGE_CSS: usize = 64 * 1024;

/// Blocks nested one deeper than the parser allows.
fn too_deep() -> String {
    format!("{}{}", "a{".repeat(33), "}".repeat(33))
}

/// `calc()` nested one deeper than the parser allows.
fn too_many_parens() -> String {
    format!("a{{width:{}1px{}}}", "calc(".repeat(11), ")".repeat(11))
}

/// One more `+` in a block than the parser allows. Each `+` has a space on
/// either side: `1px+1px` holds no `+` token, since `+1px` is one number.
fn too_many_terms() -> String {
    format!("a{{width:calc({}1px)}}", "1px + ".repeat(33))
}

/// Rules past the parser's cost limit for the sheet's length.
fn too_costly() -> String {
    format!("a{{grid:{}x{}}}", "calc(".repeat(10), ")".repeat(10)).repeat(8)
}

fn save(instance: &Instance, css: &str) -> axum::http::Request<axum::body::Body> {
    json_request(
        &instance.space_admin,
        "PUT",
        &format!("/spaces/{PUBLIC_SPACE}/portal/editor"),
        &json!({"draft": {"document": {"css": css}}, "expected_revision": 0}),
    )
}

#[tokio::test]
async fn page_css_past_the_parser_limits_is_refused_while_the_server_answers() {
    let instance = Instance::build().await;
    instance.install_default_theme();
    let mut failures = Vec::new();
    for (shape, css) in [
        ("depth", too_deep()),
        ("parens", too_many_parens()),
        ("terms", too_many_terms()),
        ("cost", too_costly()),
    ] {
        let probed = probe_while(&instance.app, save(&instance, &css)).await;
        eprintln!(
            "{shape}: status {}, took {:?}, probe answered {:?} late, {}",
            probed.answer.status, probed.took, probed.probe_late, probed.answer.start
        );
        if !probed.answer.status.is_client_error() {
            failures.push(format!("{shape} answered {}", probed.answer.status));
        }
        if probed.took > REFUSAL_BUDGET {
            failures.push(format!("{shape} took {:?}", probed.took));
        }
        if probed.stalled() {
            failures.push(format!("{shape} held the thread {:?}", probed.thread_held));
        }
    }
    let probed = probe_while(&instance.app, save(&instance, &costly_sheet(PAGE_CSS))).await;
    eprintln!(
        "most costly accepted sheet: status {}, took {:?}, probe answered {:?} late",
        probed.answer.status, probed.took, probed.probe_late
    );
    if !probed.answer.status.is_success() {
        failures.push(format!(
            "the most costly accepted sheet answered {}: {}",
            probed.answer.status, probed.answer.start
        ));
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
