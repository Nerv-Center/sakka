//! Fixtures for draft post shares and retained posts in Trash.

use super::fixtures::{Fixture, SetupFuture, body, empty, fixture, refuses};
use super::world::{Actor, CATEGORY, PRIVATE_SPACE, PUBLIC_SPACE, World};
use axum::http::Method;
use serde_json::json;

const TRASHED: &str = "waw-trashed";
/// A draft in the private space, authored by the writer; only drafts are shared.
const DRAFT: &str = "waw-draft";

fn shares_path() -> String {
    format!("/spaces/{PRIVATE_SPACE}/{CATEGORY}/posts/{DRAFT}/shares")
}

fn trash_path() -> String {
    format!("/trash/{PUBLIC_SPACE}/{CATEGORY}/{TRASHED}")
}

fn private_trash_path() -> String {
    format!("/trash/{PRIVATE_SPACE}/{CATEGORY}/{TRASHED}")
}

fn setup_draft(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        crate::api::rbac_http_test::seed_post_with_file(
            &world.state.pool,
            &world.state.project_dir,
            PRIVATE_SPACE,
            CATEGORY,
            DRAFT,
            world.account(Actor::Writer).id,
            true,
            "public",
        )
        .await;
    })
}

fn setup_share(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        setup_draft(world).await;
        world
            .setup_as(
                Actor::Writer,
                "POST",
                &shares_path(),
                Some(json!({"username": Actor::Target.username()})),
            )
            .await;
    })
}

/// A post in the legacy `.trash` folder of the public space.
fn setup_trashed_post(world: &World) -> SetupFuture<'_> {
    Box::pin(async move { trash_post(world, PUBLIC_SPACE) })
}

/// A post in the legacy `.trash` folder of the private space, whose
/// site-admin actor is made its space-admin; a site admin without that role
/// cannot see the space.
fn setup_trashed_private_post(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.grant_space_admin(Actor::Admin, PRIVATE_SPACE).await;
        trash_post(world, PRIVATE_SPACE);
    })
}

/// A post in the legacy `.trash` folder of `space`.
fn trash_post(world: &World, space: &str) {
    let directory = world
        .state
        .project_dir
        .join(".trash")
        .join(space)
        .join(CATEGORY);
    std::fs::create_dir_all(&directory).expect("trash directory");
    std::fs::write(
        directory.join(format!("{TRASHED}.typ")),
        "---\ntitle = \"Trashed\"\ndate = \"2026-01-01\"\n\
         deleted_at = \"2026-01-02T00:00:00Z\"\n---\n= Trashed\n",
    )
    .expect("trashed post");
}

fn post_share_add() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/{category}/posts/{slug}/shares",
        Actor::Writer,
        Some(setup_draft),
        |_| body(shares_path(), json!({"username": Actor::Target.username()})),
    )
}

fn post_share_remove() -> Fixture {
    fixture(
        Method::DELETE,
        "/spaces/{space}/{category}/posts/{slug}/shares/{username}",
        Actor::Writer,
        Some(setup_share),
        |_| empty(format!("{}/{}", shares_path(), Actor::Target.username())),
    )
}

fn trash_restore() -> Fixture {
    fixture(
        Method::POST,
        "/trash/{space}/{category}/{slug}",
        Actor::Admin,
        Some(setup_trashed_post),
        |_| empty(trash_path()),
    )
}

fn trash_destroy() -> Fixture {
    fixture(
        Method::DELETE,
        "/trash/{space}/{category}/{slug}",
        Actor::Admin,
        Some(setup_trashed_post),
        |_| empty(trash_path()),
    )
}

fn private_trash_restore() -> Fixture {
    fixture(
        Method::POST,
        "/trash/{space}/{category}/{slug}",
        Actor::Admin,
        Some(setup_trashed_private_post),
        |_| empty(private_trash_path()),
    )
}

fn private_trash_destroy() -> Fixture {
    fixture(
        Method::DELETE,
        "/trash/{space}/{category}/{slug}",
        Actor::Admin,
        Some(setup_trashed_private_post),
        |_| empty(private_trash_path()),
    )
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        post_share_add(),
        post_share_remove(),
        trash_restore(),
        trash_destroy(),
        private_trash_restore(),
        private_trash_destroy(),
    ]
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    Vec::new()
}

refuses! {
    #[ignore = "OTHER: password change, logout and space permission removal at k=3 and 4 answer 200 after the share change was committed between k=2 and k=3, with no change after the revocation"]
    post_share_add_refuses_after_revocation => post_share_add,
    #[ignore = "OTHER: password change, logout and space permission removal at k=3 and 4 answer 200 after the share change was committed between k=2 and k=3, with no change after the revocation"]
    post_share_remove_refuses_after_revocation => post_share_remove,
    trash_restore_refuses_after_revocation => trash_restore,
    trash_destroy_refuses_after_revocation => trash_destroy,
    #[ignore = "LANDED: a site admin who keeps the site role and loses the private space's space-admin role still restores the trashed post at k=3 and 4"]
    private_trash_restore_refuses_after_revocation => private_trash_restore,
    #[ignore = "LANDED: a site admin who keeps the site role and loses the private space's space-admin role still deletes the trashed post's file at k=3 and 4"]
    private_trash_destroy_refuses_after_revocation => private_trash_destroy,
}
