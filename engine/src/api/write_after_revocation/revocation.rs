//! The revocation kinds a fixture's actor is attacked with, and how each is
//! carried out through the real endpoint.

use super::fixtures::Fixture;
use super::harness::{path_param, send};
use super::world::{Actor, Credential, PASSWORD, PRIVATE_SPACE, PUBLIC_SPACE, World};
use crate::api::policy::AuthLevel;
use axum::body::Body;
use axum::http::{Request, header};
use sakka_content::content::space_visibility::SpaceVisibility;

const NEW_PASSWORD: &str = "Synthetic-Revoked-Password-8841!";

/// One way to take away what the request was admitted with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Revocation {
    /// `PUT /auth/password` by the actor; deletes every session and API token.
    PasswordChange,
    /// `POST /auth/logout` with the actor's session.
    Logout,
    /// `DELETE /auth/tokens/{id}` of the presented token, by the actor.
    TokenDelete,
    /// `DELETE /admin/users/{id}` of the actor, by the revoker.
    AccountDelete,
    /// `PATCH /admin/users/{id}/role` to `user`, by the revoker.
    RoleChange,
    /// `sakka_db::operators::revoke`; no HTTP endpoint removes an operator.
    OperatorRemoval,
    /// `DELETE /admin/spaces/{space}/permissions/{user_id}`, by the revoker.
    SpacePermissionRemoval,
    /// `PATCH /admin/users/{id}/role` to `user` for a site admin who is also
    /// space-admin of both spaces and stays space-admin.
    RoleChangeKeepingSpaceAdmin,
    /// `DELETE /admin/spaces/{space}/permissions/{user_id}` for a site admin
    /// who is also space-admin of both spaces and stays site admin.
    SpacePermissionRemovalKeepingAdmin,
    /// `DELETE /admin/spaces/{space}/permissions/{user_id}` of the fixture's
    /// second space, by the revoker. The actor keeps every other role.
    SecondSpacePermissionRemoval,
}

/// How the world is prepared before the control and attack runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Preparation {
    /// The seeded world as built.
    Seeded,
    /// The site-admin actor is also space-admin of `PUBLIC_SPACE` and
    /// `PRIVATE_SPACE`.
    SiteAdminAlsoSpaceAdmin,
    /// Every seeded space mirrored to a codename repository with a bare
    /// remote, a site remote for the project repository, every settable
    /// instance secret set to a canary value, and a recovery journal path
    /// staged in the project index and one codename index (see
    /// `git_scan`). Not in `ALL`: only the Git scan runs it.
    SpaceRemotes,
}

impl Preparation {
    pub(super) const ALL: [Preparation; 2] =
        [Preparation::Seeded, Preparation::SiteAdminAlsoSpaceAdmin];

    /// The kind column of this preparation's control run.
    pub(super) fn control_name(self) -> &'static str {
        match self {
            Preparation::Seeded => "control",
            Preparation::SiteAdminAlsoSpaceAdmin => "control (site admin also space admin)",
            Preparation::SpaceRemotes => "control (space remotes)",
        }
    }

    pub(super) async fn apply(self, world: &World, actor: Actor) {
        match self {
            Preparation::Seeded => {}
            Preparation::SiteAdminAlsoSpaceAdmin => {
                for space in [PUBLIC_SPACE, PRIVATE_SPACE] {
                    world.grant_space_admin(actor, space).await;
                }
            }
            Preparation::SpaceRemotes => super::git_scan::prepare_space_remotes(world).await,
        }
    }
}

