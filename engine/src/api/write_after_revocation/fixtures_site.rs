//! Fixtures for site configuration: libraries, bundles, media backends,
//! theme assignments and settings, component and layout settings, builds and
//! the site Git repository.

use super::fixtures::{Fixture, SetupFuture, body, empty, fixture, refuses};
use super::fixtures_operations::init_bare_repository;
use super::world::{
    Actor, CATEGORY, DEFAULT_THEME, OTHER_BACKEND, PUBLIC_POST, PUBLIC_SPACE, World,
};
use axum::http::Method;
use sakka_content::config::SiteConfig;
use serde_json::{Value, json};

const LIBRARY: &str = "waw-lib";
const BUNDLE: &str = "waw-bundle";
const BACKEND: &str = "waw-extra";
const THEME: &str = "waw-theme";
const CODENAME: &str = "waw-codename";
const SITE_REMOTE: &str = "waw-site.git";

fn backend_body() -> Value {
    json!({"name": BACKEND, "type": "local", "public_url": "https://example.invalid/media"})
}

fn setup_library(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world
            .setup_as(
                Actor::Operator,
                "PUT",
                &format!("/lib/{LIBRARY}"),
                Some(json!({"content": "#let waw = 1\n"})),
            )
            .await;
    })
}

fn setup_bundle(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        let lib = world.state.project_dir.join("lib");
        std::fs::create_dir_all(&lib).expect("lib directory");
        std::fs::write(
            lib.join(format!("{BUNDLE}.typ")),
            "// Synthetic bundle\n#let marker = 1\n",
        )
        .expect("bundle file");
    })
}

fn setup_backend(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world
            .setup_as(
                Actor::Operator,
                "PUT",
                "/media/config",
                Some(backend_body()),
            )
            .await;
    })
}

fn setup_assignable_theme(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.install_default_theme(THEME);
    })
}

fn setup_assignment(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.install_default_theme(THEME);
        world
            .setup_as(
                Actor::Admin,
                "PUT",
                "/theme-assignments",
                Some(json!({"scope": "login", "theme_slug": THEME})),
            )
            .await;
    })
}

/// A seeded project repository with one commit on `main` and an empty bare
/// remote inside the project directory, so a push shows in the snapshot. The
/// remote is written into the site configuration directly because the HTTP
/// API only accepts network URLs. The configuration names the project
/// directory's path, so it is set up on every run's world.
fn setup_site_remote(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        let project = world.state.project_dir.clone();
        tokio::task::spawn_blocking(move || add_site_remote(&project, SITE_REMOTE))
            .await
            .expect("git setup");
    })
}

/// Blocking: give the project at `project` the bare remote `remote` inside
/// it, `lib/seed.typ`, site settings with Git on and the remote's URL, and a
/// first commit. The settings are saved whole, as the settings routes save
/// them, so a `[git]` table they already wrote is replaced, not repeated.
pub(super) fn add_site_remote(project: &std::path::Path, remote: &str) {
    let remote = project.join(remote);
    let url = remote.to_string_lossy().replace('\\', "/");
    let lib = project.join("lib");
    init_bare_repository(&remote);
    std::fs::create_dir_all(&lib).expect("lib directory");
    std::fs::write(lib.join("seed.typ"), "#let seed = 1\n").expect("seed file");
    let mut config = SiteConfig::load(project).expect("site configuration");
    config.git.enabled = true;
    config.git.remote_url = Some(url);
    config.save(project).expect("site configuration");
    sakka_git::commit_content(project, "seed").expect("project commit");
}

/// The public post, an older version of it in its codename repository, and
/// a site admin who may write in its space.
fn setup_restorable_post(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        sakka_db::permissions::set(
            &world.state.pool,
            world.account(Actor::Admin).id,
            PUBLIC_SPACE,
            "space-admin",
        )
        .await
        .expect("admin role in the space");
        sqlx::query(sakka_db::sq(
            "UPDATE spaces SET git_remote = $1 WHERE slug = $2",
        ))
        .bind(CODENAME)
        .bind(PUBLIC_SPACE)
        .execute(&world.state.pool)
        .await
        .expect("space codename");
        let project = world.state.project_dir.clone();
        let post = format!("content/{PUBLIC_SPACE}/{CATEGORY}/{PUBLIC_POST}.typ");
        let version = tokio::task::spawn_blocking(move || {
            let path = project.join(&post);
            let current = std::fs::read_to_string(&path).expect("post file");
            std::fs::write(&path, format!("{current}\n// older version\n")).expect("older post");
            let older =
                sakka_git::commit_to_codename(&project, CODENAME, &[post.as_str()], "older")
                    .expect("older commit")
                    .expect("older version");
            std::fs::write(&path, &current).expect("current post");
            sakka_git::commit_to_codename(&project, CODENAME, &[post.as_str()], "current")
                .expect("current commit");
            older.to_string()
        })
        .await
        .expect("git setup");
        world.set("version", version);
    })
}

