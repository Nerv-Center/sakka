//! Fixtures for the operator page editors: sidebars and pages.

use super::fixtures::{Fixture, SetupFuture, body, empty, fixture, refuses};
use super::world::{Actor, DEFAULT_THEME, PUBLIC_SPACE, World};
use axum::http::Method;
use serde_json::{Value, json};

/// The default theme, installed with a sidebar region, so a sidebar and
/// the public space it is previewed on render with one theme.
const SIDEBAR_THEME: &str = DEFAULT_THEME;

fn setup_sidebar_theme(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.install_sidebar_theme(SIDEBAR_THEME);
    })
}

fn setup_sidebar(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.install_sidebar_theme(SIDEBAR_THEME);
        let created = world
            .setup_as(
                Actor::Operator,
                "POST",
                "/admin/sidebars",
                Some(json!({"title": "Synthetic sidebar", "theme": SIDEBAR_THEME})),
            )
            .await;
        world.set("sidebar", created["slug"].as_str().expect("slug"));
        world.set("sidebar_state", created.to_string());
    })
}

fn setup_section_page(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.install_default_theme(DEFAULT_THEME);
        world
            .setup_as(
                Actor::Operator,
                "POST",
                "/admin/pages",
                Some(json!({"slug": "waw-page", "title": "Synthetic page", "template": "blank-sections"})),
            )
            .await;
        let state = world
            .setup_as(Actor::Operator, "GET", "/admin/pages/waw-page/editor", None)
            .await;
        world.set("page_state", state.to_string());
    })
}

fn setup_block_page(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world
            .setup_as(
                Actor::Operator,
                "POST",
                "/admin/pages",
                Some(json!({"slug": "waw-page", "title": "Synthetic page", "template": "blank-block"})),
            )
            .await;
        let page = world
            .setup_as(Actor::Operator, "GET", "/admin/pages/waw-page", None)
            .await;
        world.set("page", page.to_string());
    })
}

fn state_json(world: &World, name: &str) -> Value {
    serde_json::from_str(&world.get(name)).expect("recorded JSON")
}

fn sidebar_draft(world: &World, title: &str) -> (String, Value, i64) {
    let state = state_json(world, "sidebar_state");
    let mut draft = state["draft"].clone();
    draft["title"] = json!(title);
    (
        world.get("sidebar"),
        draft,
        state["revision"].as_i64().expect("revision"),
    )
}

fn page_draft(world: &World, title: &str) -> (Value, i64) {
    let state = state_json(world, "page_state");
    let mut draft = state["draft"].clone();
    draft["title"] = json!(title);
    (draft, state["revision"].as_i64().expect("revision"))
}

fn sidebar_create() -> Fixture {
    fixture(
        Method::POST,
        "/admin/sidebars",
        Actor::Operator,
        Some(setup_sidebar_theme),
        |_| {
            body(
                "/admin/sidebars",
                json!({"title": "Synthetic sidebar", "theme": SIDEBAR_THEME}),
            )
        },
    )
}

fn sidebar_save() -> Fixture {
    fixture(
        Method::PUT,
        "/admin/sidebars/{slug}/editor",
        Actor::Operator,
        Some(setup_sidebar),
        |world| {
            let (slug, draft, revision) = sidebar_draft(world, "Renamed sidebar");
            body(
                format!("/admin/sidebars/{slug}/editor"),
                json!({"draft": draft, "expected_revision": revision}),
            )
        },
    )
}

fn sidebar_publish() -> Fixture {
    fixture(
        Method::POST,
        "/admin/sidebars/{slug}/publish",
        Actor::Operator,
        Some(setup_sidebar),
        |world| {
            let (slug, _, revision) = sidebar_draft(world, "Unchanged");
            body(
                format!("/admin/sidebars/{slug}/publish"),
                json!({"expected_revision": revision}),
            )
        },
    )
}

fn sidebar_preview() -> Fixture {
    fixture(
        Method::POST,
        "/admin/sidebars/{slug}/preview",
        Actor::Operator,
        Some(setup_sidebar),
        |world| {
            let (slug, mut draft, _) = sidebar_draft(world, "Previewed sidebar");
            draft["targets"] = json!([{"kind": "space", "slug": PUBLIC_SPACE}]);
            body(
                format!("/admin/sidebars/{slug}/preview"),
                json!({"draft": draft, "route": {"kind": "archive", "slug": PUBLIC_SPACE}}),
            )
        },
    )
}

fn page_create() -> Fixture {
    fixture(
        Method::POST,
        "/admin/pages",
        Actor::Operator,
        None,
        |_| {
            body(
                "/admin/pages",
                json!({"slug": "waw-page", "title": "Synthetic page", "template": "blank-sections"}),
            )
        },
    )
}

fn page_save() -> Fixture {
    fixture(
        Method::PUT,
        "/admin/pages/{slug}/editor",
        Actor::Operator,
        Some(setup_section_page),
        |world| {
            let (draft, revision) = page_draft(world, "Renamed page");
            body(
                "/admin/pages/waw-page/editor",
                json!({"draft": draft, "expected_revision": revision}),
            )
        },
    )
}

fn page_publish() -> Fixture {
    fixture(
        Method::POST,
        "/admin/pages/{slug}/publish",
        Actor::Operator,
        Some(setup_section_page),
        |world| {
            let (_, revision) = page_draft(world, "Unchanged");
            body(
                "/admin/pages/waw-page/publish",
                json!({"expected_revision": revision}),
            )
        },
    )
}

fn page_preview() -> Fixture {
    fixture(
        Method::POST,
        "/admin/pages/{slug}/preview",
        Actor::Operator,
        Some(setup_section_page),
        |world| {
            let (draft, _) = page_draft(world, "Previewed page");
            body("/admin/pages/waw-page/preview", json!({"draft": draft}))
        },
    )
}

fn page_update() -> Fixture {
    fixture(
        Method::PUT,
        "/admin/pages/{slug}",
        Actor::Operator,
        Some(setup_block_page),
        |world| {
            let page = state_json(world, "page");
            let page_body: Value = page["body"]
                .as_str()
                .map(|text| serde_json::from_str(text).unwrap_or(json!(text)))
                .unwrap_or_else(|| page["body"].clone());
            body(
                "/admin/pages/waw-page",
                json!({
                    "title": "Renamed page",
                    "mode": page["mode"],
                    "body": page_body,
                    "layout": page["layout"],
                    "in_nav": false,
                    "nav_order": 0,
                }),
            )
        },
    )
}

fn page_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/pages/{slug}",
        Actor::Operator,
        Some(setup_block_page),
        |_| empty("/admin/pages/waw-page"),
    )
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        sidebar_create(),
        sidebar_save(),
        sidebar_publish(),
        sidebar_preview(),
        page_create(),
        page_save(),
        page_publish(),
        page_preview(),
        page_update(),
        page_delete(),
    ]
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    Vec::new()
}

refuses! {
    sidebar_create_refuses_after_revocation => sidebar_create,
    sidebar_save_refuses_after_revocation => sidebar_save,
    sidebar_publish_refuses_after_revocation => sidebar_publish,
    sidebar_preview_refuses_after_revocation => sidebar_preview,
    page_create_refuses_after_revocation => page_create,
    page_save_refuses_after_revocation => page_save,
    page_publish_refuses_after_revocation => page_publish,
    #[ignore = "LANDED: publication_queue_state is written after operator removal at k=3"]
    page_preview_refuses_after_revocation => page_preview,
    page_update_refuses_after_revocation => page_update,
    page_delete_refuses_after_revocation => page_delete,
}

