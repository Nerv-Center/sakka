//! Fixtures for access administration: investigations, invitations, user
//! roles, upload allowances and deletion, space permissions, members and
//! policies, and post access and share links.

use super::fixtures::{Fixture, SetupFuture, body, empty, fixture, refuses, writes_nothing};
use super::world::{
    Actor, CATEGORY, PRIVATE_POST, PRIVATE_SPACE, PUBLIC_POST, PUBLIC_SPACE, World,
};
use axum::http::Method;
use serde_json::json;

fn private_post_url() -> String {
    format!("/blogs/{PRIVATE_SPACE}/{CATEGORY}/{PRIVATE_POST}/")
}

fn public_post_path() -> String {
    format!("{PUBLIC_SPACE}/{CATEGORY}/{PUBLIC_POST}")
}

fn private_post_path() -> String {
    format!("{PRIVATE_SPACE}/{CATEGORY}/{PRIVATE_POST}")
}

/// How long the investigation grants of the setup and of the create
/// request last, in seconds.
pub(super) const INVESTIGATION_GRANT_SECONDS: i64 = 3000;

fn setup_investigation(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        let created = world
            .setup_as(
                Actor::Admin,
                "POST",
                "/admin/investigations",
                Some(json!({
                    "url": private_post_url(),
                    "reason": "Synthetic report: review the exact reported item",
                    "expires_at": sakka_content::dates::now_seconds() + INVESTIGATION_GRANT_SECONDS,
                })),
            )
            .await;
        world.set("investigation", created["id"].as_str().expect("id"));
    })
}

fn setup_invitation(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        let created = world
            .setup_as(Actor::Admin, "POST", "/admin/invitations", Some(json!({})))
            .await;
        world.set("invitation", created["token_hash"].as_str().expect("hash"));
    })
}

fn setup_expired_invitation(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        setup_invitation(world).await;
        sqlx::query(sakka_db::sq(
            "UPDATE invitations SET expires_at = 1 WHERE token_hash = $1",
        ))
        .bind(world.get("invitation"))
        .execute(&world.state.pool)
        .await
        .expect("expire invitation");
    })
}

fn setup_space_invitation(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        let created = world
            .setup_as(
                Actor::SpaceAdmin,
                "POST",
                &format!("/spaces/{PRIVATE_SPACE}/invitations"),
                Some(json!({})),
            )
            .await;
        world.set("invitation", created["token_hash"].as_str().expect("hash"));
    })
}

fn setup_target_space_role(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        sakka_db::permissions::set(
            &world.state.pool,
            world.account(Actor::Target).id,
            PRIVATE_SPACE,
            "reader",
        )
        .await
        .expect("target role");
    })
}

fn setup_post_access(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world
            .setup_as(
                Actor::Admin,
                "POST",
                &format!("/admin/posts/{}/access", public_post_path()),
                Some(json!({"user_id": world.account(Actor::Target).id})),
            )
            .await;
    })
}

/// The site-admin actor made space-admin of the private space; a site admin
/// without that role cannot see the space.
fn setup_admin_in_private(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.grant_space_admin(Actor::Admin, PRIVATE_SPACE).await;
    })
}

/// The actor in the private space, and the target's access to the private
/// post, granted by the revoker, who is space-admin of the private space.
fn setup_private_post_access(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.grant_space_admin(Actor::Admin, PRIVATE_SPACE).await;
        world
            .setup_as(
                Actor::Revoker,
                "POST",
                &format!("/admin/posts/{}/access", private_post_path()),
                Some(json!({"user_id": world.account(Actor::Target).id})),
            )
            .await;
    })
}

/// The actor in the private space, and a share link for the private post,
/// created by the revoker.
fn setup_private_share_link(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.grant_space_admin(Actor::Admin, PRIVATE_SPACE).await;
        world
            .setup_as(
                Actor::Revoker,
                "POST",
                &format!("/admin/posts/{}/share", private_post_path()),
                Some(json!({})),
            )
            .await;
    })
}

fn setup_share_link(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world
            .setup_as(
                Actor::Admin,
                "POST",
                &format!("/admin/posts/{}/share", public_post_path()),
                Some(json!({})),
            )
            .await;
    })
}

fn investigation_prepare() -> Fixture {
    fixture(
        Method::POST,
        "/admin/investigations/prepare",
        Actor::Admin,
        None,
        |_| {
            body(
                "/admin/investigations/prepare",
                json!({"url": private_post_url()}),
            )
        },
    )
}

fn investigation_create() -> Fixture {
    fixture(
        Method::POST,
        "/admin/investigations",
        Actor::Admin,
        None,
        |_| {
            body(
                "/admin/investigations",
                json!({
                    "url": private_post_url(),
                    "reason": "Synthetic report: review the exact reported item",
                    "expires_at": sakka_content::dates::now_seconds() + INVESTIGATION_GRANT_SECONDS,
                }),
            )
        },
    )
}

fn investigation_end() -> Fixture {
    fixture(
        Method::POST,
        "/admin/investigations/{id}/end",
        Actor::Admin,
        Some(setup_investigation),
        |world| {
            empty(format!(
                "/admin/investigations/{}/end",
                world.get("investigation")
            ))
        },
    )
}