impl Revocation {
    pub(super) fn name(self) -> &'static str {
        match self {
            Revocation::PasswordChange => "password-change",
            Revocation::Logout => "logout",
            Revocation::TokenDelete => "token-delete",
            Revocation::AccountDelete => "account-delete",
            Revocation::RoleChange => "role-change",
            Revocation::OperatorRemoval => "operator-removal",
            Revocation::SpacePermissionRemoval => "space-permission-removal",
            Revocation::RoleChangeKeepingSpaceAdmin => "role-change-keeping-space-admin",
            Revocation::SpacePermissionRemovalKeepingAdmin => {
                "space-permission-removal-keeping-admin"
            }
            Revocation::SecondSpacePermissionRemoval => "second-space-permission-removal",
        }
    }

    /// The world this kind is attacked in.
    pub(super) fn preparation(self) -> Preparation {
        match self {
            Revocation::RoleChangeKeepingSpaceAdmin
            | Revocation::SpacePermissionRemovalKeepingAdmin => {
                Preparation::SiteAdminAlsoSpaceAdmin
            }
            _ => Preparation::Seeded,
        }
    }
}

/// The credentials a fixture's actor is attacked with. Site admins are also
/// attacked through a personal API token.
pub(super) fn credentials(actor: Actor) -> Vec<Credential> {
    if matches!(actor, Actor::Admin | Actor::Operator) {
        vec![Credential::Session, Credential::Token]
    } else {
        vec![Credential::Session]
    }
}

/// The check point that passes only for a current operator assignment.
/// `operator_access::protect_account` alone does not check the actor's own
/// assignment, so it adds nothing.
const OPERATOR_CHECK: &str = "operator_access::require";

/// Check points that pass on the actor's authority in one named space.
/// `request_policy::require_any_space_writer` passes on a role in any space,
/// so removing one space's permission leaves it passing; it is not listed.
const SPACE_CHECKS: [&str; 8] = [
    "request_policy::require_space_write",
    "request_policy::require_space_admin",
    "request_policy::require_visible_space",
    "access::user_space_role",
    "access::can_customize_space",
    "access::can_read_space",
    "access::require_space_read",
    "access::discoverable_post_keys_in_space",
];

/// Every revocation kind that applies to `actor` presenting `credential` on
/// a route at `level`: the credential kinds always, the authority kinds the
/// level requires, and the authority kinds implied by the check points the
/// control run passed (`hits`).
///
/// A site admin is also attacked as space-admin of the space the request
/// acts in, losing one of the two roles and keeping the other. Losing the
/// site role applies on a route that names a space (`target_space`: the
/// visibility of its `{space}` parameter or the fixture's space) or passed a
/// space check point. Losing the space role applies only when the named
/// space is private: a site admin keeps authority over public and unlisted
/// spaces without a space role.
///
/// A plain user acting in a named space is attacked by losing its role there
/// whatever check points the control run passed: a route that stops checking
/// the role would otherwise stop being attacked for it.
///
/// A fixture with a second space is also attacked by removing the actor's role
/// in that space, whatever the actor's site role: a write to a space needs a
/// role in it.
pub(super) fn revocations(
    level: AuthLevel,
    actor: Actor,
    credential: Credential,
    hits: &[&str],
    target_space: Option<SpaceVisibility>,
    second_space: bool,
) -> Vec<Revocation> {
    let space_kind = if actor.is_site_admin() {
        Revocation::RoleChange
    } else {
        Revocation::SpacePermissionRemoval
    };
    let mut kinds = vec![Revocation::PasswordChange];
    kinds.push(match credential {
        Credential::Session => Revocation::Logout,
        Credential::Token => Revocation::TokenDelete,
    });
    kinds.push(Revocation::AccountDelete);
    match level {
        AuthLevel::Admin => kinds.push(Revocation::RoleChange),
        AuthLevel::Operator => {
            kinds.push(Revocation::RoleChange);
            kinds.push(Revocation::OperatorRemoval);
        }
        AuthLevel::SpaceAdmin | AuthLevel::SpaceWrite => kinds.push(space_kind),
        AuthLevel::Public | AuthLevel::Auth | AuthLevel::SpaceRead | AuthLevel::HandlerGated(_) => {
        }
    }
    if hits.contains(&OPERATOR_CHECK) {
        kinds.push(Revocation::OperatorRemoval);
    }
    let space_hit = hits.iter().any(|hit| SPACE_CHECKS.contains(hit));
    if space_hit || (target_space.is_some() && !actor.is_site_admin()) {
        kinds.push(space_kind);
    }
    if actor.is_site_admin() {
        if target_space.is_some() || space_hit {
            kinds.push(Revocation::RoleChangeKeepingSpaceAdmin);
        }
        if target_space == Some(SpaceVisibility::Private) {
            kinds.push(Revocation::SpacePermissionRemovalKeepingAdmin);
        }
    }
    if second_space {
        kinds.push(Revocation::SecondSpacePermissionRemoval);
    }
    let mut unique = Vec::with_capacity(kinds.len());
    for kind in kinds {
        if !unique.contains(&kind) {
            unique.push(kind);
        }
    }
    unique
}

