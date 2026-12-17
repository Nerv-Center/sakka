//! `POST /media` with SVGs at and past the validator's limits: each is refused
//! while the server keeps answering and its own memory stays flat, since the
//! validator runs in the confined worker.

use super::support::{
    Instance, MEMORY_BUDGET, MIB, PUBLIC_SPACE, Probed, alone, costly_sheet, peak_growth,
    probe_while, request,
};
use axum::body::Body;

const SVG_OPEN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1">"#;

/// A multipart upload of `svg` as `name` into [`PUBLIC_SPACE`].
fn upload(instance: &Instance, name: &str, svg: &[u8]) -> axum::http::Request<Body> {
    let mut body = format!(
        "--svg\r\nContent-Disposition: form-data; name=\"space\"\r\n\r\n{PUBLIC_SPACE}\r\n\
         --svg\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\
         Content-Type: image/svg+xml\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(svg);
    body.extend_from_slice(b"\r\n--svg--\r\n");
    request(
        &instance.author,
        "POST",
        "/media",
        Some("multipart/form-data; boundary=svg"),
        Body::from(body),
    )
}

/// One element more than the parser's node limit of 200,000.
fn too_many_nodes() -> Vec<u8> {
    format!("{SVG_OPEN}{}</svg>", "<g/>".repeat(200_001)).into_bytes()
}

/// Elements nested one deeper than `MAX_ELEMENT_DEPTH`.
fn too_deep() -> Vec<u8> {
    let depth = sakka_content::svg::MAX_ELEMENT_DEPTH + 1;
    format!(
        "{SVG_OPEN}{}{}</svg>",
        "<g>".repeat(depth),
        "</g>".repeat(depth)
    )
    .into_bytes()
}

/// A `<style>` whose value nests one `calc(` deeper than the CSS parser
/// limit.
fn style_too_deep() -> Vec<u8> {
    let levels = 11;
    format!(
        "{SVG_OPEN}<style>rect{{width:{}1px{}}}</style></svg>",
        "calc(".repeat(levels),
        ")".repeat(levels)
    )
    .into_bytes()
}

/// An SVG just under the 50 MiB validator limit whose `<style>` is
/// [`costly_sheet`], so the whole sheet is parsed at the parser's worst rate.
fn largest_style() -> Vec<u8> {
    const SIZE: usize = 50 * 1024 * 1024 - 1024;
    let close = "</style></svg>";
    let mut svg = format!("{SVG_OPEN}<style>");
    svg.push_str(&costly_sheet(SIZE - svg.len() - close.len()));
    svg.push_str(close);
    svg.into_bytes()
}

fn report(shape: &str, probed: &Probed) {
    eprintln!(
        "{shape}: status {}, took {:?}, probe answered {:?} late, {}",
        probed.answer.status, probed.took, probed.probe_late, probed.answer.start
    );
}

#[tokio::test]
async fn svgs_past_the_validator_limits_are_refused_while_the_server_answers() {
    let instance = Instance::build().await;
    let mut failures = Vec::new();
    for (shape, svg) in [
        ("nodes", too_many_nodes()),
        ("depth", too_deep()),
        ("style depth", style_too_deep()),
        ("largest style", largest_style()),
    ] {
        let probed = probe_while(
            &instance.app,
            upload(&instance, &format!("{}.svg", shape.replace(' ', "-")), &svg),
        )
        .await;
        report(shape, &probed);
        // A 5xx means the validator never ran, so nothing was measured.
        if probed.answer.status.is_server_error()
            || (!probed.answer.status.is_client_error() && shape != "largest style")
        {
            failures.push(format!("{shape} answered {}", probed.answer.status));
        }
        if probed.stalled() {
            failures.push(format!("{shape} held the thread {:?}", probed.thread_held));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[tokio::test]
async fn the_largest_svg_leaves_server_memory_flat() {
    if !alone(module_path!(), "the_largest_svg_leaves_server_memory_flat") {
        return;
    }
    let instance = Instance::build().await;
    let svg = largest_style();
    let body = svg.len() as u64;
    let attack = upload(&instance, "largest.svg", &svg);
    drop(svg);
    let (growth, answer) = peak_growth(super::support::send(&instance.app, attack)).await;
    eprintln!(
        "{} MiB SVG: status {}, peak memory grew by {} MiB, {}",
        body / MIB,
        answer.status,
        growth / MIB,
        answer.start
    );
    assert!(
        !answer.status.is_server_error(),
        "the validator never ran: {}",
        answer.start
    );
    assert!(
        growth < MEMORY_BUDGET + body,
        "peak memory grew by {} MiB for a {} MiB upload",
        growth / MIB,
        body / MIB
    );
}