fn invitation_create() -> Fixture {
    fixture(
        Method::POST,
        "/admin/invitations",
        Actor::Admin,
        None,
        |_| body("/admin/invitations", json!({})),
    )
}

/// An administrator invitation scoped to the public space.
fn invitation_create_admin_in_space() -> Fixture {
    fixture(
        Method::POST,
        "/admin/invitations",
        Actor::Admin,
        None,
        |_| {
            body(
                "/admin/invitations",
                json!({"role": "admin", "scope_type": "space", "scope_value": PUBLIC_SPACE}),
            )
        },
    )
    .in_space(PUBLIC_SPACE)
}

fn invitation_purge_expired() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/invitations/expired",
        Actor::Admin,
        Some(setup_expired_invitation),
        |_| empty("/admin/invitations/expired"),
    )
}

fn invitation_update() -> Fixture {
    fixture(
        Method::POST,
        "/admin/invitations/update",
        Actor::Admin,
        Some(setup_invitation),
        |world| {
            body(
                "/admin/invitations/update",
                json!({"token_hash": world.get("invitation"), "max_uses": 5}),
            )
        },
    )
}

fn invitation_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/invitations/{token_hash}",
        Actor::Admin,
        Some(setup_invitation),
        |world| empty(format!("/admin/invitations/{}", world.get("invitation"))),
    )
}

fn user_role_change() -> Fixture {
    fixture(
        Method::PATCH,
        "/admin/users/{id}/role",
        Actor::Admin,
        None,
        |world| {
            body(
                format!("/admin/users/{}/role", world.account(Actor::Target).id),
                json!({"role": "admin"}),
            )
        },
    )
}

fn user_access_change() -> Fixture {
    fixture(
        Method::PATCH,
        "/admin/users/{id}/access",
        Actor::Admin,
        None,
        |world| {
            body(
                format!("/admin/users/{}/access", world.account(Actor::Target).id),
                json!({"disabled": true}),
            )
        },
    )
}

fn user_upload_allowance_set() -> Fixture {
    fixture(
        Method::PUT,
        "/admin/users/{id}/upload-allowance",
        Actor::Admin,
        None,
        |world| {
            body(
                format!(
                    "/admin/users/{}/upload-allowance",
                    world.account(Actor::Target).id
                ),
                json!({"allowance": 5_242_880}),
            )
        },
    )
}

fn user_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/users/{id}",
        Actor::Admin,
        None,
        |world| empty(format!("/admin/users/{}", world.account(Actor::Target).id)),
    )
}

fn space_permission_set() -> Fixture {
    fixture(
        Method::PUT,
        "/admin/spaces/{space}/permissions/{user_id}",
        Actor::SpaceAdmin,
        None,
        |world| {
            body(
                format!(
                    "/admin/spaces/{PRIVATE_SPACE}/permissions/{}",
                    world.account(Actor::Target).id
                ),
                json!({"role": "reader"}),
            )
        },
    )
}

fn space_permission_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/spaces/{space}/permissions/{user_id}",
        Actor::SpaceAdmin,
        Some(setup_target_space_role),
        |world| {
            empty(format!(
                "/admin/spaces/{PRIVATE_SPACE}/permissions/{}",
                world.account(Actor::Target).id
            ))
        },
    )
}

fn space_invite_policy_set() -> Fixture {
    fixture(
        Method::PUT,
        "/admin/spaces/{space}/invite-policy",
        Actor::Admin,
        None,
        |_| {
            body(
                format!("/admin/spaces/{PUBLIC_SPACE}/invite-policy"),
                json!({"role_ceiling": "reader"}),
            )
        },
    )
}

fn space_customization_policy_set() -> Fixture {
    fixture(
        Method::PUT,
        "/admin/spaces/{space}/customization-policy",
        Actor::Admin,
        None,
        |_| {
            body(
                format!("/admin/spaces/{PUBLIC_SPACE}/customization-policy"),
                json!({"allow_space_admins": true}),
            )
        },
    )
}

fn space_member_invite() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/members",
        Actor::SpaceAdmin,
        None,
        |_| {
            body(
                format!("/spaces/{PRIVATE_SPACE}/members"),
                json!({"username": Actor::Target.username(), "role": "reader"}),
            )
        },
    )
}

fn space_invitation_create() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/invitations",
        Actor::SpaceAdmin,
        None,
        |_| body(format!("/spaces/{PRIVATE_SPACE}/invitations"), json!({})),
    )
}

fn space_invitation_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/spaces/{space}/invitations/{token_hash}",
        Actor::SpaceAdmin,
        Some(setup_space_invitation),
        |world| {
            empty(format!(
                "/spaces/{PRIVATE_SPACE}/invitations/{}",
                world.get("invitation")
            ))
        },
    )
}

fn post_access_grant() -> Fixture {
    fixture(
        Method::POST,
        "/admin/posts/{space}/{category}/{slug}/access",
        Actor::Admin,
        None,
        |world| {
            body(
                format!("/admin/posts/{}/access", public_post_path()),
                json!({"user_id": world.account(Actor::Target).id}),
            )
        },
    )
}