fn library_update() -> Fixture {
    fixture(Method::PUT, "/lib/{name}", Actor::Operator, None, |_| {
        body(
            format!("/lib/{LIBRARY}"),
            json!({"content": "#let waw = 1\n"}),
        )
    })
}

fn library_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/lib/{name}",
        Actor::Operator,
        Some(setup_library),
        |_| empty(format!("/lib/{LIBRARY}")),
    )
}

fn bundle_freeze() -> Fixture {
    fixture(
        Method::PUT,
        "/bundles/{slug}/freeze",
        Actor::Admin,
        Some(setup_bundle),
        |_| body(format!("/bundles/{BUNDLE}/freeze"), json!({"frozen": true})),
    )
}

fn media_config_update() -> Fixture {
    fixture(Method::PUT, "/media/config", Actor::Operator, None, |_| {
        body("/media/config", backend_body())
    })
}

fn media_config_set_default() -> Fixture {
    fixture(
        Method::PUT,
        "/media/config/default",
        Actor::Operator,
        None,
        |_| body("/media/config/default", json!({"name": OTHER_BACKEND})),
    )
}

fn media_config_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/media/config",
        Actor::Operator,
        Some(setup_backend),
        |_| body("/media/config", json!({"name": BACKEND})),
    )
}

fn theme_assignment_set() -> Fixture {
    fixture(
        Method::PUT,
        "/theme-assignments",
        Actor::Admin,
        Some(setup_assignable_theme),
        |_| {
            body(
                "/theme-assignments",
                json!({"scope": "login", "theme_slug": THEME}),
            )
        },
    )
}

fn theme_assignment_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/theme-assignments/{scope}",
        Actor::Admin,
        Some(setup_assignment),
        |_| empty("/theme-assignments/login"),
    )
}

fn theme_config_set() -> Fixture {
    fixture(
        Method::PUT,
        "/theme-configs/{scope}/{key}",
        Actor::Operator,
        None,
        |_| {
            body(
                format!("/theme-configs/style/bg_effects?theme={DEFAULT_THEME}"),
                json!({"_cardStyle": "solid-mondrian"}),
            )
        },
    )
}

fn component_config_set() -> Fixture {
    fixture(
        Method::PUT,
        "/components/{name}/config",
        Actor::Operator,
        None,
        |_| {
            body(
                format!("/components/spoiler/config?theme={DEFAULT_THEME}"),
                json!({"set": {"reveal_label": "Synthetic label"}}),
            )
        },
    )
}

fn layout_update() -> Fixture {
    fixture(Method::PUT, "/layout", Actor::Operator, None, |_| {
        body("/layout", json!({"max_width": 90}))
    })
}

fn build_start() -> Fixture {
    fixture(Method::POST, "/build", Actor::Operator, None, |_| {
        empty("/build")
    })
}

fn git_config_update() -> Fixture {
    fixture(Method::PUT, "/git/config", Actor::Operator, None, |_| {
        body("/git/config", json!({"username": "waw-git-user"}))
    })
}

fn git_sync() -> Fixture {
    fixture(Method::POST, "/git/sync", Actor::Operator, None, |_| {
        empty("/git/sync")
    })
    .each_run(setup_site_remote)
}

fn git_restore() -> Fixture {
    fixture(
        Method::POST,
        "/git/restore",
        Actor::Admin,
        Some(setup_restorable_post),
        |world| {
            body(
                "/git/restore",
                json!({
                    "space": PUBLIC_SPACE,
                    "category": CATEGORY,
                    "slug": PUBLIC_POST,
                    "version_id": world.get("version"),
                }),
            )
        },
    )
    .in_space(PUBLIC_SPACE)
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        library_update(),
        library_delete(),
        bundle_freeze(),
        media_config_update(),
        media_config_set_default(),
        media_config_delete(),
        theme_assignment_set(),
        theme_assignment_delete(),
        theme_config_set(),
        component_config_set(),
        layout_update(),
        build_start(),
        git_config_update(),
        git_sync(),
        git_restore(),
    ]
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    Vec::new()
}

refuses! {
    library_update_refuses_after_revocation => library_update,
    library_delete_refuses_after_revocation => library_delete,
    bundle_freeze_refuses_after_revocation => bundle_freeze,
    media_config_update_refuses_after_revocation => media_config_update,
    media_config_set_default_refuses_after_revocation => media_config_set_default,
    media_config_delete_refuses_after_revocation => media_config_delete,
    theme_assignment_set_refuses_after_revocation => theme_assignment_set,
    theme_assignment_delete_refuses_after_revocation => theme_assignment_delete,
    theme_config_set_refuses_after_revocation => theme_config_set,
    component_config_set_refuses_after_revocation => component_config_set,
    layout_update_refuses_after_revocation => layout_update,
    build_start_refuses_after_revocation => build_start,
    git_config_update_refuses_after_revocation => git_config_update,
    git_sync_refuses_after_revocation => git_sync,
    git_restore_refuses_after_revocation => git_restore,
}
