//! Post document authoring routes, sent by the writer.
//!
//! Routes addressed by post id carry no space, so only the credential is
//! revoked and the document lives in the private space. Routes addressed by
//! space also lose the writer's grant, and use the public space: removing a
//! member from the private space hides it, so a refused request there answers
//! 404, which the harness does not count as refused.

use super::support::{
    SetupFuture, build, call, create_document, document, recalled, record, request_id,
};
use crate::api::write_after_revocation::fixtures::{Fixture, FixtureRequest, RequestBody};
use crate::api::write_after_revocation::harness;
use crate::api::write_after_revocation::world::{
    Actor, CATEGORY, PRIVATE_SPACE, PUBLIC_POST, PUBLIC_SPACE, World,
};
use axum::http::Method;
use sakka_content::content::source_envelope::SourceEnvelope;
use serde_json::json;

fn due_tomorrow() -> String {
    sakka_content::dates::utc_seconds_z(sakka_content::dates::now_seconds() + 86_400)
        .expect("due date")
}

fn document_uri(world: &World, suffix: &str) -> String {
    format!("/post-documents/{}{suffix}", recalled(world, "post"))
}

/// One post document by the writer, at draft revision 1.
fn created(world: &World) -> SetupFuture<'_> {
    Box::pin(create_document(world, Actor::Writer, PRIVATE_SPACE, "synthetic-document"))
}

/// One post document by the writer, saved once more to draft revision 2.
fn saved_twice(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        create_document(world, Actor::Writer, PRIVATE_SPACE, "synthetic-document").await;
        call(
            world,
            Actor::Writer,
            Method::PUT,
            &document_uri(world, ""),
            Some(json!({
                "requestId": request_id(),
                "expectedRevision": "1",
                "document": document("Synthetic", "Second text"),
            })),
        )
        .await;
    })
}

/// One post document with a waiting schedule; records its version as
/// `schedule`.
fn scheduled(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        create_document(world, Actor::Writer, PRIVATE_SPACE, "synthetic-document").await;
        let schedule = call(
            world,
            Actor::Writer,
            Method::PUT,
            &document_uri(world, "/schedule"),
            Some(json!({
                "expectedRevision": "1",
                "expectedScheduleVersion": null,
                "dueAt": due_tomorrow(),
                "requestId": request_id(),
            })),
        )
        .await;
        record(
            world,
            "schedule",
            schedule["version"].as_str().expect("schedule version"),
        );
    })
}

/// Publish the document at revision 1 and build with the bundled theme, so it
/// has a live version.
async fn publish_and_build(world: &World) {
    crate::commands::restore_default_theme(&world.state.project_dir)
        .expect("restore default theme");
    call(
        world,
        Actor::Writer,
        Method::POST,
        &document_uri(world, "/publish"),
        Some(json!({"expectedRevision": "1", "requestId": request_id()})),
    )
    .await;
    build(world).await;
    let state = call(world, Actor::Writer, Method::GET, &document_uri(world, ""), None).await;
    let live = state["liveVersion"]
        .as_i64()
        .unwrap_or_else(|| panic!("document has no live version after the build: {state}"));
    record(world, "live", live.to_string());
}

/// One published post document.
fn published(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        create_document(world, Actor::Writer, PRIVATE_SPACE, "synthetic-document").await;
        publish_and_build(world).await;
    })
}

/// One published post document with a newer draft at revision 2.
fn published_with_draft(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        create_document(world, Actor::Writer, PRIVATE_SPACE, "synthetic-document").await;
        publish_and_build(world).await;
        call(
            world,
            Actor::Writer,
            Method::PUT,
            &document_uri(world, ""),
            Some(json!({
                "requestId": request_id(),
                "expectedRevision": "1",
                "document": document("Synthetic", "Unpublished change"),
            })),
        )
        .await;
    })
}