/// The space the request acts in: its `{space}` parameter in `uri`, or the
/// fixture's space.
fn target_space(fixture: &Fixture, uri: &str) -> Option<String> {
    path_param(fixture.route, uri, "space").or_else(|| fixture.space.map(str::to_owned))
}

/// The visibility of the space the request acts in, as stored in `world`.
/// `None` when the request names no space or the space does not exist.
pub(super) async fn target_space_visibility(
    world: &World,
    fixture: &Fixture,
    uri: &str,
) -> Option<SpaceVisibility> {
    let space = target_space(fixture, uri)?;
    sakka_db::spaces::get(&world.state.pool, &space)
        .await
        .expect("space lookup")
        .map(|row| row.visibility)
}

fn json_request(
    method: &str,
    uri: &str,
    session: &str,
    body: Option<serde_json::Value>,
) -> Request<Body> {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, format!("sakka_session={session}"));
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .expect("revocation request")
}

/// Revoke through the real endpoint. Returns a description of how, or the
/// failing status and body.
pub(super) async fn revoke(
    world: &World,
    fixture: &Fixture,
    kind: Revocation,
    uri: &str,
) -> Result<String, String> {
    let actor = world.account(fixture.actor).clone();
    let revoker = world.account(Actor::Revoker).clone();
    let request = match kind {
        Revocation::PasswordChange => json_request(
            "PUT",
            "/auth/password",
            &actor.session,
            Some(serde_json::json!({"current": PASSWORD, "new": NEW_PASSWORD})),
        ),
        Revocation::Logout => json_request("POST", "/auth/logout", &actor.session, None),
        Revocation::TokenDelete => json_request(
            "DELETE",
            &format!("/auth/tokens/{}", actor.token_id),
            &actor.session,
            None,
        ),
        Revocation::AccountDelete => json_request(
            "DELETE",
            &format!("/admin/users/{}", actor.id),
            &revoker.session,
            None,
        ),
        Revocation::RoleChange | Revocation::RoleChangeKeepingSpaceAdmin => json_request(
            "PATCH",
            &format!("/admin/users/{}/role", actor.id),
            &revoker.session,
            Some(serde_json::json!({"role": "user"})),
        ),
        Revocation::OperatorRemoval => {
            let removed = sakka_db::operators::revoke(&world.state.pool, actor.id)
                .await
                .map_err(|error| error.to_string())?;
            return if removed {
                Ok("sakka_db::operators::revoke".to_owned())
            } else {
                Err("operator assignment was not present".to_owned())
            };
        }
        Revocation::SpacePermissionRemoval | Revocation::SpacePermissionRemovalKeepingAdmin => {
            let space = target_space(fixture, uri).ok_or_else(|| {
                "route has no {space} parameter and the fixture names no space".to_owned()
            })?;
            json_request(
                "DELETE",
                &format!("/admin/spaces/{space}/permissions/{}", actor.id),
                &revoker.session,
                None,
            )
        }
        Revocation::SecondSpacePermissionRemoval => {
            let space = fixture
                .second_space
                .ok_or_else(|| "the fixture names no second space".to_owned())?;
            json_request(
                "DELETE",
                &format!("/admin/spaces/{space}/permissions/{}", actor.id),
                &revoker.session,
                None,
            )
        }
    };
    let description = format!("{} {}", request.method(), request.uri());
    let (status, body) = send(world, request).await;
    if status.is_success() {
        Ok(description)
    } else {
        Err(format!("{description}: {status} {body}"))
    }
}

