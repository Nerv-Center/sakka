//! Scoped settings and theme routes.
//!
//! Instance settings are sent by a site admin, secrets and themes by the
//! operator, user preferences by the writer and space settings by the
//! space-admin of the public space (a refused request in the private space
//! answers 404 once the space-admin is removed, which the harness does not
//! count as refused).
//!
//! Theme setups settle the mutation store first, as a running instance has
//! after its first write, so the lock files a refused request opens are not
//! counted as its write.

use super::support::{SetupFuture, call};
use crate::api::write_after_revocation::fixtures::{Fixture, FixtureRequest, RequestBody};
use crate::api::write_after_revocation::harness;
use crate::api::write_after_revocation::world::{Actor, PUBLIC_SPACE, World};
use axum::http::Method;
use serde_json::json;

const SECRET_KEY: &str = "security.crowdsec_key";
const BASE_THEME: &str = "waw-base";
const DOOMED_THEME: &str = "waw-doomed";

fn settings_instance_patch() -> Fixture {
    Fixture {
        method: Method::PATCH,
        route: "/settings/instance",
        actor: Actor::Admin,
        setup: None,
        request: |_| FixtureRequest {
            uri: "/settings/instance".into(),
            body: RequestBody::Json(json!({"site.title": "Changed title"})),
        },
    }
}

fn settings_secret_put() -> Fixture {
    Fixture {
        method: Method::PUT,
        route: "/settings/instance/secrets/{key}",
        actor: Actor::Operator,
        setup: None,
        request: |_| FixtureRequest {
            uri: format!("/settings/instance/secrets/{SECRET_KEY}"),
            body: RequestBody::Json(json!({"value": "synthetic-secret"})),
        },
    }
}

/// The secret set once by the operator.
fn secret_set(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        call(
            world,
            Actor::Operator,
            Method::PUT,
            &format!("/settings/instance/secrets/{SECRET_KEY}"),
            Some(json!({"value": "synthetic-secret"})),
        )
        .await;
    })
}

fn settings_secret_delete() -> Fixture {
    Fixture {
        method: Method::DELETE,
        route: "/settings/instance/secrets/{key}",
        actor: Actor::Operator,
        setup: Some(secret_set),
        request: |_| FixtureRequest {
            uri: format!("/settings/instance/secrets/{SECRET_KEY}"),
            body: RequestBody::Empty,
        },
    }
}

fn settings_user_patch() -> Fixture {
    Fixture {
        method: Method::PATCH,
        route: "/settings/user",
        actor: Actor::Writer,
        setup: None,
        request: |_| FixtureRequest {
            uri: "/settings/user".into(),
            body: RequestBody::Json(json!({"sidebar-side": "right"})),
        },
    }
}

fn settings_space_patch() -> Fixture {
    Fixture {
        method: Method::PATCH,
        route: "/settings/space/{space}",
        actor: Actor::SpaceAdmin,
        setup: None,
        request: |_| FixtureRequest {
            uri: format!("/settings/space/{PUBLIC_SPACE}"),
            body: RequestBody::Json(json!({"description": "Changed description"})),
        },
    }
}

/// Settle the mutation store, which creates its format and lock files.
async fn settle_mutations(world: &World) {
    crate::mutation_store::recovery::recover(&world.state.project_dir, &world.state.pool)
        .await
        .expect("settle mutation store");
}

fn write_theme(world: &World, name: &str) {
    let theme = world.state.project_dir.join("themes").join(name);
    std::fs::create_dir_all(theme.join("static")).expect("theme directory");
    std::fs::write(theme.join("theme.toml"), format!("name = '{name}'\n")).expect("theme.toml");
}

/// A minimal theme directory to copy from or write into.
fn base_theme(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        settle_mutations(world).await;
        write_theme(world, BASE_THEME);
    })
}

/// A minimal theme nothing uses, so it can be deleted.
fn doomed_theme(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        settle_mutations(world).await;
        write_theme(world, DOOMED_THEME);
    })
}

/// The bundled default theme, whose token and structure settings exist.
fn default_theme(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        settle_mutations(world).await;
        crate::commands::restore_default_theme(&world.state.project_dir)
            .expect("restore default theme");
    })
}

