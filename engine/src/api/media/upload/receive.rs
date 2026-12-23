//! Receives a multipart upload at the client's pace.
//! Every wait for the client ends after [`UPLOAD_IDLE_TIMEOUT`] without a
//! byte, or when the server shuts down. File bytes go to a temporary file, so
//! a slow upload holds a few hundred KB of memory. Nothing here takes a
//! processing slot, a storage lock or a database connection.

use std::pin::{Pin, pin};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, BodyDataStream, Bytes};
use axum::extract::multipart::{Field, Multipart, MultipartError};
use axum::extract::{FromRequest, Request};
use axum::http::StatusCode;
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until};
use tokio_stream::Stream;

use crate::api::ApiError;
use crate::api::media::MAX_FILE_SIZE;
use crate::api::web_config::UPLOAD_BODY_BYTES;

mod file;
#[cfg(test)]
mod tests;

pub(super) use file::ReceivedFile;
pub(crate) use file::remove_leftovers;

/// How long an upload may go without sending a byte.
pub(crate) const UPLOAD_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
/// How many file bytes are collected before they are written.
const WRITE_BYTES: usize = 256 * 1024;
/// The longest value of a text field.
const MAX_TEXT_BYTES: usize = 64 * 1024;
/// How much body one poll of the parser may take in. The parser reads until
/// its source has nothing ready, so without this a fast client fills memory.
const POLL_BYTES: usize = 64 * 1024;
/// How much body may arrive before the parser finds what it waits for.
const MAX_UNPARSED_BYTES: usize = 256 * 1024;

struct Arrivals {
    last: Instant,
    this_poll: usize,
    unparsed: usize,
    too_long: bool,
}

/// The request body, recording when bytes arrive and how many the parser has
/// taken in without returning anything.
struct PacedBody {
    body: BodyDataStream,
    arrivals: Arc<Mutex<Arrivals>>,
}

fn lock(arrivals: &Mutex<Arrivals>) -> MutexGuard<'_, Arrivals> {
    arrivals.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Stream for PacedBody {
    type Item = Result<Bytes, axum::Error>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = &mut *self;
        let mut arrivals = lock(&this.arrivals);
        // Checked first: one frame can exceed both limits and still hold what
        // the parser waits for.
        if arrivals.this_poll >= POLL_BYTES {
            arrivals.this_poll = 0;
            context.waker().wake_by_ref();
            return Poll::Pending;
        }
        if arrivals.unparsed >= MAX_UNPARSED_BYTES {
            arrivals.too_long = true;
            return Poll::Ready(Some(Err(axum::Error::new("form field is too long"))));
        }
        let next = Pin::new(&mut this.body).poll_next(context);
        match &next {
            Poll::Ready(Some(Ok(chunk))) if !chunk.is_empty() => {
                arrivals.last = Instant::now();
                arrivals.this_poll += chunk.len();
                arrivals.unparsed += chunk.len();
            }
            Poll::Pending => arrivals.this_poll = 0,
            Poll::Ready(_) => {}
        }
        next
    }
}

/// Ends when `stopping` turns true, which it does when the server shuts down.
pub(super) async fn stopped(mut stopping: watch::Receiver<bool>) {
    if stopping.wait_for(|stop| *stop).await.is_err() {
        std::future::pending::<()>().await;
    }
}

pub(super) fn shutting_down() -> ApiError {
    ApiError::service_unavailable("The server is shutting down. Try again.")
}

struct Pace {
    arrivals: Arc<Mutex<Arrivals>>,
    stopping: watch::Receiver<bool>,
}

impl Pace {
    /// Waits for the client to send what `parse` needs. The time the server
    /// spends on its own work between two waits is not counted as idle.
    async fn wait<T>(
        &self,
        parse: impl Future<Output = Result<T, MultipartError>>,
    ) -> Result<T, ApiError> {
        let started = Instant::now();
        lock(&self.arrivals).unparsed = 0;
        let mut stopped = pin!(stopped(self.stopping.clone()));
        let mut parse = pin!(parse);
        let mut deadline = started + UPLOAD_IDLE_TIMEOUT;
        loop {
            tokio::select! {
                biased;
                parsed = &mut parse => {
                    return parsed.map_err(|error| {
                        if lock(&self.arrivals).too_long {
                            field_too_long()
                        } else {
                            refused_form(error)
                        }
                    });
                }
                () = &mut stopped => return Err(shutting_down()),
                () = sleep_until(deadline) => {
                    deadline = lock(&self.arrivals).last.max(started) + UPLOAD_IDLE_TIMEOUT;
                    if deadline <= Instant::now() {
                        // Not 408: browsers send the whole upload again on it.
                        return Err(ApiError::bad_request(
                            "The upload stopped sending data. Try again.",
                        ));
                    }
                }
            }
        }
    }
}

