//! Validated media uploads and follow-up conversion scheduling.
//! A file is received at the client's pace first. Only then does the request
//! take a processing slot and a storage lock, for that file alone.

use crate::api::media::destination::lease::DestinationLease;
use crate::api::media::*;
use crate::serve::stopped;
use std::time::Duration;
use tokio::sync::OwnedSemaphorePermit;

pub(crate) mod limits;
#[cfg(test)]
mod limits_tests;
#[cfg(test)]
mod limits_upload_tests;
mod store;

mod cpu;
mod followup;
mod placement;
mod receive;

mod names;
#[cfg(test)]
mod names_tests;
#[cfg(test)]
mod security_tests;

pub(crate) use receive::remove_leftovers as remove_unfinished_uploads;

use placement::{Destinations, Placement};
use receive::{Form, ReceivedFile, shutting_down};

/// How long checking one received file may take, and each lookup before it.
/// Storing it has no limit here, because a write given up here would still go
/// on. S3 storage ends a write itself, after a time that grows with the file.
const FILE_WORK_LIMIT: Duration = Duration::from_secs(30);

/// What a received file turned out to be.
enum Checked {
    /// The same file is stored already.
    Known(MediaEntry),
    New(Box<NewFile>),
}

struct NewFile {
    row: sakka_db::media::MediaRow,
    data: axum::body::Bytes,
    admission: UploadAdmission,
    limits: sakka_db::media::upload_limits::UploadLimits,
}

struct UploadAdmission {
    destination: DestinationLease,
    permit: OwnedSemaphorePermit,
}

async fn within_work_limit<T>(
    work: impl Future<Output = Result<T, ApiError>>,
) -> Result<T, ApiError> {
    tokio::time::timeout(FILE_WORK_LIMIT, work)
        .await
        .unwrap_or_else(|_| {
            Err(ApiError::gateway_timeout(
                "Checking the file took too long. Try again.",
            ))
        })
}

pub async fn upload(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: axum::http::HeaderMap,
    request: axum::extract::Request,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    let presenting_hash = crate::api::presented_credential_hash(&headers, state.is_https);
    // An unscoped upload is published from the shared media root. A signed-in
    // account with no editorial grant must not be able to plant public files.
    // Scoped uploads are checked again against their specific space below.
    within_work_limit(crate::api::require_any_space_writer(
        &state.pool,
        &auth_user,
    ))
    .await?;
    // Taken before the parser reads any of the body, and held to the end.
    let _slot = state
        .upload_slots
        .try_acquire(auth_user.id)
        .ok_or_else(|| ApiError::service_unavailable("Media uploads are busy; retry the upload"))?;
    let mut form = Form::open(request, state.stopping.subscribe()).await?;
    let uploader = Uploader {
        state,
        user: auth_user,
        presenting_hash,
    };
    let mut uploaded = Vec::new();
    let mut destinations = Destinations::default();

    while let Some(part) = form.next_part().await? {
        // Check for the optional "space" text field
        if part.name() == Some("space") {
            let value = part.text().await?;
            if !value.is_empty() {
                // Validate the space slug
                if !value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                    || value.starts_with('_')
                    || value.contains("..")
                {
                    return Err(ApiError::bad_request(format!(
                        "Invalid space slug: '{}'",
                        value
                    )));
                }
                destinations.space = Some(value);
            }
            continue;
        }

        // Check for the optional "backend" text field
        if part.name() == Some("backend") {
            let value = part.text().await?;
            if !value.is_empty() {
                if uploader.state.backend(&value).is_none() {
                    return Err(within_work_limit(uploader.refuse_unloaded_backend(&value))
                        .await
                        .unwrap_or_else(|error| error));
                }
                destinations.backend = Some(value);
            }
            continue;
        }

        if part.name() == Some("expected_default") && part.file_name().is_none() {
            if !uploaded.is_empty() || destinations.expected_default.is_some() {
                return Err(ApiError::bad_request(
                    "Send expected_default once, before the files",
                ));
            }
            destinations.expected_default = Some(part.text().await?);
            continue;
        }

        let raw_name = match part.file_name() {
            Some(name) => name.to_string(),
            None => {
                part.discard().await?;
                continue;
            }
        };

        let file_name = sanitize_filename(&raw_name)?;

        require_allowed_extension(&file_name)?;
        super::validation::require_storable_name(&file_name)?;

        // Refuse a file that has nowhere to go before receiving it. The same
        // checks run again once the file is here, under the locks.
        let file = within_work_limit(uploader.prepare(&mut destinations, &file_name)).await?;
        let file = part.receive(file).await?;
        let permit = uploader.processing_slot().await?;
        let checked = within_work_limit(uploader.check(&mut destinations, file, permit)).await?;
        uploaded.push(match checked {
            Checked::Known(entry) => entry,
            Checked::New(file) => {
                store::store_upload(
                    uploader.state.clone(),
                    *file,
                    &uploader.user,
                    uploader.presenting_hash.clone(),
                )
                .await?
            }
        });
    }

    Ok(Json(uploaded))
}

