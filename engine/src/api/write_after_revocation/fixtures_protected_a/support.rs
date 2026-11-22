//! Setup helpers shared by the protected-route fixtures.
//!
//! Setup requests go through the real router as a seeded account and panic
//! unless they answer 2xx. Ids the server chooses are recorded with
//! `World::set` for the request builder to read back.

use crate::api::write_after_revocation::world::{Actor, World};
use axum::body::Body;
use axum::http::{Request, header};
use http_body_util::BodyExt;
use sakka_content::content::source_envelope::SourceEnvelope;
use serde_json::{Value, json};
use tower::ServiceExt;

pub(super) const BOUNDARY: &str = "waw-upload-boundary";
pub(super) const MULTIPART: &str = "multipart/form-data; boundary=waw-upload-boundary";

pub(super) fn request_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// A post source with TOML front matter, as the editor saves it.
pub(super) fn raw_post(title: &str, body: &str) -> String {
    format!("---\ntitle = \"{title}\"\ndate = \"2026-10-27\"\n---\n{body}\n")
}

/// The editor's JSON draft for `raw_post(title, body)`.
pub(super) fn document(title: &str, body: &str) -> Value {
    serde_json::to_value(
        SourceEnvelope::parse(raw_post(title, body))
            .expect("synthetic source")
            .draft(),
    )
    .expect("draft JSON")
}

/// Send a raw-bodied setup request as `actor`; panic unless it answers 2xx.
/// Returns the JSON body, or `Value::Null` when it is not JSON.
pub(super) async fn setup_raw(
    world: &World,
    actor: Actor,
    uri: &str,
    content_type: &str,
    bytes: Vec<u8>,
) -> Value {
    let request = Request::builder()
        .method("POST")
        .uri(uri)
        .header(
            header::COOKIE,
            format!("sakka_session={}", world.account(actor).session),
        )
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(bytes))
        .expect("setup request");
    let response = world.app.clone().oneshot(request).await.expect("router");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .map(|body| body.to_bytes())
        .unwrap_or_default();
    assert!(
        status.is_success(),
        "setup POST {uri} returned {status}: {}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

/// Run the build queue until every queued publication is applied.
pub(super) async fn build(world: &World) {
    world.state.build_queue.build().await.expect("setup build");
}

/// Create a post document in `space` as `actor` and record its id as `post`.
pub(super) async fn create_document(world: &World, actor: Actor, space: &str, slug: &str) {
    let created = world
        .setup_as(
            actor,
            "POST",
            &format!("/spaces/{space}/post-documents"),
            Some(json!({
                "requestId": request_id(),
                "draftSessionId": request_id(),
                "category": "general",
                "slug": slug,
                "document": document("Synthetic", "First text"),
            })),
        )
        .await;
    world.set("post", created["postId"].as_str().expect("created postId"));
}

/// A multipart body with one small PDF file and, when given, the `space`
/// field.
pub(super) fn pdf_upload(space: Option<&str>, filename: &str) -> Vec<u8> {
    let mut body = String::new();
    if let Some(space) = space {
        body.push_str(&format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"space\"\r\n\r\n{space}\r\n"
        ));
    }
    body.push_str(&format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\
         Content-Type: application/pdf\r\n\r\n%PDF-1.4 synthetic\r\n--{BOUNDARY}--\r\n"
    ));
    body.into_bytes()
}
