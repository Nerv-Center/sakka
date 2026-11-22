//! Post document authoring routes, sent by the writer.
//!
//! Documents addressed by post id live in the private space. Routes addressed
//! by space use the public space.

use super::support::{build, create_document, document, request_id};
use crate::api::write_after_revocation::fixtures::{
    Fixture, SetupFuture, body, fixture, refuses, writes_nothing,
};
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
    format!("/post-documents/{}{suffix}", world.get("post"))
}

/// One post document by the writer, at draft revision 1.
fn created(world: &World) -> SetupFuture<'_> {
    Box::pin(create_document(
        world,
        Actor::Writer,
        PRIVATE_SPACE,
        "synthetic-document",
    ))
}

/// One post document by the writer, saved once more to draft revision 2.
fn saved_twice(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        create_document(world, Actor::Writer, PRIVATE_SPACE, "synthetic-document").await;
        world
            .setup_as(
                Actor::Writer,
                "PUT",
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
        let schedule = world
            .setup_as(
                Actor::Writer,
                "PUT",
                &document_uri(world, "/schedule"),
                Some(json!({
                    "expectedRevision": "1",
                    "expectedScheduleVersion": null,
                    "dueAt": due_tomorrow(),
                    "requestId": request_id(),
                })),
            )
            .await;
        world.set(
            "schedule",
            schedule["version"].as_str().expect("schedule version"),
        );
    })
}

/// Publish the document at revision 1 and build with the bundled theme, so it
/// has a live version recorded as `live`.
async fn publish_and_build(world: &World) {
    crate::commands::restore_default_theme(&world.state.project_dir)
        .expect("restore default theme");
    world
        .setup_as(
            Actor::Writer,
            "POST",
            &document_uri(world, "/publish"),
            Some(json!({"expectedRevision": "1", "requestId": request_id()})),
        )
        .await;
    build(world).await;
    let state = world
        .setup_as(Actor::Writer, "GET", &document_uri(world, ""), None)
        .await;
    let live = state["liveVersion"]
        .as_i64()
        .unwrap_or_else(|| panic!("document has no live version after the build: {state}"));
    world.set("live", live.to_string());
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
        world
            .setup_as(
                Actor::Writer,
                "PUT",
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
        let bundle = world
            .setup_as(
                Actor::Writer,
                "GET",
                &document_uri(world, "/export?revision=1&format=bundle"),
                None,
            )
            .await;
        world.set("bundle", bundle.to_string());
    })
}

fn document_create() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/post-documents",
        Actor::Writer,
        None,
        |_| {
            body(
                format!("/spaces/{PUBLIC_SPACE}/post-documents"),
                json!({
                    "requestId": request_id(),
                    "draftSessionId": request_id(),
                    "category": CATEGORY,
                    "slug": "late-document",
                    "document": document("Late", "Late text"),
                }),
            )
        },
    )
}

fn document_save() -> Fixture {
    fixture(
        Method::PUT,
        "/post-documents/{postId}",
        Actor::Writer,
        Some(created),
        |world| {
            body(
                document_uri(world, ""),
                json!({
                    "requestId": request_id(),
                    "expectedRevision": "1",
                    "document": document("Synthetic", "Late text"),
                }),
            )
        },
    )
}

fn document_draft_preview() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/post-documents/preview",
        Actor::Writer,
        None,
        |_| {
            body(
                format!("/spaces/{PUBLIC_SPACE}/post-documents/preview"),
                json!({
                    "draftSessionId": request_id(),
                    "document": document("Preview", "Preview text"),
                    "localRevision": 1,
                    "dependencyKey": "key",
                }),
            )
        },
    )
}

fn document_preview() -> Fixture {
    fixture(
        Method::POST,
        "/post-documents/{postId}/preview",
        Actor::Writer,
        Some(created),
        |world| {
            body(
                document_uri(world, "/preview"),
                json!({
                    "document": document("Synthetic", "Preview text"),
                    "localRevision": 1,
                    "dependencyKey": "key",
                }),
            )
        },
    )
}

fn document_restore() -> Fixture {
    fixture(
        Method::POST,
        "/post-documents/{postId}/restore",
        Actor::Writer,
        Some(saved_twice),
        |world| {
            body(
                document_uri(world, "/restore"),
                json!({"expectedRevision": "2", "revision": "1"}),
            )
        },
    )
}

fn document_schedule() -> Fixture {
    fixture(
        Method::PUT,
        "/post-documents/{postId}/schedule",
        Actor::Writer,
        Some(created),
        |world| {
            body(
                document_uri(world, "/schedule"),
                json!({
                    "expectedRevision": "1",
                    "expectedScheduleVersion": null,
                    "dueAt": due_tomorrow(),
                    "requestId": request_id(),
                }),
            )
        },
    )
}

fn document_schedule_cancel() -> Fixture {
    fixture(
        Method::DELETE,
        "/post-documents/{postId}/schedule",
        Actor::Writer,
        Some(scheduled),
        |world| {
            body(
                document_uri(world, "/schedule"),
                json!({"expectedScheduleVersion": world.get("schedule")}),
            )
        },
    )
}

fn document_first_save() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/post-documents/resolve/{category}/{slug}",
        Actor::Writer,
        None,
        |world| {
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
            body(
                format!("/spaces/{PUBLIC_SPACE}/post-documents/resolve/{CATEGORY}/{PUBLIC_POST}"),
                json!({
                    "requestId": request_id(),
                    "draftSessionId": request_id(),
                    "expectedSourceHash": source_hash,
                    "document": serde_json::to_value(draft).expect("draft JSON"),
                }),
            )
        },
    )
}