fn field_too_long() -> ApiError {
    ApiError::bad_request("A form field is too long")
}

/// The answer to a form the parser gave up on. A body that could not be read
/// for another reason than its size is a server error.
fn refused_form(error: MultipartError) -> ApiError {
    // The limit is set around the paced body, so its error arrives wrapped
    // more than once and the parser's own status does not find it.
    let too_large =
        std::iter::successors(std::error::Error::source(&error), |&error| error.source())
            .any(|error| error.is::<http_body_util::LengthLimitError>());
    if too_large {
        ApiError::payload_too_large(format!(
            "Upload too large (max {} MB)",
            UPLOAD_BODY_BYTES / 1024 / 1024
        ))
    } else if error.status() == StatusCode::BAD_REQUEST {
        ApiError::bad_request(format!("Failed to read upload: {error}"))
    } else {
        error.into()
    }
}

/// The multipart form of one upload request.
pub(super) struct Form {
    multipart: Multipart,
    pace: Pace,
}

impl Form {
    /// `stopping` turns true when the server shuts down.
    pub(super) async fn open(
        request: Request,
        stopping: watch::Receiver<bool>,
    ) -> Result<Self, ApiError> {
        let arrivals = Arc::new(Mutex::new(Arrivals {
            last: Instant::now(),
            this_poll: 0,
            unparsed: 0,
            too_long: false,
        }));
        let request = request.map(|body| {
            Body::from_stream(PacedBody {
                body: body.into_data_stream(),
                arrivals: Arc::clone(&arrivals),
            })
        });
        let multipart = Multipart::from_request(request, &())
            .await
            .map_err(|rejection| ApiError(rejection.status(), rejection.body_text()))?;
        Ok(Self {
            multipart,
            pace: Pace { arrivals, stopping },
        })
    }

    /// The next field. The previous one must have been read to its end.
    pub(super) async fn next_part(&mut self) -> Result<Option<Part<'_>>, ApiError> {
        let field = self.pace.wait(self.multipart.next_field()).await?;
        Ok(field.map(|field| Part {
            field,
            pace: &self.pace,
        }))
    }
}

/// One field of the form. Its value has not been read yet.
pub(super) struct Part<'a> {
    field: Field<'a>,
    pace: &'a Pace,
}

impl Part<'_> {
    pub(super) fn name(&self) -> Option<&str> {
        self.field.name()
    }

    pub(super) fn file_name(&self) -> Option<&str> {
        self.field.file_name()
    }

    async fn chunk(&mut self) -> Result<Option<Bytes>, ApiError> {
        self.pace.wait(self.field.chunk()).await
    }

    pub(super) async fn text(mut self) -> Result<String, ApiError> {
        let mut value = Vec::new();
        while let Some(chunk) = self.chunk().await? {
            if value.len() + chunk.len() > MAX_TEXT_BYTES {
                return Err(field_too_long());
            }
            value.extend_from_slice(&chunk);
        }
        Ok(String::from_utf8_lossy(&value).into_owned())
    }

    pub(super) async fn discard(mut self) -> Result<(), ApiError> {
        while self.chunk().await?.is_some() {}
        Ok(())
    }

    /// Writes the file's bytes to `file` as they arrive. A file over the size
    /// limit is refused at the first byte past it.
    pub(super) async fn receive(
        mut self,
        mut file: ReceivedFile,
    ) -> Result<ReceivedFile, ApiError> {
        let mut unwritten = Vec::new();
        while let Some(chunk) = self.chunk().await? {
            if file.len() + unwritten.len() + chunk.len() > MAX_FILE_SIZE {
                return Err(ApiError::bad_request(format!(
                    "File '{}' exceeds maximum size of {} MB",
                    file.name(),
                    MAX_FILE_SIZE / 1024 / 1024
                )));
            }
            unwritten.extend_from_slice(&chunk);
            if unwritten.len() >= WRITE_BYTES {
                file = file.append(std::mem::take(&mut unwritten)).await?;
            }
        }
        if !unwritten.is_empty() {
            file = file.append(unwritten).await?;
        }
        Ok(file)
    }
}