/// The account of one upload request and what its files are stored with.
struct Uploader {
    state: Arc<AppState>,
    user: AuthUser,
    presenting_hash: Option<String>,
}

impl Uploader {
    /// The refusal for a storage this server has no client for. A saved
    /// definition without one is unavailable, any other name unknown.
    async fn refuse_unloaded_backend(&self, name: &str) -> Result<ApiError, ApiError> {
        let state = &self.state;
        let _guard = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
        let config = crate::site_config::load(&state.project_dir).await?;
        Ok(refuse_explicit_backend(state, &config.media, name))
    }

    async fn free_space_floor(&self) -> Result<u64, ApiError> {
        limits::load_floor(&self.state.pool)
            .await
            .map_err(limits::upload_limits_error)
    }

    /// Refuses a caller whose session ended or whose account was disabled while
    /// the file arrived. Storing a new file checks the same when it reserves
    /// the name.
    async fn require_credential(&self) -> Result<(), ApiError> {
        if self.user.id == 0 {
            return Ok(());
        }
        if let Some(hash) = &self.presenting_hash
            && sakka_db::users::credential_active(&self.state.pool, self.user.id, hash).await?
        {
            return Ok(());
        }
        Err(ApiError::from_auth(
            crate::api::auth_core::AuthError::InvalidCredentials,
        ))
    }

    fn backend(&self, name: &str) -> Result<&Arc<dyn sakka_media::MediaBackend>, ApiError> {
        self.state
            .backend(name)
            .ok_or_else(|| ApiError::internal(format!("Backend '{name}' not found")))
    }

    /// Checks where the file would go and creates the temporary file for it.
    /// The media folder can be on another disk than the temporary file, and a
    /// file that disk has no room for need not be received.
    async fn prepare(
        &self,
        destinations: &mut Destinations,
        file_name: &str,
    ) -> Result<ReceivedFile, ApiError> {
        let placement = destinations
            .place(&self.state, &self.user, file_name)
            .await?;
        drop(placement.gate);
        let floor = self.free_space_floor().await?;
        let backend = self.backend(&placement.backend)?;
        limits::check_floor(backend.as_ref(), file_name, 0, floor, "upload").await?;
        ReceivedFile::create(&self.state.project_dir, file_name, floor).await
    }

    /// Waits for a processing slot. The file is here already, so only a server
    /// shutdown, the route's total limit and, for the last file of a request, a
    /// client that leaves end the wait.
    async fn processing_slot(&self) -> Result<OwnedSemaphorePermit, ApiError> {
        let slot = self.state.conversion_semaphore.clone().acquire_owned();
        tokio::select! {
            biased;
            permit = slot => Ok(permit?),
            () = stopped(self.state.stopping.subscribe()) => Err(shutting_down()),
        }
    }

