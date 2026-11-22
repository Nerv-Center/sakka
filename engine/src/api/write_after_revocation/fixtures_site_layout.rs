//! Fixtures for the instance layout routes: add-on placements, home
//! sections and portal configuration.

use super::fixtures::{Fixture, SetupFuture, body, empty, fixture, refuses, writes_nothing};
use super::world::{Actor, DEFAULT_THEME, World};
use axum::http::Method;
use serde_json::{Value, json};

const PLACEMENT: &str = "/addon-placements";
const DELETE_PLACEMENT: &str =
    "/addon-placements?scope=default&slot_id=page-background&addon_id=scanlines";

fn placement() -> Value {
    json!({
        "scope": "default",
        "slot_id": "page-background",
        "addon_id": "scanlines",
        "params": {},
    })
}

fn sections() -> Value {
    json!([{"type": "text", "title": "Synthetic section", "body": "Synthetic text"}])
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

fn addon_placement_put() -> Fixture {
    fixture(Method::PUT, "/addon-placements", Actor::Operator, None, |_| {
        body(PLACEMENT, placement())
    })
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
    fixture(Method::POST, "/addon-preview", Actor::Operator, None, |_| {
        body(
            "/addon-preview",
            json!({"scope": "default", "placements": [{
                "slot_id": "page-background",
                "addon_id": "scanlines",
                "params": {},
            }]}),
        )
    })
}

fn home_sections_put() -> Fixture {
    fixture(Method::PUT, "/home-sections", Actor::Operator, None, |_| {
        body("/home-sections", json!({"sections": sections()}))
    })
}

fn home_sections_preview() -> Fixture {
    fixture(
        Method::POST,
        "/home-sections/preview",
        Actor::Operator,
        Some(setup_theme),
        |_| body("/home-sections/preview", json!({"sections": sections()})),
    )
}

fn home_sections_render() -> Fixture {
    fixture(
        Method::POST,
        "/home-sections/render",
        Actor::Operator,
        Some(setup_theme),
        |_| body("/home-sections/render", json!({"sections": sections()})),
    )
}

fn portal_config_put() -> Fixture {
    fixture(Method::PUT, "/portal/config", Actor::Admin, None, |_| {
        body(
            "/portal/config",
            json!({"footer": {"text": "Synthetic footer"}}),
        )
    })
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        addon_placement_put(),
        addon_placement_delete(),
        home_sections_put(),
        home_sections_preview(),
        home_sections_render(),
        portal_config_put(),
    ]
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    vec![addon_preview()]
}

refuses! {
    addon_placement_put_refuses_after_revocation => addon_placement_put,
    addon_placement_delete_refuses_after_revocation => addon_placement_delete,
    home_sections_put_refuses_after_revocation => home_sections_put,
    #[ignore = "LANDED: publication_queue_state is written after operator removal at k=3, with a session and with a token"]
    home_sections_preview_refuses_after_revocation => home_sections_preview,
    #[ignore = "LANDED: publication_queue_state is written after operator removal at k=3, with a session and with a token"]
    home_sections_render_refuses_after_revocation => home_sections_render,
    portal_config_put_refuses_after_revocation => portal_config_put,
}

writes_nothing! {
    addon_preview_makes_no_lasting_write => addon_preview,
}