/// One post document and its exported bundle, recorded as `bundle`.
fn exported(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        create_document(world, Actor::Writer, PRIVATE_SPACE, "synthetic-document").await;
        let bundle = call(
            world,
            Actor::Writer,
            Method::GET,
            &document_uri(world, "/export?revision=1&format=bundle"),
            None,
        )
        .await;
        record(world, "bundle", bundle.to_string());
    })
}

fn document_create() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/spaces/{space}/post-documents",
        actor: Actor::Writer,
        setup: None,
        request: |_| FixtureRequest {
            uri: format!("/spaces/{PUBLIC_SPACE}/post-documents"),
            body: RequestBody::Json(json!({
                "requestId": request_id(),
                "draftSessionId": request_id(),
                "category": CATEGORY,
                "slug": "late-document",
                "document": document("Late", "Late text"),
            })),
        },
    }
}

fn document_save() -> Fixture {
    Fixture {
        method: Method::PUT,
        route: "/post-documents/{postId}",
        actor: Actor::Writer,
        setup: Some(created),
        request: |world| FixtureRequest {
            uri: document_uri(world, ""),
            body: RequestBody::Json(json!({
                "requestId": request_id(),
                "expectedRevision": "1",
                "document": document("Synthetic", "Late text"),
            })),
        },
    }
}

fn document_draft_preview() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/spaces/{space}/post-documents/preview",
        actor: Actor::Writer,
        setup: None,
        request: |_| FixtureRequest {
            uri: format!("/spaces/{PUBLIC_SPACE}/post-documents/preview"),
            body: RequestBody::Json(json!({
                "draftSessionId": request_id(),
                "document": document("Preview", "Preview text"),
                "localRevision": 1,
                "dependencyKey": "key",
            })),
        },
    }
}

fn document_restore() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/post-documents/{postId}/restore",
        actor: Actor::Writer,
        setup: Some(saved_twice),
        request: |world| FixtureRequest {
            uri: document_uri(world, "/restore"),
            body: RequestBody::Json(json!({"expectedRevision": "2", "revision": "1"})),
        },
    }
}

fn document_schedule() -> Fixture {
    Fixture {
        method: Method::PUT,
        route: "/post-documents/{postId}/schedule",
        actor: Actor::Writer,
        setup: Some(created),
        request: |world| FixtureRequest {
            uri: document_uri(world, "/schedule"),
            body: RequestBody::Json(json!({
                "expectedRevision": "1",
                "expectedScheduleVersion": null,
                "dueAt": due_tomorrow(),
                "requestId": request_id(),
            })),
        },
    }
}

fn document_schedule_cancel() -> Fixture {
    Fixture {
        method: Method::DELETE,
        route: "/post-documents/{postId}/schedule",
        actor: Actor::Writer,
        setup: Some(scheduled),
        request: |world| FixtureRequest {
            uri: document_uri(world, "/schedule"),
            body: RequestBody::Json(json!({"expectedScheduleVersion": recalled(world, "schedule")})),
        },
    }
}

fn document_first_save() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/spaces/{space}/post-documents/resolve/{category}/{slug}",
        actor: Actor::Writer,
        setup: None,
        request: |world| {
            let path = world
                .state
                .project_dir
                .join("content")
                .join(PUBLIC_SPACE)
                .join(CATEGORY)
                .join(format!("{PUBLIC_POST}.typ"));
            let raw = std::fs::read_to_string(path).expect("seeded post file");
            let source_hash = sakka_db::post_documents::source_hash(&raw);
            let mut draft = SourceEnvelope::parse(raw).expect("seeded source").draft();
            draft.body = "Adopted text".into();
            FixtureRequest {
                uri: format!(
                    "/spaces/{PUBLIC_SPACE}/post-documents/resolve/{CATEGORY}/{PUBLIC_POST}"
                ),
                body: RequestBody::Json(json!({
                    "requestId": request_id(),
                    "draftSessionId": request_id(),
                    "expectedSourceHash": source_hash,
                    "document": serde_json::to_value(draft).expect("draft JSON"),
                })),
            }
        },
    }
}

