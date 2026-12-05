//! Fixtures for the instance layout routes: add-on placements and the home
//! Portal.

use super::fixtures::{Fixture, SetupFuture, body, empty, fixture, refuses, writes_nothing};
use super::world::{Actor, DEFAULT_THEME, World};
use axum::http::Method;
use serde_json::{Value, json};

const PLACEMENT: &str = "/addon-placements";
const DELETE_PLACEMENT: &str =
    "/addon-placements?scope=default&slot_id=page-background&addon_id=scanlines";
const HOME_EDITOR: &str = "/admin/home/portal/editor";

fn placement() -> Value {
    json!({
        "scope": "default",
        "slot_id": "page-background",
        "addon_id": "scanlines",
        "params": {},
    })
}

fn home_draft(text: &str) -> Value {
    json!({"document": {"version": 3, "sections": [
        {"id": "copy", "name": "Copy", "type": "text", "body": text}
    ]}})
}

fn setup_theme(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.install_default_theme(DEFAULT_THEME);
    })
}

fn setup_placement(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world
            .setup_as(Actor::Operator, "PUT", PLACEMENT, Some(placement()))
            .await;
    })
}

fn setup_saved_home(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.install_default_theme(DEFAULT_THEME);
        world
            .setup_as(
                Actor::Admin,
                "PUT",
                HOME_EDITOR,
                Some(json!({"draft": home_draft("Saved home"), "expected_revision": 0})),
            )
            .await;
    })
}

fn addon_placement_put() -> Fixture {
    fixture(
        Method::PUT,
        "/addon-placements",
        Actor::Operator,
        None,
        |_| body(PLACEMENT, placement()),
    )
}

fn addon_placement_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/addon-placements",
        Actor::Operator,
        Some(setup_placement),
        |_| empty(DELETE_PLACEMENT),
    )
}

fn addon_preview() -> Fixture {
    fixture(
        Method::POST,
        "/addon-preview",
        Actor::Operator,
        None,
        |_| {
            body(
                "/addon-preview",
                json!({"scope": "default", "placements": [{
                    "slot_id": "page-background",
                    "addon_id": "scanlines",
                    "params": {},
                }]}),
            )
        },
    )
}

fn home_portal_save() -> Fixture {
    fixture(
        Method::PUT,
        HOME_EDITOR,
        Actor::Admin,
        Some(setup_theme),
        |_| {
            body(
                HOME_EDITOR,
                json!({"draft": home_draft("Synthetic home"), "expected_revision": 0}),
            )
        },
    )
}

fn home_portal_publish() -> Fixture {
    fixture(
        Method::POST,
        "/admin/home/portal/publish",
        Actor::Admin,
        Some(setup_saved_home),
        |_| {
            body(
                "/admin/home/portal/publish",
                json!({"expected_revision": 1, "request_id": "waw-home-publish"}),
            )
        },
    )
}

fn home_portal_preview() -> Fixture {
    fixture(
        Method::POST,
        "/admin/home/portal/preview",
        Actor::Admin,
        Some(setup_theme),
        |_| {
            body(
                "/admin/home/portal/preview",
                json!({"draft": home_draft("Previewed home")}),
            )
        },
    )
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        addon_placement_put(),
        addon_placement_delete(),
        home_portal_save(),
        home_portal_publish(),
    ]
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    vec![addon_preview(), home_portal_preview()]
}

refuses! {
    addon_placement_put_refuses_after_revocation => addon_placement_put,
    addon_placement_delete_refuses_after_revocation => addon_placement_delete,
    home_portal_save_refuses_after_revocation => home_portal_save,
    home_portal_publish_refuses_after_revocation => home_portal_publish,
}

writes_nothing! {
    addon_preview_makes_no_lasting_write => addon_preview,
    home_portal_preview_makes_no_lasting_write => home_portal_preview,
}
