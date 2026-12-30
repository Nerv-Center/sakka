//! `POST /api/admin/media/download-zip`: a ZIP of up to [`MAX_FILES`] media
//! files, sent to the client while it is written.
//!
//! The archive is written on the blocking pool, one file at a time, into
//! chunks of [`CHUNK_BYTES`]. At most [`CHUNKS_WAITING`] chunks wait for a slow
//! client before the writer waits too, so the server holds one file and a few
//! chunks however large the archive is.
//!
//! The request is checked and the first file read before the response starts,
//! so those failures get a status. A slow client can keep an archive open for
//! a long time, so the account and its access are checked again before each
//! later file. A file that cannot be read by then, or that the account may no
//! longer read, ends the response with an error instead of the rest of the
//! archive.

use std::collections::HashSet;
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context;
use axum::Extension;
use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use sakka_media::MediaBackend;
use serde::Deserialize;
use tokio::sync::mpsc;

use super::operations::{presenting_hash, require_current_admin};
use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::serve::AppState;

/// How many files one archive may hold.
const MAX_FILES: usize = 100;
/// How much archive data goes into one chunk of the response.
const CHUNK_BYTES: usize = 64 * 1024;
/// How many chunks may wait for the client.
const CHUNKS_WAITING: usize = 4;

#[derive(Deserialize)]
pub struct BulkDownloadRequest {
    pub filenames: Vec<String>,
}

type Chunk = Result<Bytes, std::io::Error>;

/// One file of the archive and where to read it.
struct ArchiveFile {
    filename: String,
    /// Its name in the archive: the last segment of `filename`.
    name: String,
    size: Option<u64>,
    backend: Arc<dyn MediaBackend>,
}

/// The account that asked for the archive and the credential it presented.
struct Requester {
    state: Arc<AppState>,
    user: AuthUser,
    presenting_hash: Option<String>,
}

impl Requester {
    /// Refuse `filename` when the credential was revoked, the account is no
    /// longer a site admin, or it may no longer read the file.
    async fn require_read(&self, filename: &str) -> Result<(), ApiError> {
        require_current_admin(&self.state, &self.user, self.presenting_hash.as_deref()).await?;
        let row = sakka_db::media::find(&self.state.pool, filename).await?;
        crate::api::access::require_media_filename_read(
            &self.state,
            &self.user,
            filename,
            row.as_ref(),
        )
        .await
    }

    async fn read(&self, file: &ArchiveFile) -> anyhow::Result<Vec<u8>> {
        self.require_read(&file.filename)
            .await
            .map_err(|refusal| anyhow::anyhow!("{}", refusal.1))?;
        file.backend.get_sized(&file.filename, file.size).await
    }
}

/// `POST /api/admin/media/download-zip`
///
/// Requires admin role. The names in the archive are the files' last path
/// segments, so two files with the same last segment are refused.
pub async fn download_zip(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<BulkDownloadRequest>,
) -> Result<Response, ApiError> {
    if body.filenames.is_empty() {
        return Err(ApiError::bad_request("No filenames provided".to_string()));
    }
    if body.filenames.len() > MAX_FILES {
        return Err(ApiError::bad_request(format!(
            "Cannot download more than {MAX_FILES} files at once"
        )));
    }

    // Resolve every file's backend in one query instead of a `find` per file.
    let rows = sakka_db::media::find_many(&state.pool, &body.filenames).await?;

    // A ZIP must not become an alternate read path around /media. Check the
    // whole request before fetching any bytes, including legacy scoped files.
    for filename in &body.filenames {
        crate::api::access::require_media_filename_read(
            &state,
            &auth_user,
            filename,
            rows.get(filename),
        )
        .await?;
    }

    let mut names = HashSet::new();
    let mut files = Vec::with_capacity(body.filenames.len());
    for filename in body.filenames {
        let name = filename.rsplit('/').next().unwrap_or(&filename).to_owned();
        if !names.insert(name.clone()) {
            return Err(ApiError::bad_request(format!(
                "More than one file is named '{name}'"
            )));
        }
        let row = rows.get(&filename);
        let size = row.map(|row| row.size as u64);
        let backend_name = row
            .map(|row| row.backend.clone())
            .unwrap_or_else(|| state.default_backend.clone());
        let backend = state
            .backend(&backend_name)
            .ok_or_else(|| ApiError::internal(format!("Backend '{backend_name}' not found")))?
            .clone();
        files.push(ArchiveFile {
            filename,
            name,
            size,
            backend,
        });
    }

    let first = &files[0];
    let first = first
        .backend
        .get_sized(&first.filename, first.size)
        .await
        .map_err(|e| ApiError::bad_request(format!("Failed to read '{}': {e}", first.filename)))?;

    let requester = Requester {
        presenting_hash: presenting_hash(&state, &auth_user, &headers)?,
        state,
        user: auth_user,
    };
    let (chunks, receiver) = mpsc::channel(CHUNKS_WAITING);
    let runtime = tokio::runtime::Handle::current();
    // The task ends on its own: when the archive is written, or when the
    // client stops reading and its next chunk cannot be sent.
    drop(tokio::task::spawn_blocking(move || {
        write_archive(&runtime, &requester, files, first, chunks);
    }));

    Ok((
        [
            (header::CONTENT_TYPE, "application/zip"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"media.zip\"",
            ),
        ],
        Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(receiver)),
    )
        .into_response())
}