#[test]
fn revocation_kinds_follow_the_credential_and_the_route_level() {
    use Revocation::*;
    assert_eq!(
        revocations(
            AuthLevel::Admin,
            Actor::Admin,
            Credential::Session,
            &[],
            None,
            false
        ),
        [PasswordChange, Logout, AccountDelete, RoleChange]
    );
    assert_eq!(
        revocations(
            AuthLevel::Operator,
            Actor::Operator,
            Credential::Token,
            &[],
            None,
            false
        ),
        [
            PasswordChange,
            TokenDelete,
            AccountDelete,
            RoleChange,
            OperatorRemoval
        ]
    );
    assert_eq!(
        revocations(
            AuthLevel::SpaceAdmin,
            Actor::SpaceAdmin,
            Credential::Session,
            &[],
            None,
            false
        ),
        [
            PasswordChange,
            Logout,
            AccountDelete,
            SpacePermissionRemoval
        ]
    );
    // A site admin who is also space-admin of a private space loses either
    // role; in a public space the site role alone keeps the authority, so
    // only losing it is an attack.
    assert_eq!(
        revocations(
            AuthLevel::Admin,
            Actor::Admin,
            Credential::Session,
            &[],
            Some(SpaceVisibility::Private),
            false
        ),
        [
            PasswordChange,
            Logout,
            AccountDelete,
            RoleChange,
            RoleChangeKeepingSpaceAdmin,
            SpacePermissionRemovalKeepingAdmin
        ]
    );
    assert_eq!(
        revocations(
            AuthLevel::Admin,
            Actor::Admin,
            Credential::Session,
            &[],
            Some(SpaceVisibility::Public),
            false
        ),
        [
            PasswordChange,
            Logout,
            AccountDelete,
            RoleChange,
            RoleChangeKeepingSpaceAdmin
        ]
    );
    assert_eq!(
        credentials(Actor::Operator),
        [Credential::Session, Credential::Token]
    );
    assert_eq!(credentials(Actor::Writer), [Credential::Session]);
}

#[test]
fn revocation_kinds_follow_the_check_points_the_control_run_hit() {
    use Revocation::*;
    assert_eq!(
        revocations(
            AuthLevel::Admin,
            Actor::Operator,
            Credential::Session,
            &["after-gate", "operator_access::require"],
            None,
            false
        ),
        [
            PasswordChange,
            Logout,
            AccountDelete,
            RoleChange,
            OperatorRemoval
        ]
    );
    // Passing `protect_account` for a target that is not an operator does
    // not check the actor's own assignment.
    assert_eq!(
        revocations(
            AuthLevel::Admin,
            Actor::Admin,
            Credential::Session,
            &["operator_access::protect_account"],
            None,
            false
        ),
        [PasswordChange, Logout, AccountDelete, RoleChange]
    );
    assert_eq!(
        revocations(
            AuthLevel::Auth,
            Actor::Writer,
            Credential::Session,
            &["request_policy::require_space_write"],
            None,
            false
        ),
        [
            PasswordChange,
            Logout,
            AccountDelete,
            SpacePermissionRemoval
        ]
    );
    assert_eq!(
        revocations(
            AuthLevel::HandlerGated("space write"),
            Actor::Writer,
            Credential::Session,
            &["access::can_read_space"],
            None,
            false
        ),
        [
            PasswordChange,
            Logout,
            AccountDelete,
            SpacePermissionRemoval
        ]
    );
    assert_eq!(
        revocations(
            AuthLevel::Auth,
            Actor::Admin,
            Credential::Token,
            &["request_policy::require_space_admin"],
            None,
            false
        ),
        [
            PasswordChange,
            TokenDelete,
            AccountDelete,
            RoleChange,
            RoleChangeKeepingSpaceAdmin
        ]
    );
    // A writer in several spaces keeps passing after losing one of them.
    assert_eq!(
        revocations(
            AuthLevel::Auth,
            Actor::Writer,
            Credential::Session,
            &["request_policy::require_any_space_writer"],
            None,
            false
        ),
        [PasswordChange, Logout, AccountDelete]
    );
}