fn document_move() -> Fixture {
    fixture(
        Method::PUT,
        "/post-documents/{postId}/location",
        Actor::Writer,
        Some(created),
        |world| {
            body(
                document_uri(world, "/location"),
                json!({
                    "expectedRevision": "1",
                    "category": CATEGORY,
                    "slug": "moved-document",
                }),
            )
        },
    )
    .in_space(PRIVATE_SPACE)
}

fn document_publish() -> Fixture {
    fixture(
        Method::POST,
        "/post-documents/{postId}/publish",
        Actor::Writer,
        Some(created),
        |world| {
            body(
                document_uri(world, "/publish"),
                json!({"expectedRevision": "1", "requestId": request_id()}),
            )
        },
    )
}

fn document_unpublish() -> Fixture {
    fixture(
        Method::POST,
        "/post-documents/{postId}/unpublish",
        Actor::Writer,
        Some(published),
        |world| {
            let live: i64 = world.get("live").parse().expect("live version");
            body(
                document_uri(world, "/unpublish"),
                json!({
                    "requestId": request_id(),
                    "expectedLiveVersion": live,
                }),
            )
        },
    )
}

fn document_discard() -> Fixture {
    fixture(
        Method::POST,
        "/post-documents/{postId}/discard",
        Actor::Writer,
        Some(published_with_draft),
        |world| {
            body(
                document_uri(world, "/discard"),
                json!({"expectedRevision": "2"}),
            )
        },
    )
}

fn document_remove() -> Fixture {
    fixture(
        Method::DELETE,
        "/post-documents/{postId}",
        Actor::Writer,
        Some(created),
        |world| {
            body(
                document_uri(world, ""),
                json!({"expectedRevision": "1", "requestId": request_id()}),
            )
        },
    )
}

fn document_import() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/post-documents/import",
        Actor::Writer,
        Some(exported),
        |world| {
            body(
                format!(
                    "/spaces/{PUBLIC_SPACE}/post-documents/import?category={CATEGORY}&slug=imported-document&requestId={}&draftSessionId={}",
                    request_id(),
                    request_id()
                ),
                serde_json::from_str(&world.get("bundle")).expect("bundle JSON"),
            )
        },
    )
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        document_create(),
        document_save(),
        document_draft_preview(),
        document_restore(),
        document_schedule(),
        document_schedule_cancel(),
        document_first_save(),
        document_move(),
        document_publish(),
        document_unpublish(),
        document_discard(),
        document_remove(),
        document_import(),
    ]
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    vec![document_preview()]
}

refuses! {
    #[ignore = "OTHER: account delete of the writer answers 500 before any attack; DELETE /admin/users/{id} fails for an account that authored posts"]
    document_create_refuses_after_revocation => document_create,
    #[ignore = "OTHER: account delete of the writer answers 500 before any attack; DELETE /admin/users/{id} fails for an account that authored posts"]
    document_save_refuses_after_revocation => document_save,
    #[ignore = "OTHER: account delete of the writer answers 500 before any attack; DELETE /admin/users/{id} fails for an account that authored posts"]
    document_draft_preview_refuses_after_revocation => document_draft_preview,
    #[ignore = "OTHER: account delete of the writer answers 500 before any attack; DELETE /admin/users/{id} fails for an account that authored posts"]
    document_restore_refuses_after_revocation => document_restore,
    #[ignore = "OTHER: account delete of the writer answers 500 before any attack; DELETE /admin/users/{id} fails for an account that authored posts"]
    document_schedule_refuses_after_revocation => document_schedule,
    #[ignore = "OTHER: account delete of the writer answers 500 before any attack; DELETE /admin/users/{id} fails for an account that authored posts"]
    document_schedule_cancel_refuses_after_revocation => document_schedule_cancel,
    #[ignore = "OTHER: account delete of the writer answers 500 before any attack; DELETE /admin/users/{id} fails for an account that authored posts"]
    document_first_save_refuses_after_revocation => document_first_save,
    #[ignore = "OTHER: account delete of the writer answers 500 before any attack; DELETE /admin/users/{id} fails for an account that authored posts"]
    document_move_refuses_after_revocation => document_move,
    #[ignore = "OTHER: account delete of the writer answers 500 before any attack; DELETE /admin/users/{id} fails for an account that authored posts"]
    document_publish_refuses_after_revocation => document_publish,
    #[ignore = "OTHER: account delete of the writer answers 500 before any attack; DELETE /admin/users/{id} fails for an account that authored posts"]
    document_unpublish_refuses_after_revocation => document_unpublish,
    #[ignore = "OTHER: account delete of the writer answers 500 before any attack; DELETE /admin/users/{id} fails for an account that authored posts"]
    document_discard_refuses_after_revocation => document_discard,
    #[ignore = "OTHER: account delete of the writer answers 500 before any attack; DELETE /admin/users/{id} fails for an account that authored posts"]
    document_remove_refuses_after_revocation => document_remove,
    #[ignore = "OTHER: account delete of the writer answers 500 before any attack; DELETE /admin/users/{id} fails for an account that authored posts"]
    document_import_refuses_after_revocation => document_import,
}

writes_nothing! {
    document_preview_makes_no_lasting_write => document_preview,
}