    /// Loads and checks a received file and locks the storage it goes to.
    async fn check(
        &self,
        destinations: &mut Destinations,
        file: ReceivedFile,
        permit: OwnedSemaphorePermit,
    ) -> Result<Checked, ApiError> {
        let state = &self.state;
        let file_name = file.name().to_owned();
        let (data, permit) = cpu::run(permit, move || file.into_bytes()).await?;
        let data = data?;

        let Placement {
            scoped_name,
            is_private,
            backend: target_backend,
            config,
            gate,
        } = destinations.place(state, &self.user, &file_name).await?;
        let destination = DestinationLease::shared(gate.project(), &target_backend).await?;
        drop(gate);

        // Derive the Content-Type from the (extension-allow-listed, magic-checked
        // below) filename rather than the client-supplied multipart field. The
        // local serve path already ignores the stored value and uses the
        // extension, but the S3 backend re-emits whatever is stored — so a
        // client-chosen type (e.g. text/html on a %PDF-prefixed file) would be
        // served back verbatim on an S3 origin. Trust the extension, not the client.
        let content_type = mime_guess::from_path(&file_name)
            .first_or_octet_stream()
            .to_string();

        let (data, sha256, permit) = cpu::prepare(
            permit,
            data,
            file_name.clone(),
            state.svg_validator.clone(),
            state.raster_uploads.clone(),
        )
        .await?;

        let media_backend = self.backend(&target_backend)?;

        let folder = scoped_name
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder);
        if let Some(existing) = sakka_db::media::uploads::find_by_checksum(
            &state.pool,
            &sha256,
            folder,
            is_private,
            &target_backend,
        )
        .await?
        {
            self.require_credential().await?;
            let url = format!(
                "{}/{}",
                config.media.backend_base_url(&existing.backend),
                existing.filename
            );
            return Ok(Checked::Known(MediaEntry {
                name: existing.filename,
                size: existing.size as u64,
                url,
            }));
        }
        let limits = limits::load_limits(&state.pool)
            .await
            .map_err(limits::upload_limits_error)?;
        limits::check_floor(
            media_backend.as_ref(),
            &file_name,
            data.len() as u64,
            self.free_space_floor().await?,
            "upload",
        )
        .await?;
        // Record in the media DB so ownership and metadata are queryable.
        // Keep the row around: it is the mint authority's source of truth for the
        // job's backend, so the encode-job enqueues pass it to `submit`.
        let row = sakka_db::media::MediaRow {
            filename: scoped_name,
            content_type,
            size: data.len() as i64,
            sha256,
            uploaded_at: sakka_content::dates::now_seconds(),
            uploaded_by: (self.user.id != 0).then_some(self.user.id),
            backend: target_backend.clone(),
            is_private,
            probe_json: None,
        };
        Ok(Checked::New(Box::new(NewFile {
            row,
            data,
            admission: UploadAdmission {
                permit,
                destination,
            },
            limits,
        })))
    }
}

fn refuse_explicit_backend(
    state: &AppState,
    config: &sakka_content::config::MediaConfig,
    name: &str,
) -> ApiError {
    if state.backend(name).is_some() || config.resolved_backends().contains_key(name) {
        ApiError::conflict(format!(
            "Upload backend '{name}' is unavailable. Select another backend."
        ))
    } else {
        ApiError::bad_request(format!("Unknown backend: '{name}'"))
    }
}

/// Whether this server may run its own video tools on an upload.
///
/// Where they can be confined, the configured sandbox mode decides when the
/// tool starts. Elsewhere the server's environment has to opt in: older sites
/// saved "off" even when the operator never chose a policy.
fn local_video_tools_allowed(
    can_confine: bool,
    mode: baitai_media::confine::SandboxMode,
    opt_in: Option<&std::ffi::OsStr>,
) -> bool {
    use baitai_media::confine::SandboxMode;

    can_confine
        || (matches!(mode, SandboxMode::Off | SandboxMode::BestEffort)
            && opt_in == Some(std::ffi::OsStr::new("1")))
}

/// Whether the operator of this server lets it run its own video tools.
fn local_video_tools_allowed_here() -> bool {
    local_video_tools_allowed(
        cfg!(target_os = "linux"),
        baitai_media::confine::sandbox_mode(),
        std::env::var_os("SAKKA_ALLOW_UNCONFINED_VIDEO_TOOLS").as_deref(),
    )
}

/// What the server logs when it starts without its own video tools. Read it
/// after the sandbox mode is set.
pub(crate) fn video_previews_off_message() -> Option<&'static str> {
    (!local_video_tools_allowed_here())
        .then(|| video_previews_off_text(baitai_media::confine::sandbox_mode()))
}

