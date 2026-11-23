//! Fixtures for the space-owner editors: supporting pages, navigation and
//! the portal, each in the private space, as its space administrator. The
//! script fixtures attach a script in the public space as a site admin with
//! custom JavaScript allowed, which only instance administrators may do.

use super::fixtures::{Fixture, SetupFuture, body, empty, fixture, refuses, writes_nothing};
use super::world::{Actor, DEFAULT_THEME, PRIVATE_SPACE, PUBLIC_SPACE, World};
use axum::http::Method;
use serde_json::{Value, json};

fn page_create_body() -> Value {
    json!({"title": "Synthetic page", "slug": "waw-space-page"})
}

fn setup_theme(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.install_default_theme(DEFAULT_THEME);
    })
}

/// A page created through the real endpoint; its key and state are recorded.
fn setup_page(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.install_default_theme(DEFAULT_THEME);
        let page = world
            .setup_as(
                Actor::SpaceAdmin,
                "POST",
                &format!("/spaces/{PRIVATE_SPACE}/pages"),
                Some(page_create_body()),
            )
            .await;
        world.set("page_key", page["key"].as_str().expect("page key"));
        world.set("page_state", page.to_string());
    })
}

fn page_state(world: &World) -> Value {
    serde_json::from_str(&world.get("page_state")).expect("recorded page state")
}

fn page_path(world: &World, tail: &str) -> String {
    format!(
        "/spaces/{PRIVATE_SPACE}/pages/{}{tail}",
        world.get("page_key")
    )
}

fn renamed_page_draft(world: &World) -> Value {
    let mut draft = page_state(world)["draft"].clone();
    draft["title"] = json!("Renamed page");
    draft
}

fn portal_draft(text: &str) -> Value {
    json!({"document": {"version": 2, "sections": [
        {"id": "copy", "name": "Copy", "type": "text", "body": text}
    ]}})
}

/// A navigation draft with one link in the theme's first menu slot.
fn navigation_draft(world: &World) -> Value {
    json!({"version": 1, "menus": {world.get("menu_slot"): [{
        "id": "marker",
        "label": "Synthetic link",
        "target": {"kind": "url", "url": "https://example.invalid/"}
    }]}})
}

fn setup_menu_slot(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.install_default_theme(DEFAULT_THEME);
        let catalog = world
            .setup_as(
                Actor::SpaceAdmin,
                "GET",
                &format!("/spaces/{PRIVATE_SPACE}/navigation/catalog"),
                None,
            )
            .await;
        world.set(
            "menu_slot",
            catalog["slots"][0]["id"].as_str().expect("menu slot"),
        );
    })
}

fn setup_saved_navigation(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        setup_menu_slot(world).await;
        world
            .setup_as(
                Actor::SpaceAdmin,
                "PUT",
                &format!("/spaces/{PRIVATE_SPACE}/navigation/editor"),
                Some(json!({"draft": navigation_draft(world), "expected_revision": 0})),
            )
            .await;
    })
}

fn setup_saved_portal(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.install_default_theme(DEFAULT_THEME);
        world
            .setup_as(
                Actor::SpaceAdmin,
                "PUT",
                &format!("/spaces/{PRIVATE_SPACE}/portal/editor"),
                Some(json!({"draft": portal_draft("Saved portal"), "expected_revision": 0})),
            )
            .await;
    })
}

/// The script a script fixture attaches.
const SCRIPT: &str = "waw-script";

/// Allow custom JavaScript in `sakka.toml` and install the default theme.
fn allow_custom_js(world: &World) {
    world.install_default_theme(DEFAULT_THEME);
    let mut config =
        sakka_content::config::SiteConfig::load(&world.state.project_dir).expect("site config");
    config.security.allow_custom_js = true;
    config.save(&world.state.project_dir).expect("site config");
}

fn setup_custom_js(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        allow_custom_js(world);
    })
}

/// A public-space page created by the revoker, with custom JavaScript
/// allowed; its key and state are recorded.
fn setup_public_page(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        allow_custom_js(world);
        let page = world
            .setup_as(
                Actor::Revoker,
                "POST",
                &format!("/spaces/{PUBLIC_SPACE}/pages"),
                Some(page_create_body()),
            )
            .await;
        world.set("page_key", page["key"].as_str().expect("page key"));
        world.set("page_state", page.to_string());
    })
}

fn space_page_create() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/pages",
        Actor::SpaceAdmin,
        Some(setup_theme),
        |_| body(format!("/spaces/{PRIVATE_SPACE}/pages"), page_create_body()),
    )
}

fn space_page_save() -> Fixture {
    fixture(
        Method::PUT,
        "/spaces/{space}/pages/{key}/editor",
        Actor::SpaceAdmin,
        Some(setup_page),
        |world| {
            body(
                page_path(world, "/editor"),
                json!({
                    "draft": renamed_page_draft(world),
                    "expected_revision": page_state(world)["revision"],
                }),
            )
        },
    )
}

fn space_page_preview() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/pages/{key}/preview",
        Actor::SpaceAdmin,
        Some(setup_page),
        |world| {
            body(
                page_path(world, "/preview"),
                json!({"draft": renamed_page_draft(world)}),
            )
        },
    )
}