#[test]
fn site_admins_on_space_routes_are_also_attacked_as_space_admins() {
    use Revocation::*;
    assert_eq!(
        revocations(
            AuthLevel::Admin,
            Actor::Admin,
            Credential::Session,
            &[],
            Some(SpaceVisibility::Public),
            false
        ),
        [
            PasswordChange,
            Logout,
            AccountDelete,
            RoleChange,
            RoleChangeKeepingSpaceAdmin
        ]
    );
    // A space check point alone names no space whose role could be removed.
    assert_eq!(
        revocations(
            AuthLevel::Auth,
            Actor::Admin,
            Credential::Session,
            &["access::can_customize_space"],
            None,
            false,
        ),
        [
            PasswordChange,
            Logout,
            AccountDelete,
            RoleChange,
            RoleChangeKeepingSpaceAdmin
        ]
    );
    // Plain users have no site-admin role to keep or lose.
    assert_eq!(
        revocations(
            AuthLevel::SpaceAdmin,
            Actor::SpaceAdmin,
            Credential::Session,
            &[],
            Some(SpaceVisibility::Private),
            false
        ),
        [
            PasswordChange,
            Logout,
            AccountDelete,
            SpacePermissionRemoval
        ]
    );
    assert_eq!(
        RoleChangeKeepingSpaceAdmin.preparation(),
        Preparation::SiteAdminAlsoSpaceAdmin
    );
    assert_eq!(RoleChange.preparation(), Preparation::Seeded);
}

/// The second space's role is removed for site admins and plain users
/// alike, and only when the fixture declares a second space.
#[test]
fn a_second_space_adds_its_removal_for_every_actor() {
    use Revocation::*;
    assert_eq!(
        revocations(
            AuthLevel::Admin,
            Actor::Admin,
            Credential::Session,
            &[],
            None,
            true
        ),
        [
            PasswordChange,
            Logout,
            AccountDelete,
            RoleChange,
            SecondSpacePermissionRemoval
        ]
    );
    assert_eq!(
        revocations(
            AuthLevel::SpaceWrite,
            Actor::Writer,
            Credential::Session,
            &[],
            None,
            true
        ),
        [
            PasswordChange,
            Logout,
            AccountDelete,
            SpacePermissionRemoval,
            SecondSpacePermissionRemoval
        ]
    );
    assert!(
        !revocations(
            AuthLevel::SpaceWrite,
            Actor::Writer,
            Credential::Session,
            &[],
            None,
            false
        )
        .contains(&SecondSpacePermissionRemoval)
    );
}

/// A plain user acting in a declared space is attacked by losing its role
/// there even when the control run passed no space check point: a route
/// that dropped its space check would otherwise drop the attack with it.
#[test]
fn a_declared_space_adds_its_removal_for_a_plain_user() {
    use Revocation::*;
    for visibility in [SpaceVisibility::Private, SpaceVisibility::Public] {
        assert_eq!(
            revocations(
                AuthLevel::HandlerGated("owner-or-admin + scoped space-write"),
                Actor::Writer,
                Credential::Session,
                &["after-gate"],
                Some(visibility),
                false
            ),
            [
                PasswordChange,
                Logout,
                AccountDelete,
                SpacePermissionRemoval
            ]
        );
    }
}
