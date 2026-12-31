//! An SVG file with an inline script, stored in the media folder with its
//! media row as an older upload validator would have left it, read by an
//! anonymous visitor at `/media/<file>.svg`.
//!
//! The reader routes are wrapped in the same outer layers the server uses,
//! with the security headers of a `sakka.toml` that sets no `[headers]`, of
//! one whose policy allows inline scripts on the site's pages, and of one that
//! sends no policy. Asserts for each that the answer either makes the browser
//! download the file (`Content-Disposition: attachment`) or carries a
//! Content-Security-Policy under which the file's inline script cannot run,
//! and that a drawing opened by itself keeps the styles written in it.

use axum::http::{Method, StatusCode, header};
use sha2::Digest;

use crate::api::admission_attacks::{Harness, WAN, request};

/// Policies an operator can set for the site: the default, one that allows an
/// inline script on every page, and none.
const SITE_POLICIES: [Option<&str>; 3] = [
    None,
    Some("default-src 'self'; script-src 'self' 'unsafe-inline'"),
    Some(""),
];

const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><script>document.title = "ran"</script></svg>"#;

/// Whether `policy` stops an inline `<script>` in the document it covers:
/// a `sandbox` directive without `allow-scripts`, or a script source list
/// (`script-src`, else `default-src`) without `'unsafe-inline'`.
fn blocks_inline_script(policy: &str) -> bool {
    let directives: Vec<(String, String)> = policy
        .split(';')
        .filter_map(|directive| {
            let directive = directive.trim();
            if directive.is_empty() {
                return None;
            }
            let (name, sources) = directive.split_once(' ').unwrap_or((directive, ""));
            Some((name.to_ascii_lowercase(), sources.to_ascii_lowercase()))
        })
        .collect();
    let sources = |name: &str| {
        directives
            .iter()
            .find(|(directive, _)| directive == name)
            .map(|(_, sources)| sources.clone())
    };
    if let Some(sandbox) = sources("sandbox")
        && !sandbox
            .split_whitespace()
            .any(|flag| flag == "allow-scripts")
    {
        return true;
    }
    sources("script-src")
        .or_else(|| sources("default-src"))
        .is_some_and(|list| {
            !list
                .split_whitespace()
                .any(|source| source == "'unsafe-inline'")
        })
}

#[test]
fn the_inline_script_rule_reads_the_policy_it_is_given() {
    assert!(blocks_inline_script(
        "default-src 'self'; script-src 'self'"
    ));
    assert!(blocks_inline_script("default-src 'none'"));
    assert!(blocks_inline_script("sandbox; default-src *"));
    assert!(!blocks_inline_script("script-src 'self' 'unsafe-inline'"));
    assert!(!blocks_inline_script("img-src 'self'"));
    assert!(!blocks_inline_script(
        "sandbox allow-scripts; script-src * 'unsafe-inline'"
    ));
}

#[tokio::test]
async fn a_stored_svg_with_a_script_never_runs_it_in_the_reader() {
    for site_policy in SITE_POLICIES {
        open_the_drawing(site_policy).await;
    }
}

async fn open_the_drawing(site_policy: Option<&str>) {
    let h = Harness::new().await;
    let media = h.state.project_dir.join("media");
    std::fs::create_dir_all(&media).unwrap();
    std::fs::write(media.join("legacy-drawing.svg"), SVG).unwrap();
    sakka_db::media::upsert(
        h.pool(),
        &sakka_db::media::MediaRow {
            filename: "legacy-drawing.svg".into(),
            content_type: "image/svg+xml".into(),
            size: SVG.len() as i64,
            sha256: sha2::Sha256::digest(SVG)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            uploaded_at: 1,
            uploaded_by: Some(h.operator_id),
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let security_headers: axum::http::HeaderMap =
        mamori::security_headers::resolve_security_headers(
            &mamori::security_headers::HeadersConfig {
                content_security_policy: site_policy.map(str::to_owned),
                ..Default::default()
            },
            "http://localhost",
        )
        .unwrap()
        .into_iter()
        .collect();
    let site = crate::serve::web_config::outer(
        crate::serve::test_public_site(h.state.clone()),
        h.state.clone(),
        security_headers,
        Vec::new(),
        &Default::default(),
    )
    .into_router();

    let response = tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        tower::ServiceExt::oneshot(
            site,
            request(Method::GET, "/media/legacy-drawing.svg", WAN, None, None),
        ),
    )
    .await
    .expect("request finished")
    .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let body = String::from_utf8_lossy(&body);
    assert_eq!(
        status,
        StatusCode::OK,
        "the stored SVG was not served: {body}"
    );
    assert!(
        body.contains("<script>"),
        "the served bytes are not the stored file"
    );

    let attachment = headers
        .get(header::CONTENT_DISPOSITION)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("attachment")
        });
    let policies: Vec<String> = headers
        .get_all(header::CONTENT_SECURITY_POLICY)
        .iter()
        .filter_map(|value| value.to_str().ok().map(str::to_owned))
        .collect();
    // Every policy a response carries applies, so one that blocks is enough.
    let blocked = policies.iter().any(|policy| blocks_inline_script(policy));
    assert!(
        attachment || blocked,
        "with the site policy {site_policy:?} the SVG is served inline and its script can run: \
         Content-Type {:?}, Content-Security-Policy {policies:?}, Content-Disposition {:?}",
        headers.get(header::CONTENT_TYPE),
        headers.get(header::CONTENT_DISPOSITION),
    );
    assert!(
        policies
            .iter()
            .all(|policy| policy.contains("style-src") && policy.contains("'unsafe-inline'")),
        "with the site policy {site_policy:?} a drawing loses its own styles: {policies:?}"
    );
}