fn space_page_publish() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/pages/{key}/publish",
        Actor::SpaceAdmin,
        Some(setup_page),
        |world| {
            body(
                page_path(world, "/publish"),
                json!({
                    "expected_revision": page_state(world)["revision"],
                    "request_id": "waw-space-page-publish",
                }),
            )
        },
    )
}

fn space_page_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/spaces/{space}/pages/{key}",
        Actor::SpaceAdmin,
        Some(setup_page),
        |world| empty(page_path(world, "")),
    )
}

fn navigation_save() -> Fixture {
    fixture(
        Method::PUT,
        "/spaces/{space}/navigation/editor",
        Actor::SpaceAdmin,
        Some(setup_menu_slot),
        |world| {
            body(
                format!("/spaces/{PRIVATE_SPACE}/navigation/editor"),
                json!({"draft": navigation_draft(world), "expected_revision": 0}),
            )
        },
    )
}

fn navigation_preview() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/navigation/preview",
        Actor::SpaceAdmin,
        Some(setup_menu_slot),
        |world| {
            body(
                format!("/spaces/{PRIVATE_SPACE}/navigation/preview"),
                json!({"draft": navigation_draft(world)}),
            )
        },
    )
}

fn navigation_publish() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/navigation/publish",
        Actor::SpaceAdmin,
        Some(setup_saved_navigation),
        |_| {
            body(
                format!("/spaces/{PRIVATE_SPACE}/navigation/publish"),
                json!({"expected_revision": 1, "request_id": "waw-navigation-publish"}),
            )
        },
    )
}

fn portal_save() -> Fixture {
    fixture(
        Method::PUT,
        "/spaces/{space}/portal/editor",
        Actor::SpaceAdmin,
        Some(setup_theme),
        |_| {
            body(
                format!("/spaces/{PRIVATE_SPACE}/portal/editor"),
                json!({"draft": portal_draft("Synthetic portal"), "expected_revision": 0}),
            )
        },
    )
}

fn space_page_save_with_script() -> Fixture {
    fixture(
        Method::PUT,
        "/spaces/{space}/pages/{key}/editor",
        Actor::Admin,
        Some(setup_public_page),
        |world| {
            let mut draft = page_state(world)["draft"].clone();
            draft["document"]["script"] = json!(SCRIPT);
            draft["document"]["script_enabled"] = json!(true);
            body(
                format!(
                    "/spaces/{PUBLIC_SPACE}/pages/{}/editor",
                    world.get("page_key")
                ),
                json!({
                    "draft": draft,
                    "expected_revision": page_state(world)["revision"],
                }),
            )
        },
    )
}

fn portal_save_with_script() -> Fixture {
    fixture(
        Method::PUT,
        "/spaces/{space}/portal/editor",
        Actor::Admin,
        Some(setup_custom_js),
        |_| {
            let mut draft = portal_draft("Scripted portal");
            draft["document"]["script"] = json!(SCRIPT);
            draft["document"]["script_enabled"] = json!(true);
            body(
                format!("/spaces/{PUBLIC_SPACE}/portal/editor"),
                json!({"draft": draft, "expected_revision": 0}),
            )
        },
    )
}

fn portal_preview() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/portal/preview",
        Actor::SpaceAdmin,
        Some(setup_theme),
        |_| {
            body(
                format!("/spaces/{PRIVATE_SPACE}/portal/preview"),
                json!({"draft": portal_draft("Previewed portal")}),
            )
        },
    )
}

fn portal_publish() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/portal/publish",
        Actor::SpaceAdmin,
        Some(setup_saved_portal),
        |_| {
            body(
                format!("/spaces/{PRIVATE_SPACE}/portal/publish"),
                json!({"expected_revision": 1, "request_id": "waw-portal-publish"}),
            )
        },
    )
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        space_page_create(),
        space_page_save(),
        space_page_save_with_script(),
        space_page_publish(),
        space_page_delete(),
        navigation_save(),
        navigation_publish(),
        portal_save(),
        portal_save_with_script(),
        portal_publish(),
    ]
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    vec![space_page_preview(), navigation_preview(), portal_preview()]
}

refuses! {
    space_page_create_refuses_after_revocation => space_page_create,
    space_page_save_refuses_after_revocation => space_page_save,
    space_page_save_with_script_refuses_after_revocation => space_page_save_with_script,
    space_page_publish_refuses_after_revocation => space_page_publish,
    space_page_delete_refuses_after_revocation => space_page_delete,
    navigation_save_refuses_after_revocation => navigation_save,
    navigation_publish_refuses_after_revocation => navigation_publish,
    portal_save_refuses_after_revocation => portal_save,
    portal_save_with_script_refuses_after_revocation => portal_save_with_script,
    portal_publish_refuses_after_revocation => portal_publish,
}

writes_nothing! {
    space_page_preview_makes_no_lasting_write => space_page_preview,
    navigation_preview_makes_no_lasting_write => navigation_preview,
    portal_preview_makes_no_lasting_write => portal_preview,
}
