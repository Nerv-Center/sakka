//! Reads what a client still sends after its request was answered.
//!
//! Browsers and most other clients send a whole request before they read the
//! answer. If the server answers early and leaves the rest unread, the
//! connection closes under the client: it never sees the answer, and a browser
//! sends the request again. So the rest is read beside the answer and thrown
//! away, one chunk at a time. Beside it, because a client that does look for
//! an early answer gets it at once.
//!
//! This is only for clients that were let in. It ends after
//! [`BODY_IDLE_TIMEOUT`] without a byte, at the time limit of the route but at
//! the latest [`UPLOAD_ROUTE_TIMEOUT`] after the request began, and when the
//! server shuts down. The body keeps the size limit of its route.
//! Nothing of the request is held meanwhile, not even its place among the
//! uploads of the account, so the next request is not refused for it.

use std::future::poll_fn;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::BoxError;
use axum::body::{Body, BodyDataStream, Bytes, HttpBody};
use axum::extract::{MatchedPath, Request, State};
use axum::http::header::EXPECT;
use axum::middleware::Next;
use axum::response::Response;
use http_body_util::BodyExt;
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until, timeout_at};
use tokio_stream::Stream;

use super::web_config::{BODY_IDLE_TIMEOUT, UPLOAD_ROUTE_TIMEOUT, route_timeout};
use super::{ApiState, auth::AuthUser};
use crate::serve::AppState;

#[cfg(test)]
pub(super) mod tests;

/// Ends when `stopping` turns true, which it does when the server shuts down.
pub(super) async fn stopped(mut stopping: watch::Receiver<bool>) {
    if stopping.wait_for(|stop| *stop).await.is_err() {
        std::future::pending::<()>().await;
    }
}

struct Rest {
    body: BodyDataStream,
    /// Since when a reader has waited for a byte.
    silent_since: Option<Instant>,
    /// Whether the client may send: one that asked first is told to with the
    /// first read.
    invited: bool,
    ended: bool,
}

impl Rest {
    fn poll(&mut self, context: &mut Context<'_>) -> Poll<Option<Result<Bytes, axum::Error>>> {
        self.invited = true;
        let next = Pin::new(&mut self.body).poll_next(context);
        match &next {
            Poll::Pending => {
                self.silent_since.get_or_insert_with(Instant::now);
            }
            Poll::Ready(Some(Ok(_))) => self.silent_since = None,
            Poll::Ready(_) => self.ended = true,
        }
        next
    }

    async fn discard(mut self) {
        while !self.ended {
            let silent_since = self.silent_since.unwrap_or_else(Instant::now);
            tokio::select! {
                biased;
                _ = poll_fn(|context| self.poll(context)) => {}
                () = sleep_until(silent_since + BODY_IDLE_TIMEOUT) => return,
            }
        }
    }
}

struct SharedBody(Arc<Mutex<Rest>>);

impl Stream for SharedBody {
    type Item = Result<Bytes, BoxError>;

    fn poll_next(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut rest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        rest.poll(context).map_err(axum::Error::into_inner)
    }
}

impl SharedBody {
    /// Extractors look for the size limit's error at a fixed depth. A body made
    /// from a stream wraps its errors twice, one made from a body once, so this
    /// keeps the depth the error had.
    fn into_body(self) -> Body {
        let body = Body::from_stream(self);
        Body::new(
            body.map_err(|error| match error.into_inner().downcast::<axum::Error>() {
                Ok(error) => error.into_inner(),
                Err(error) => error,
            }),
        )
    }
}

/// Answers `request`, then reads the rest of its body beside the answer.
pub(super) async fn read_on<Answer: Future>(
    state: &AppState,
    request: Request,
    answer: impl FnOnce(Request) -> Answer,
) -> Answer::Output {
    if request.body().is_end_stream() {
        return answer(request).await;
    }
    let limit = request
        .extensions()
        .get::<MatchedPath>()
        .map(|path| path.as_str().strip_prefix("/api").unwrap_or(path.as_str()))
        .map_or(Duration::ZERO, |path| route_timeout(request.method(), path));
    // Work on stored files may run for a day, which is no time to wait for bytes.
    let deadline = Instant::now() + limit.min(UPLOAD_ROUTE_TIMEOUT);
    let stopping = state.upload_stop.subscribe();
    let (parts, body) = request.into_parts();
    let rest = Arc::new(Mutex::new(Rest {
        body: body.into_data_stream(),
        silent_since: None,
        invited: !parts.headers.contains_key(EXPECT),
        ended: false,
    }));
    let body = SharedBody(rest.clone()).into_body();
    let output = answer(Request::from_parts(parts, body)).await;
    // A handler that keeps the body beyond its answer reads it itself. Should
    // it drop the body half read, the rest would stay unread. No handler keeps
    // one today.
    if let Some(rest) = Arc::into_inner(rest) {
        let rest = rest.into_inner().unwrap_or_else(PoisonError::into_inner);
        if rest.invited && !rest.ended {
            tokio::spawn(async move {
                tokio::select! {
                    biased;
                    () = stopped(stopping) => {}
                    _ = timeout_at(deadline, rest.discard()) => {}
                }
            });
        }
    }
    output
}

/// [`read_on`] for every signed-in request that passed the checks before its
/// route.
pub(super) async fn read_on_signed_in(
    State(state): State<ApiState>,
    request: Request,
    next: Next,
) -> Response {
    if request.extensions().get::<AuthUser>().is_none() {
        return next.run(request).await;
    }
    read_on(&state, request, |request| next.run(request)).await
}