/// The variable has no effect in "enforced" mode, so that text leaves it out.
fn video_previews_off_text(mode: baitai_media::confine::SandboxMode) -> &'static str {
    use baitai_media::confine::SandboxMode;

    match mode {
        SandboxMode::Enforced => {
            "Video previews are off: ffmpeg cannot be confined on this system."
        }
        SandboxMode::Off | SandboxMode::BestEffort => {
            "Video previews are off: ffmpeg cannot be confined on this system. \
             To run it without protection, set SAKKA_ALLOW_UNCONFINED_VIDEO_TOOLS=1 and restart."
        }
    }
}

/// Queues the encodes a worker makes of a stored file and answers with the
/// follow-up work this server does itself.
async fn queue_encodes(
    state: &Arc<AppState>,
    user_id: i64,
    presented: Option<&str>,
    media_row: &sakka_db::media::MediaRow,
) -> followup::Options {
    let name = &media_row.filename;
    // Follow-up encodes act under the uploader's authority, rechecked when
    // they are queued and whenever they act. The global token has no
    // account, so its uploads queue as system work.
    let authority = match user_id {
        0 => sakka_db::baitai_jobs::JobAuthority::System,
        id => sakka_db::baitai_jobs::JobAuthority::Uploader(id),
    };

    let mut followup = followup::Options::default();
    // WebP runs locally in admitted blocking work. AVIF/JXL go to the
    // standalone baitai worker via the job queue — the main process
    // never spends CPU on them. No worker connected → those jobs simply wait.
    if baitai_media::is_image_convertible(name) {
        let full_config = load_convert_config(&state.pool).await;

        if full_config.webp_enabled {
            followup.webp = Some(baitai_media::ConvertConfig {
                avif_enabled: false,
                jxl_enabled: false,
                ..full_config.clone()
            });
        }

        for (kind, quality) in jobs_to_enqueue(&full_config) {
            let Some(jk) = baitai_types::JobKind::parse(kind) else {
                continue;
            };
            queue_followup(state, media_row, authority, presented, jk, quality, None).await;
        }
    }

    if baitai_media::is_video_convertible(name) {
        if local_video_tools_allowed_here() {
            let config = load_convert_config(&state.pool).await;
            followup.thumbnail = config.generate_video_thumbnails;
            followup.probe = true;
        }

        queue_video_encode(state, media_row, authority, presented).await;
    }
    followup
}

/// Queue the automatic encode of a stored video when any transcoding flag is
/// on. The params are snapshotted here so the worker has a stable spec even if
/// settings change mid-flight.
pub(super) async fn queue_video_encode(
    state: &Arc<AppState>,
    media_row: &sakka_db::media::MediaRow,
    authority: sakka_db::baitai_jobs::JobAuthority,
    presented: Option<&str>,
) {
    let v = load_video_params(&state.pool).await;
    if v.normalize || v.optimize || v.av1 {
        let params = serde_json::to_string(&v).ok();
        queue_followup(
            state,
            media_row,
            authority,
            presented,
            baitai_types::JobKind::Video,
            0,
            params.as_deref(),
        )
        .await;
    }
}

/// Queue one follow-up encode of an upload or a move. That already succeeded
/// and the original always serves, so a refused encode is logged, not returned.
async fn queue_followup(
    state: &Arc<AppState>,
    media_row: &sakka_db::media::MediaRow,
    authority: sakka_db::baitai_jobs::JobAuthority,
    presented: Option<&str>,
    kind: baitai_types::JobKind,
    quality: i64,
    params_json: Option<&str>,
) {
    use sakka_db::baitai_jobs::Admit;
    let request = crate::api::baitai_submit::JobRequest {
        authority,
        presented,
        kind,
        quality,
        params_json,
        retry_of: None,
    };
    let name = &media_row.filename;
    match crate::api::baitai_submit::submit(state, media_row, request).await {
        Ok(Admit::Admitted(job_id)) => {
            crate::api::baitai_admin_handler::emit(state, job_id, "pending", 0);
        }
        Ok(Admit::OverQuota) => eprintln!(
            "baitai: skipping {} encode job for '{name}': uploader at pending-job quota ({})",
            kind.as_str(),
            sakka_db::baitai_jobs::UPLOADER_IN_FLIGHT_LIMIT
        ),
        Ok(refused) => eprintln!(
            "baitai: {} encode job for '{name}' refused: {refused:?}",
            kind.as_str()
        ),
        Err(e) => eprintln!("enqueue {} job for '{name}' failed: {e}", kind.as_str()),
    }
}
