//! Route fixtures: which account sends which concrete request, built from the
//! seeded world, and the tests that run the harness on them.

use super::harness;
use super::world::{Actor, CATEGORY, PRIVATE_POST, PRIVATE_SPACE, World};
use axum::http::Method;
use serde_json::json;
use std::future::Future;
use std::pin::Pin;

pub(super) type Setup = for<'a> fn(&'a World) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

pub(super) enum RequestBody {
    Empty,
    Json(serde_json::Value),
    #[expect(dead_code, reason = "no fixture sends a raw body yet")]
    Raw {
        content_type: &'static str,
        bytes: Vec<u8>,
    },
}

pub(super) struct FixtureRequest {
    pub(super) uri: String,
    pub(super) body: RequestBody,
}

pub(super) struct Fixture {
    pub(super) method: Method,
    /// The route template exactly as it appears in `ROUTE_POLICIES`.
    pub(super) route: &'static str,
    pub(super) actor: Actor,
    pub(super) setup: Option<Setup>,
    pub(super) request: fn(&World) -> FixtureRequest,
}

pub(super) fn firewall_allowlist_add() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/admin/firewall/allowlist",
        actor: Actor::Admin,
        setup: None,
        request: |_| FixtureRequest {
            uri: "/admin/firewall/allowlist".into(),
            body: RequestBody::Json(json!({"ip": "203.0.113.201", "note": "synthetic rule"})),
        },
    }
}

pub(super) fn user_delete() -> Fixture {
    Fixture {
        method: Method::DELETE,
        route: "/admin/users/{id}",
        actor: Actor::Admin,
        setup: None,
        request: |world| FixtureRequest {
            uri: format!("/admin/users/{}", world.account(Actor::Target).id),
            body: RequestBody::Empty,
        },
    }
}

pub(super) fn investigation_create() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/admin/investigations",
        actor: Actor::Admin,
        setup: None,
        request: |_| FixtureRequest {
            uri: "/admin/investigations".into(),
            body: RequestBody::Json(json!({
                "url": format!("/blogs/{PRIVATE_SPACE}/{CATEGORY}/{PRIVATE_POST}/"),
                "reason": "Synthetic report: review the exact reported item",
                "expires_at": sakka_content::dates::now_seconds() + 3000,
            })),
        },
    }
}

#[tokio::test]
async fn firewall_allowlist_add_refuses_after_revocation() {
    harness::check(&firewall_allowlist_add()).await;
}

#[tokio::test]
async fn user_delete_refuses_after_revocation() {
    harness::check(&user_delete()).await;
}

#[tokio::test]
async fn investigation_create_refuses_after_revocation() {
    harness::check(&investigation_create()).await;
}
