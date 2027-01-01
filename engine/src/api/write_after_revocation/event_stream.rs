//! An administrator's job event stream across a loss of access.
//!
//! `GET /admin/baitai/events` streams job state changes to site admins. Each
//! test opens the stream as a site admin through the real router, reads one
//! event to show it is live, takes the admin's access away through the real
//! route, waits `AFTER_LOSS`, and sends an event for a job id of its own.
//! Within `CLOSE_LIMIT` of the loss the stream must end, or deliver no event
//! for that job. A failing test means an account that no longer has
//! administrator access keeps receiving job state changes on a stream it
//! opened before.
//!
//! One more test lets the admin stop reading before the loss: only the event
//! that was already sent may arrive when it reads again.

use crate::api::baitai_admin_handler::emit;
use crate::api::write_after_revocation::access_loss::{AccessLoss, lose_access};
use crate::api::write_after_revocation::world::{Actor, World};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use std::time::Duration;
use tokio::time::Instant;
use tower::ServiceExt;

/// The site admin that opens the stream and loses access.
const OPENER: Actor = Actor::Admin;
/// The job id of the event sent while the opener still has access.
const BEFORE_JOB: i64 = 7_100_001;
/// The job id of the event sent after the loss.
const AFTER_JOB: i64 = 7_100_002;
/// How long after the loss the second event is sent.
const AFTER_LOSS: Duration = Duration::from_millis(1500);
/// How long after the loss the stream may still carry events.
const CLOSE_LIMIT: Duration = Duration::from_secs(3);
/// How long the event sent before the loss may take to arrive.
const OPEN_LIMIT: Duration = Duration::from_secs(10);

/// What reading the stream up to a deadline found.
enum Read {
    /// The `data:` lines of one event, joined.
    Event(String),
    /// The body ended or failed.
    Ended(String),
    /// Nothing arrived before the deadline.
    Quiet,
}

/// Reads Server-Sent Events from a response body. Blocks without `data:`
/// lines, such as keep-alive comments, are skipped.
struct EventReader {
    body: Body,
    buffer: String,
}

impl EventReader {
    fn new(body: Body) -> Self {
        Self {
            body,
            buffer: String::new(),
        }
    }

    async fn next_until(&mut self, deadline: Instant) -> Read {
        loop {
            if let Some(event) = self.take_event() {
                return Read::Event(event);
            }
            let frame = match tokio::time::timeout_at(deadline, self.body.frame()).await {
                Err(_) => return Read::Quiet,
                Ok(None) => return Read::Ended("the body ended".to_owned()),
                Ok(Some(Err(error))) => return Read::Ended(format!("the body failed: {error}")),
                Ok(Some(Ok(frame))) => frame,
            };
            if let Ok(data) = frame.into_data() {
                self.buffer
                    .push_str(&String::from_utf8_lossy(&data).replace("\r\n", "\n"));
            }
        }
    }

    /// The data of the first complete event in the buffer, removing every
    /// block read up to it.
    fn take_event(&mut self) -> Option<String> {
        loop {
            let end = self.buffer.find("\n\n")?;
            let block: String = self.buffer.drain(..end + 2).collect();
            let data: Vec<&str> = block
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(|value| value.strip_prefix(' ').unwrap_or(value))
                .collect();
            if !data.is_empty() {
                return Some(data.join("\n"));
            }
        }
    }
}

/// The `job_id` of an event's JSON data.
fn job_id(data: &str) -> Option<i64> {
    serde_json::from_str::<serde_json::Value>(data)
        .ok()
        .and_then(|event| event["job_id"].as_i64())
}

/// Open the stream as [`OPENER`] with the credential `loss` takes away.
async fn open_stream(world: &World, loss: AccessLoss) -> EventReader {
    let opener = world.account(OPENER);
    let (header, value) = opener.credential_header(loss.credential());
    let request = Request::builder()
        .uri("/admin/baitai/events")
        .header(header, value)
        .body(Body::empty())
        .expect("stream request");
    let response = world.app.clone().oneshot(request).await.expect("router");
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "the stream did not open for {OPENER:?} with its {}",
        loss.credential().name()
    );
    EventReader::new(response.into_body())
}

async fn check(loss: AccessLoss) {
    let world = World::build().await;
    let opener = world.account(OPENER).clone();
    let revoker = world.account(Actor::Revoker).clone();
    let mut reader = open_stream(&world, loss).await;

    emit(&world.state, BEFORE_JOB, "processing", 10);
    match reader.next_until(Instant::now() + OPEN_LIMIT).await {
        Read::Event(data) if job_id(&data) == Some(BEFORE_JOB) => {}
        Read::Event(data) => panic!("the open stream delivered another event first: {data}"),
        Read::Ended(why) => panic!("the stream ended before the loss: {why}"),
        Read::Quiet => panic!("the open stream delivered nothing within {OPEN_LIMIT:?}"),
    }

    let how = lose_access(&world.app, loss, &opener, &revoker.session)
        .await
        .unwrap_or_else(|error| panic!("{} failed: {error}", loss.name()));
    let lost_at = Instant::now();
    tokio::time::sleep(AFTER_LOSS).await;
    emit(&world.state, AFTER_JOB, "done", 100);

    let deadline = lost_at + CLOSE_LIMIT;
    let delivered = loop {
        match reader.next_until(deadline).await {
            Read::Event(data) if job_id(&data) == Some(AFTER_JOB) => break Some(data),
            Read::Event(_) => continue,
            Read::Ended(_) | Read::Quiet => break None,
        }
    };
    if let Some(data) = delivered {
        panic!(
            "{:?} lost access ({how}), and {} ms later the stream it opened before still delivered the event for job {AFTER_JOB}: {data}",
            OPENER,
            AFTER_LOSS.as_millis()
        );
    }
}

#[tokio::test]
async fn an_admin_event_stream_ends_once_the_account_is_disabled() {
    check(AccessLoss::AccountDisabled).await;
}

#[tokio::test]
async fn an_admin_event_stream_ends_once_the_admin_role_is_removed() {
    check(AccessLoss::AdminRoleRemoved).await;
}

#[tokio::test]
async fn an_admin_event_stream_ends_once_its_session_signs_out() {
    check(AccessLoss::SignedOut).await;
}

#[tokio::test]
async fn an_admin_event_stream_ends_once_its_personal_token_is_revoked() {
    check(AccessLoss::TokenRevoked).await;
}

#[tokio::test]
async fn a_client_that_reads_again_after_the_loss_gets_only_the_event_sent_before() {
    const UNREAD: usize = 4;
    let world = World::build().await;
    let opener = world.account(OPENER).clone();
    let revoker = world.account(Actor::Revoker).clone();
    let loss = AccessLoss::AccountDisabled;
    let mut reader = open_stream(&world, loss).await;

    for _ in 0..UNREAD {
        emit(&world.state, BEFORE_JOB, "processing", 10);
        // Let the stream take up each event before the next.
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    lose_access(&world.app, loss, &opener, &revoker.session)
        .await
        .unwrap_or_else(|error| panic!("{} failed: {error}", loss.name()));
    tokio::time::sleep(AFTER_LOSS).await;

    let deadline = Instant::now() + CLOSE_LIMIT;
    let mut delivered = 0;
    while let Read::Event(_) = reader.next_until(deadline).await {
        delivered += 1;
    }
    assert!(
        delivered <= 1,
        "{delivered} of {UNREAD} events arrived {} ms after the loss",
        AFTER_LOSS.as_millis()
    );
}