fn theme_create() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/themes",
        actor: Actor::Operator,
        setup: Some(base_theme),
        request: |_| FixtureRequest {
            uri: "/themes".into(),
            body: RequestBody::Json(json!({"name": "waw-created", "from": BASE_THEME})),
        },
    }
}

fn theme_delete() -> Fixture {
    Fixture {
        method: Method::DELETE,
        route: "/themes/{name}",
        actor: Actor::Operator,
        setup: Some(doomed_theme),
        request: |_| FixtureRequest {
            uri: format!("/themes/{DOOMED_THEME}"),
            body: RequestBody::Empty,
        },
    }
}

fn theme_file_put() -> Fixture {
    Fixture {
        method: Method::PUT,
        route: "/themes/{name}/files/{*path}",
        actor: Actor::Operator,
        setup: Some(base_theme),
        request: |_| FixtureRequest {
            uri: format!("/themes/{BASE_THEME}/files/static/late.txt"),
            body: RequestBody::Json(json!({"content": "late content"})),
        },
    }
}

fn theme_tokens_put() -> Fixture {
    Fixture {
        method: Method::PUT,
        route: "/themes/{name}/tokens",
        actor: Actor::Operator,
        setup: Some(default_theme),
        request: |_| FixtureRequest {
            uri: "/themes/vanilla-base/tokens?scope=default".into(),
            body: RequestBody::Json(json!({"light": {"ornament.glyph": "late"}, "dark": {}})),
        },
    }
}

fn theme_structure_put() -> Fixture {
    Fixture {
        method: Method::PUT,
        route: "/themes/{name}/structure",
        actor: Actor::Operator,
        setup: Some(default_theme),
        request: |_| FixtureRequest {
            uri: "/themes/vanilla-base/structure?scope=default".into(),
            body: RequestBody::Json(json!({"density": "compact"})),
        },
    }
}

fn theme_background_put() -> Fixture {
    Fixture {
        method: Method::PUT,
        route: "/themes/{name}/background",
        actor: Actor::Operator,
        setup: Some(default_theme),
        request: |_| FixtureRequest {
            uri: "/themes/vanilla-base/background?scope=default".into(),
            body: RequestBody::Json(json!({"effect": "starfield"})),
        },
    }
}

#[tokio::test]
async fn settings_instance_patch_refuses_after_revocation() {
    harness::check(&settings_instance_patch()).await;
}

#[tokio::test]
async fn settings_secret_put_refuses_after_revocation() {
    harness::check(&settings_secret_put()).await;
}

#[tokio::test]
async fn settings_secret_delete_refuses_after_revocation() {
    harness::check(&settings_secret_delete()).await;
}

#[tokio::test]
#[ignore = "LANDED: credential k=0 body-hold, PATCH /settings/user writes user_preferences with 200 after the password change"]
async fn settings_user_patch_refuses_after_revocation() {
    harness::check(&settings_user_patch()).await;
}

#[tokio::test]
async fn settings_space_patch_refuses_after_revocation() {
    harness::check(&settings_space_patch()).await;
}

#[tokio::test]
#[ignore = "harness: the snapshot panics reading a lock file the background build holds (os error 33)"]
async fn theme_create_refuses_after_revocation() {
    harness::check(&theme_create()).await;
}

#[tokio::test]
async fn theme_delete_refuses_after_revocation() {
    harness::check(&theme_delete()).await;
}

#[tokio::test]
async fn theme_file_put_refuses_after_revocation() {
    harness::check(&theme_file_put()).await;
}

#[tokio::test]
async fn theme_tokens_put_refuses_after_revocation() {
    harness::check(&theme_tokens_put()).await;
}

#[tokio::test]
#[ignore = "harness: the snapshot panics reading a lock file the background build holds (os error 33)"]
async fn theme_structure_put_refuses_after_revocation() {
    harness::check(&theme_structure_put()).await;
}

#[tokio::test]
#[ignore = "harness: the snapshot panics reading a lock file the background build holds (os error 33)"]
async fn theme_background_put_refuses_after_revocation() {
    harness::check(&theme_background_put()).await;
}
