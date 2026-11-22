//! Table source configuration routes, sent by a space-admin of the public
//! space. Removing a member from the private space hides it, so a refused
//! request there answers 404, which the harness does not count as refused.

use super::support::{SetupFuture, call, recalled, record};
use crate::api::write_after_revocation::fixtures::{Fixture, FixtureRequest, RequestBody};
use crate::api::write_after_revocation::harness;
use crate::api::write_after_revocation::world::{Actor, PUBLIC_SPACE, World};
use axum::http::Method;
use serde_json::{Value, json};

fn configuration(label: &str) -> Value {
    json!({
        "label": label,
        "endpoint": "https://example.com/table.csv",
        "mapping": {"kind": "csv", "delimiter": ",", "header": true},
    })
}

/// Create one table source as the space-admin and record its id as `source`.
fn create_source(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        let created = call(
            world,
            Actor::SpaceAdmin,
            Method::POST,
            &format!("/spaces/{PUBLIC_SPACE}/table-sources"),
            Some(configuration("Synthetic source")),
        )
        .await;
        record(
            world,
            "source",
            created["id"].as_str().expect("table source id"),
        );
    })
}

fn table_source_create() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/spaces/{space}/table-sources",
        actor: Actor::SpaceAdmin,
        setup: None,
        request: |_| FixtureRequest {
            uri: format!("/spaces/{PUBLIC_SPACE}/table-sources"),
            body: RequestBody::Json(configuration("Synthetic source")),
        },
    }
}

fn table_source_update() -> Fixture {
    Fixture {
        method: Method::PUT,
        route: "/spaces/{space}/table-sources/{id}",
        actor: Actor::SpaceAdmin,
        setup: Some(create_source),
        request: |world| {
            let mut body = configuration("Renamed source");
            body["expectedRevision"] = "1".into();
            FixtureRequest {
                uri: format!(
                    "/spaces/{PUBLIC_SPACE}/table-sources/{}",
                    recalled(world, "source")
                ),
                body: RequestBody::Json(body),
            }
        },
    }
}

fn table_source_disable() -> Fixture {
    Fixture {
        method: Method::DELETE,
        route: "/spaces/{space}/table-sources/{id}",
        actor: Actor::SpaceAdmin,
        setup: Some(create_source),
        request: |world| FixtureRequest {
            uri: format!(
                "/spaces/{PUBLIC_SPACE}/table-sources/{}",
                recalled(world, "source")
            ),
            body: RequestBody::Json(json!({"expectedRevision": "1"})),
        },
    }
}

#[tokio::test]
async fn table_source_create_refuses_after_revocation() {
    harness::check(&table_source_create()).await;
}

#[tokio::test]
async fn table_source_update_refuses_after_revocation() {
    harness::check(&table_source_update()).await;
}

#[tokio::test]
async fn table_source_disable_refuses_after_revocation() {
    harness::check(&table_source_disable()).await;
}