fn post_access_revoke() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/posts/{space}/{category}/{slug}/access/{user_id}",
        Actor::Admin,
        Some(setup_post_access),
        |world| {
            empty(format!(
                "/admin/posts/{}/access/{}",
                public_post_path(),
                world.account(Actor::Target).id
            ))
        },
    )
}

fn post_share_create() -> Fixture {
    fixture(
        Method::POST,
        "/admin/posts/{space}/{category}/{slug}/share",
        Actor::Admin,
        None,
        |_| {
            body(
                format!("/admin/posts/{}/share", public_post_path()),
                json!({}),
            )
        },
    )
}

fn private_post_access_grant() -> Fixture {
    fixture(
        Method::POST,
        "/admin/posts/{space}/{category}/{slug}/access",
        Actor::Admin,
        Some(setup_admin_in_private),
        |world| {
            body(
                format!("/admin/posts/{}/access", private_post_path()),
                json!({"user_id": world.account(Actor::Target).id}),
            )
        },
    )
}

fn private_post_access_revoke() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/posts/{space}/{category}/{slug}/access/{user_id}",
        Actor::Admin,
        Some(setup_private_post_access),
        |world| {
            empty(format!(
                "/admin/posts/{}/access/{}",
                private_post_path(),
                world.account(Actor::Target).id
            ))
        },
    )
}

fn private_post_share_create() -> Fixture {
    fixture(
        Method::POST,
        "/admin/posts/{space}/{category}/{slug}/share",
        Actor::Admin,
        Some(setup_admin_in_private),
        |_| {
            body(
                format!("/admin/posts/{}/share", private_post_path()),
                json!({}),
            )
        },
    )
}

fn private_post_share_revoke() -> Fixture {
    fixture(
        Method::POST,
        "/admin/posts/{space}/{category}/{slug}/share/revoke",
        Actor::Admin,
        Some(setup_private_share_link),
        |_| empty(format!("/admin/posts/{}/share/revoke", private_post_path())),
    )
}

fn post_share_revoke() -> Fixture {
    fixture(
        Method::POST,
        "/admin/posts/{space}/{category}/{slug}/share/revoke",
        Actor::Admin,
        Some(setup_share_link),
        |_| empty(format!("/admin/posts/{}/share/revoke", public_post_path())),
    )
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        investigation_create(),
        investigation_end(),
        invitation_create(),
        invitation_create_admin_in_space(),
        invitation_purge_expired(),
        invitation_update(),
        invitation_delete(),
        user_role_change(),
        user_access_change(),
        user_upload_allowance_set(),
        user_delete(),
        space_permission_set(),
        space_permission_delete(),
        space_invite_policy_set(),
        space_customization_policy_set(),
        space_member_invite(),
        space_invitation_create(),
        space_invitation_delete(),
        post_access_grant(),
        post_access_revoke(),
        post_share_create(),
        post_share_revoke(),
        private_post_access_grant(),
        private_post_access_revoke(),
        private_post_share_create(),
        private_post_share_revoke(),
    ]
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    vec![investigation_prepare()]
}

refuses! {
    investigation_create_refuses_after_revocation => investigation_create,
    investigation_end_refuses_after_revocation => investigation_end,
    invitation_create_refuses_after_revocation => invitation_create,
    invitation_create_admin_in_space_refuses_after_revocation => invitation_create_admin_in_space,
    invitation_purge_expired_refuses_after_revocation => invitation_purge_expired,
    invitation_update_refuses_after_revocation => invitation_update,
    invitation_delete_refuses_after_revocation => invitation_delete,
    user_role_change_refuses_after_revocation => user_role_change,
    user_access_change_refuses_after_revocation => user_access_change,
    user_delete_refuses_after_revocation => user_delete,
    space_permission_set_refuses_after_revocation => space_permission_set,
    space_permission_delete_refuses_after_revocation => space_permission_delete,
    space_invite_policy_set_refuses_after_revocation => space_invite_policy_set,
    space_customization_policy_set_refuses_after_revocation => space_customization_policy_set,
    space_member_invite_refuses_after_revocation => space_member_invite,
    space_invitation_create_refuses_after_revocation => space_invitation_create,
    space_invitation_delete_refuses_after_revocation => space_invitation_delete,
    post_access_grant_refuses_after_revocation => post_access_grant,
    post_access_revoke_refuses_after_revocation => post_access_revoke,
    post_share_create_refuses_after_revocation => post_share_create,
    post_share_revoke_refuses_after_revocation => post_share_revoke,
    private_post_access_grant_refuses_after_revocation => private_post_access_grant,
    private_post_access_revoke_refuses_after_revocation => private_post_access_revoke,
    private_post_share_create_refuses_after_revocation => private_post_share_create,
    private_post_share_revoke_refuses_after_revocation => private_post_share_revoke,
}

writes_nothing! {
    investigation_prepare_makes_no_lasting_write => investigation_prepare,
}
