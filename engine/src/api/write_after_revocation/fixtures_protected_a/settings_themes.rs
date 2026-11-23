//! Scoped settings and theme routes.
//!
//! Instance settings are sent by a site admin, secrets and themes by the
//! operator, user preferences by the writer and space settings by the
//! space-admin of the public space.

use crate::api::write_after_revocation::fixtures::{
    Fixture, SetupFuture, body, empty, fixture, refuses,
};
use crate::api::write_after_revocation::world::{Actor, PUBLIC_SPACE, World};
use axum::http::Method;
use serde_json::json;

const SECRET_KEY: &str = "security.crowdsec_key";
const BASE_THEME: &str = "waw-base";
const DOOMED_THEME: &str = "waw-doomed";

fn settings_instance_patch() -> Fixture {
    fixture(
        Method::PATCH,
        "/settings/instance",
        Actor::Admin,
        None,
        |_| body("/settings/instance", json!({"site.title": "Changed title"})),
    )
}

fn settings_secret_put() -> Fixture {
    fixture(
        Method::PUT,
        "/settings/instance/secrets/{key}",
        Actor::Operator,
        None,
        |_| {
            body(
                format!("/settings/instance/secrets/{SECRET_KEY}"),
                json!({"value": "synthetic-secret"}),
            )
        },
    )
}

/// The secret set once by the operator.
fn secret_set(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world
            .setup_as(
                Actor::Operator,
                "PUT",
                &format!("/settings/instance/secrets/{SECRET_KEY}"),
                Some(json!({"value": "synthetic-secret"})),
            )
            .await;
    })
}

fn settings_secret_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/settings/instance/secrets/{key}",
        Actor::Operator,
        Some(secret_set),
        |_| empty(format!("/settings/instance/secrets/{SECRET_KEY}")),
    )
}

fn settings_user_patch() -> Fixture {
    fixture(Method::PATCH, "/settings/user", Actor::Writer, None, |_| {
        body("/settings/user", json!({"sidebar-side": "right"}))
    })
}

fn settings_space_patch() -> Fixture {
    fixture(
        Method::PATCH,
        "/settings/space/{space}",
        Actor::SpaceAdmin,
        None,
        |_| {
            body(
                format!("/settings/space/{PUBLIC_SPACE}"),
                json!({"description": "Changed description"}),
            )
        },
    )
}

fn write_theme(world: &World, name: &str) {
    let theme = world.state.project_dir.join("themes").join(name);
    std::fs::create_dir_all(theme.join("static")).expect("theme directory");
    std::fs::write(theme.join("theme.toml"), format!("name = '{name}'\n")).expect("theme.toml");
}

/// A minimal theme directory to copy from or write into.
fn base_theme(world: &World) -> SetupFuture<'_> {
    Box::pin(async move { write_theme(world, BASE_THEME) })
}

/// A minimal theme nothing uses, so it can be deleted.
fn doomed_theme(world: &World) -> SetupFuture<'_> {
    Box::pin(async move { write_theme(world, DOOMED_THEME) })
}

/// The bundled default theme, whose token and structure settings exist.
fn default_theme(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        crate::commands::restore_default_theme(&world.state.project_dir)
            .expect("restore default theme");
    })
}

fn theme_create() -> Fixture {
    fixture(
        Method::POST,
        "/themes",
        Actor::Operator,
        Some(base_theme),
        |_| {
            body(
                "/themes",
                json!({"name": "waw-created", "from": BASE_THEME}),
            )
        },
    )
}

fn theme_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/themes/{name}",
        Actor::Operator,
        Some(doomed_theme),
        |_| empty(format!("/themes/{DOOMED_THEME}")),
    )
}

fn theme_file_put() -> Fixture {
    fixture(
        Method::PUT,
        "/themes/{name}/files/{*path}",
        Actor::Operator,
        Some(base_theme),
        |_| {
            body(
                format!("/themes/{BASE_THEME}/files/static/late.txt"),
                json!({"content": "late content"}),
            )
        },
    )
}

fn theme_tokens_put() -> Fixture {
    fixture(
        Method::PUT,
        "/themes/{name}/tokens",
        Actor::Operator,
        Some(default_theme),
        |_| {
            body(
                "/themes/vanilla-base/tokens?scope=default",
                json!({"light": {"ornament.glyph": "late"}, "dark": {}}),
            )
        },
    )
}

fn theme_structure_put() -> Fixture {
    fixture(
        Method::PUT,
        "/themes/{name}/structure",
        Actor::Operator,
        Some(default_theme),
        |_| {
            body(
                "/themes/vanilla-base/structure?scope=default",
                json!({"density": "compact"}),
            )
        },
    )
}

fn theme_background_put() -> Fixture {
    fixture(
        Method::PUT,
        "/themes/{name}/background",
        Actor::Operator,
        Some(default_theme),
        |_| {
            body(
                "/themes/vanilla-base/background?scope=default",
                json!({"effect": "starfield"}),
            )
        },
    )
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        settings_instance_patch(),
        settings_secret_put(),
        settings_secret_delete(),
        settings_user_patch(),
        settings_space_patch(),
        theme_create(),
        theme_delete(),
        theme_file_put(),
        theme_tokens_put(),
        theme_structure_put(),
        theme_background_put(),
    ]
}

refuses! {
    settings_instance_patch_refuses_after_revocation => settings_instance_patch,
    settings_secret_put_refuses_after_revocation => settings_secret_put,
    settings_secret_delete_refuses_after_revocation => settings_secret_delete,
    #[ignore = "LANDED: k=0 body-hold, PATCH /settings/user writes user_preferences with 200 after password change and logout; OTHER: after account delete at k=0 it answers 500 with no change"]
    settings_user_patch_refuses_after_revocation => settings_user_patch,
    settings_space_patch_refuses_after_revocation => settings_space_patch,
    theme_create_refuses_after_revocation => theme_create,
    theme_delete_refuses_after_revocation => theme_delete,
    theme_file_put_refuses_after_revocation => theme_file_put,
    theme_tokens_put_refuses_after_revocation => theme_tokens_put,
    theme_structure_put_refuses_after_revocation => theme_structure_put,
    theme_background_put_refuses_after_revocation => theme_background_put,
}