fn document_move() -> Fixture {
    Fixture {
        method: Method::PUT,
        route: "/post-documents/{postId}/location",
        actor: Actor::Writer,
        setup: Some(created),
        request: |world| FixtureRequest {
            uri: document_uri(world, "/location"),
            body: RequestBody::Json(json!({
                "expectedRevision": "1",
                "category": CATEGORY,
                "slug": "moved-document",
            })),
        },
    }
}

fn document_publish() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/post-documents/{postId}/publish",
        actor: Actor::Writer,
        setup: Some(created),
        request: |world| FixtureRequest {
            uri: document_uri(world, "/publish"),
            body: RequestBody::Json(json!({"expectedRevision": "1", "requestId": request_id()})),
        },
    }
}

fn document_unpublish() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/post-documents/{postId}/unpublish",
        actor: Actor::Writer,
        setup: Some(published),
        request: |world| {
            let live: i64 = recalled(world, "live").parse().expect("live version");
            FixtureRequest {
                uri: document_uri(world, "/unpublish"),
                body: RequestBody::Json(json!({
                    "requestId": request_id(),
                    "expectedLiveVersion": live,
                })),
            }
        },
    }
}

fn document_discard() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/post-documents/{postId}/discard",
        actor: Actor::Writer,
        setup: Some(published_with_draft),
        request: |world| FixtureRequest {
            uri: document_uri(world, "/discard"),
            body: RequestBody::Json(json!({"expectedRevision": "2"})),
        },
    }
}

fn document_remove() -> Fixture {
    Fixture {
        method: Method::DELETE,
        route: "/post-documents/{postId}",
        actor: Actor::Writer,
        setup: Some(created),
        request: |world| FixtureRequest {
            uri: document_uri(world, ""),
            body: RequestBody::Json(json!({"expectedRevision": "1", "requestId": request_id()})),
        },
    }
}

fn document_import() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/spaces/{space}/post-documents/import",
        actor: Actor::Writer,
        setup: Some(exported),
        request: |world| FixtureRequest {
            uri: format!(
                "/spaces/{PUBLIC_SPACE}/post-documents/import?category={CATEGORY}&slug=imported-document&requestId={}&draftSessionId={}",
                request_id(),
                request_id()
            ),
            body: RequestBody::Json(
                serde_json::from_str(&recalled(world, "bundle")).expect("bundle JSON"),
            ),
        },
    }
}

#[tokio::test]
async fn document_create_refuses_after_revocation() {
    harness::check(&document_create()).await;
}

#[tokio::test]
async fn document_save_refuses_after_revocation() {
    harness::check(&document_save()).await;
}

#[tokio::test]
async fn document_draft_preview_refuses_after_revocation() {
    harness::check(&document_draft_preview()).await;
}

#[tokio::test]
async fn document_restore_refuses_after_revocation() {
    harness::check(&document_restore()).await;
}

#[tokio::test]
async fn document_schedule_refuses_after_revocation() {
    harness::check(&document_schedule()).await;
}

#[tokio::test]
async fn document_schedule_cancel_refuses_after_revocation() {
    harness::check(&document_schedule_cancel()).await;
}

#[tokio::test]
async fn document_first_save_refuses_after_revocation() {
    harness::check(&document_first_save()).await;
}

#[tokio::test]
async fn document_move_refuses_after_revocation() {
    harness::check(&document_move()).await;
}

#[tokio::test]
async fn document_publish_refuses_after_revocation() {
    harness::check(&document_publish()).await;
}

#[tokio::test]
#[ignore = "harness: the snapshot panics reading a lock file the background build holds (os error 33)"]
async fn document_unpublish_refuses_after_revocation() {
    harness::check(&document_unpublish()).await;
}

#[tokio::test]
async fn document_discard_refuses_after_revocation() {
    harness::check(&document_discard()).await;
}

#[tokio::test]
async fn document_remove_refuses_after_revocation() {
    harness::check(&document_remove()).await;
}

#[tokio::test]
async fn document_import_refuses_after_revocation() {
    harness::check(&document_import()).await;
}