/// Write `files` into one archive sent as chunks to `chunks`; `first` holds
/// the first file's bytes. A failure is sent as the last chunk.
fn write_archive(
    runtime: &tokio::runtime::Handle,
    requester: &Requester,
    files: Vec<ArchiveFile>,
    first: Vec<u8>,
    chunks: mpsc::Sender<Chunk>,
) {
    let stopped = Arc::new(AtomicBool::new(false));
    let mut zip = zip::ZipWriter::new_stream(ChunkWriter {
        chunks: chunks.clone(),
        pending: Vec::with_capacity(CHUNK_BYTES),
        stopped: stopped.clone(),
    });
    if let Err(error) = write_files(runtime, requester, &mut zip, &files, first) {
        // A ZIP writer that is dropped finishes the archive. Stop the chunks
        // before it drops, so the client cannot take an archive that lacks
        // files for a whole one.
        stop(&stopped, &chunks, &error);
        drop(zip);
        return;
    }
    let finished = zip
        .finish()
        .context("finishing the archive")
        .and_then(|writer| writer.into_inner().flush().context("sending the archive"));
    if let Err(error) = finished {
        stop(&stopped, &chunks, &error);
    }
}

/// Send nothing more of the archive, and end the response with `error`.
fn stop(stopped: &AtomicBool, chunks: &mpsc::Sender<Chunk>, error: &anyhow::Error) {
    stopped.store(true, Ordering::Release);
    tracing::warn!("media archive ended early: {error:#}");
    // Fails only when the client stopped reading, which ended the response.
    let _ = chunks.blocking_send(Err(std::io::Error::other(error.to_string())));
}

fn write_files<W: Write>(
    runtime: &tokio::runtime::Handle,
    requester: &Requester,
    zip: &mut zip::ZipWriter<zip::write::StreamWriter<W>>,
    files: &[ArchiveFile],
    first: Vec<u8>,
) -> anyhow::Result<()> {
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut next = Some(first);
    for file in files {
        let data = match next.take() {
            Some(data) => data,
            None => runtime
                .block_on(requester.read(file))
                .with_context(|| format!("reading '{}'", file.filename))?,
        };
        zip.start_file(file.name.as_str(), options)
            .with_context(|| format!("adding '{}'", file.name))?;
        zip.write_all(&data)
            .with_context(|| format!("writing '{}'", file.name))?;
    }
    Ok(())
}

/// Archive bytes gathered into chunks of [`CHUNK_BYTES`] for the response.
/// Sending a chunk waits while [`CHUNKS_WAITING`] chunks wait for the client,
/// so the writer runs on the blocking pool.
struct ChunkWriter {
    chunks: mpsc::Sender<Chunk>,
    pending: Vec<u8>,
    /// Set once the archive failed: what is written after that is dropped,
    /// not sent, so the ZIP writer can finish without an error.
    stopped: Arc<AtomicBool>,
}

impl ChunkWriter {
    fn send_pending(&mut self) -> std::io::Result<()> {
        if self.stopped.load(Ordering::Acquire) {
            self.pending.clear();
            return Ok(());
        }
        if self.pending.is_empty() {
            return Ok(());
        }
        let chunk = std::mem::replace(&mut self.pending, Vec::with_capacity(CHUNK_BYTES));
        self.chunks
            .blocking_send(Ok(Bytes::from(chunk)))
            .map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "the client stopped reading the archive",
                )
            })
    }
}

impl Write for ChunkWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.stopped.load(Ordering::Acquire) {
            return Ok(bytes.len());
        }
        let taken = bytes.len().min(CHUNK_BYTES - self.pending.len());
        self.pending.extend_from_slice(&bytes[..taken]);
        if self.pending.len() == CHUNK_BYTES {
            self.send_pending()?;
        }
        Ok(taken)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.send_pending()
    }
}

#[cfg(test)]
mod tests;
