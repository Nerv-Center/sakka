//! The live job events of the admin queue, for as long as the account that
//! opened the stream may read them.
//!
//! A stream stays open for hours, so the check made when it opened says
//! nothing about the account later. Each stream repeats the check before an
//! event when the last one is older than [`ACCESS_RECHECK`], and every
//! [`IDLE_RECHECK`] while there are no events. It ends when the check fails.
//! The browser then opens a new stream, which the route refuses.
//! A stream also ends when the server stops, because the shutdown waits for it.
//!
//! An event is checked when there is room for it in the queue to the client,
//! which holds one. For a client that stops reading, at most that one and what
//! the connection already took were checked before it lost access.

use super::*;
use axum::response::sse::{Event, KeepAlive, Sse};
use sakka_db::grant_authority::{GrantActor, GrantStatus, current_unlocked};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};
use tokio::time::Instant;
use tokio_stream::{Stream, wrappers::ReceiverStream};

/// How long one access check holds for the events after it.
const ACCESS_RECHECK: Duration = Duration::from_secs(1);
/// How often a stream without events checks whether it may stay open.
const IDLE_RECHECK: Duration = Duration::from_secs(30);

type SseEvent = Result<Event, std::convert::Infallible>;

/// The account that opened a stream and the credential it presented.
struct Reader {
    pool: sakka_db::Pool,
    user_id: i64,
    /// `None` for the global token.
    presenting_hash: Option<String>,
}

impl Reader {
    /// Whether the credential still works and belongs to an enabled site admin.
    /// A failed query counts as no.
    async fn allowed(&self) -> bool {
        let actor = match self.presenting_hash.as_deref() {
            Some(presenting_hash) => GrantActor::Personal {
                user_id: self.user_id,
                presenting_hash,
            },
            None => GrantActor::GlobalToken,
        };
        matches!(
            current_unlocked(&self.pool, actor).await,
            Ok(GrantStatus::Current)
        )
    }
}

/// `GET /api/admin/baitai/events` — Server-Sent Events stream of baitai job-state
/// changes for the live admin queue (instance-admin–gated). Each message is a
/// JSON `BaitaiEvent`; the client patches a row's `progress` in place, or
/// refetches the enriched list when a job's status changes or a new job appears.
/// Lagged events (a very slow client) are skipped — the next reconcile fills the
/// gap.
pub async fn events(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
) -> Result<Sse<impl Stream<Item = SseEvent>>, ApiError> {
    let presenting_hash = if user.id == 0 {
        None
    } else {
        let hash = crate::api::presented_credential_hash(&headers, state.is_https);
        Some(hash.ok_or_else(|| {
            ApiError(
                axum::http::StatusCode::UNAUTHORIZED,
                "Credential revoked".into(),
            )
        })?)
    };
    let reader = Reader {
        pool: state.pool.clone(),
        user_id: user.id,
        presenting_hash,
    };
    let (client, receiver) = mpsc::channel(1);
    let events = state.baitai_events.subscribe();
    let stopping = state.upload_stop.subscribe();
    tokio::spawn(async move {
        tokio::select! {
            () = crate::api::rest_of_body::stopped(stopping) => {}
            () = forward(events, reader, client, IDLE_RECHECK) => {}
        }
    });
    Ok(Sse::new(ReceiverStream::new(receiver)).keep_alive(KeepAlive::default()))
}

/// Send `events` to `client` until it leaves or `reader` loses access, which
/// is checked every `idle_recheck` while there are none.
async fn forward(
    mut events: broadcast::Receiver<BaitaiEvent>,
    reader: Reader,
    client: mpsc::Sender<SseEvent>,
    idle_recheck: Duration,
) {
    let mut checked = Instant::now();
    loop {
        let Ok(room) = client.reserve().await else {
            return;
        };
        let received = tokio::select! {
            () = client.closed() => return,
            received = tokio::time::timeout_at(checked + idle_recheck, events.recv()) => received,
        };
        let event = match received {
            Ok(Ok(event)) => Some(event),
            Ok(Err(broadcast::error::RecvError::Closed)) => return,
            Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
            Err(_) => None,
        };
        if event.is_none() || checked.elapsed() >= ACCESS_RECHECK {
            let started = Instant::now();
            if !reader.allowed().await {
                return;
            }
            checked = started;
        }
        if let Some(event) = event {
            room.send(Ok(Event::default().json_data(event).unwrap_or_default()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the stream of `reader`, which gets no event, ends within `limit`.
    async fn ends_without_an_event(reader: Reader, limit: Duration) -> bool {
        let (_events, receiver) = broadcast::channel(1);
        let (client, mut stream) = mpsc::channel(1);
        tokio::spawn(forward(receiver, reader, client, Duration::from_millis(20)));
        tokio::time::timeout(limit, stream.recv())
            .await
            .is_ok_and(|event| event.is_none())
    }

    #[tokio::test]
    async fn a_stream_without_events_ends_once_its_credential_is_gone() {
        let pool = sakka_db::test_support::pool().await;
        let revoked = Reader {
            pool: pool.clone(),
            user_id: 1,
            presenting_hash: Some("revoked".into()),
        };
        assert!(ends_without_an_event(revoked, Duration::from_secs(10)).await);
        let current = Reader {
            pool,
            user_id: 0,
            presenting_hash: None,
        };
        assert!(!ends_without_an_event(current, Duration::from_millis(300)).await);
    }
}
