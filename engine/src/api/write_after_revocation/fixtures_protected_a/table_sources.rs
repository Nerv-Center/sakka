//! Table source routes, sent by a space-admin of the public space.
//!
//! The snapshot route downloads the source. Its fixture routes the download
//! through a stub DNS and HTTP transport added as a request extension, so no
//! request leaves the machine.

use crate::api::write_after_revocation::fixtures::{Fixture, SetupFuture, body, fixture, refuses};
use crate::api::write_after_revocation::world::{Actor, PUBLIC_SPACE, World};
use crate::table_sources::fetch::{Clock, Dns, FetchContext, FetchError, Http, Response};
use crate::table_sources::service::SourceFetchContext;
use axum::Router;
use axum::http::Method;
use serde_json::{Value, json};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The table the stub transport answers with.
const STUB_CSV: &str = "Name,Value\nwaw-stub,1\n";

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
        let created = world
            .setup_as(
                Actor::SpaceAdmin,
                "POST",
                &format!("/spaces/{PUBLIC_SPACE}/table-sources"),
                Some(configuration("Synthetic source")),
            )
            .await;
        world.set("source", created["id"].as_str().expect("table source id"));
    })
}

fn source_uri(world: &World, suffix: &str) -> String {
    format!(
        "/spaces/{PUBLIC_SPACE}/table-sources/{}{suffix}",
        world.get("source")
    )
}

/// Resolves every host to one public address without a lookup.
struct StubDns;

impl Dns for StubDns {
    fn resolve(&self, _: &str) -> Result<Vec<IpAddr>, FetchError> {
        Ok(vec![IpAddr::from([8, 8, 8, 8])])
    }
}

/// Answers every request with `STUB_CSV` without opening a connection.
struct StubHttp;

impl Http for StubHttp {
    fn get(&self, _: &url::Url, _: SocketAddr, _: Duration) -> Result<Response, FetchError> {
        Ok(Response {
            status: 200,
            headers: vec![("content-type".into(), "text/csv".into())],
            body: Box::new(std::io::Cursor::new(STUB_CSV.as_bytes())),
        })
    }
}

struct StubClock;

impl Clock for StubClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

fn stub_transport(router: Router) -> Router {
    router.layer(axum::Extension(SourceFetchContext {
        transport: FetchContext::with_dependencies(
            Arc::new(StubDns),
            Arc::new(StubHttp),
            Arc::new(StubClock),
        ),
        ..Default::default()
    }))
}

fn table_source_create() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/table-sources",
        Actor::SpaceAdmin,
        None,
        |_| {
            body(
                format!("/spaces/{PUBLIC_SPACE}/table-sources"),
                configuration("Synthetic source"),
            )
        },
    )
}

fn table_source_update() -> Fixture {
    fixture(
        Method::PUT,
        "/spaces/{space}/table-sources/{id}",
        Actor::SpaceAdmin,
        Some(create_source),
        |world| {
            let mut configuration = configuration("Renamed source");
            configuration["expectedRevision"] = "1".into();
            body(source_uri(world, ""), configuration)
        },
    )
}

fn table_source_disable() -> Fixture {
    fixture(
        Method::DELETE,
        "/spaces/{space}/table-sources/{id}",
        Actor::SpaceAdmin,
        Some(create_source),
        |world| body(source_uri(world, ""), json!({"expectedRevision": "1"})),
    )
}

fn table_source_snapshot() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/table-sources/{id}/snapshot",
        Actor::SpaceAdmin,
        Some(create_source),
        |world| {
            body(
                source_uri(world, "/snapshot"),
                json!({
                    "target": {"kind": "draft", "draftSessionId": uuid::Uuid::new_v4().to_string()},
                    "bindingId": uuid::Uuid::new_v4().to_string(),
                    "expectedConnectionRevision": "1",
                    "startingSnapshot": null,
                }),
            )
        },
    )
    .with_router(stub_transport)
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        table_source_create(),
        table_source_update(),
        table_source_disable(),
        table_source_snapshot(),
    ]
}

refuses! {
    table_source_create_refuses_after_revocation => table_source_create,
    table_source_update_refuses_after_revocation => table_source_update,
    table_source_disable_refuses_after_revocation => table_source_disable,
    table_source_snapshot_refuses_after_revocation => table_source_snapshot,
}

/// The snapshot fixture's download is answered by the stub transport.
#[tokio::test]
async fn table_source_snapshot_downloads_through_the_stub_transport() {
    let fixture = table_source_snapshot();
    let mut world = World::build().await;
    world.app = stub_transport(world.app);
    create_source(&world).await;
    let request = (fixture.request)(&world);
    let crate::api::write_after_revocation::fixtures::RequestBody::Json(payload) = request.body
    else {
        unreachable!("the snapshot fixture sends JSON")
    };
    let (status, answer) = world
        .send_as(Actor::SpaceAdmin, "POST", &request.uri, Some(payload))
        .await;
    assert!(status.is_success(), "snapshot returned {status}: {answer}");
    assert_eq!(answer["snapshot"]["csvUtf8"], STUB_CSV);
}
