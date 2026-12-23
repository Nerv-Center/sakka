//! Authorized media listings and URL resolution.

use crate::api::media::*;

/// `GET /api/media` — list media visible to the caller.
///
/// Auth-gated (any logged-in user). Filters out items marked `is_private`
/// in the DB that the caller is not authorised to view (via the same
/// space/uploader check used by the `/media/{path}` serving endpoint).
///
/// The default storage lists its own files. Files on the other storages come
/// from their `media` rows, up to 500 for each storage, so no other storage is
/// asked for a listing.
///
/// Items present on the default storage but absent from the DB (e.g. theme
/// scaffolding assets, files restored out-of-band) inherit their space's
/// privacy. Files scoped to a missing space are hidden. Unscoped files and
/// public-space files remain public.
///
/// Prior bug: this endpoint was on the public sub-router and returned
/// every filesystem entry to anonymous callers, leaking private filenames.
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    let mut entries = state.default_media_backend().list().await?;
    let blocked = sakka_db::media::uploads::blocked_names(&state.pool).await?;
    entries.retain(|entry| !blocked.contains(&entry.name));

    // Bulk-load every private row so the filter is one DB query, not N.
    let private_rows = sakka_db::media::list_private(&state.pool).await?;
    let private_by_name: std::collections::HashMap<String, sakka_db::media::MediaRow> =
        private_rows
            .into_iter()
            .map(|r| (r.filename.clone(), r))
            .collect();

    // Resolve scope privacy and private-file access once per distinct space,
    // including files without indexed metadata.
    let mut space_visible: std::collections::HashMap<String, (bool, bool)> =
        std::collections::HashMap::new();
    for entry in &entries {
        let Some(slug) = media::scoped_prefix(&entry.name) else {
            continue;
        };
        if space_visible.contains_key(slug) {
            continue;
        }
        let decision = match sakka_db::spaces::get(&state.pool, slug).await? {
            Some(s) if !s.visibility.is_readable_without_role() => (
                true,
                sakka_db::permissions::has_any_role_in_space(&state.pool, auth_user.id, slug)
                    .await?,
            ),
            Some(_) => (
                false,
                sakka_db::permissions::has_write_role_in_space(&state.pool, auth_user.id, slug)
                    .await?,
            ),
            // No space can authorize disclosure of this scoped file.
            None => (true, false),
        };
        space_visible.insert(slug.to_string(), decision);
    }

    let mut visible = Vec::with_capacity(entries.len());
    for mut entry in entries {
        let (scope_private, scope_allowed) = media::scoped_prefix(&entry.name)
            .and_then(|slug| space_visible.get(slug))
            .copied()
            .unwrap_or((false, false));
        if scope_private && !scope_allowed {
            continue;
        }
        let mut effective_private = scope_private;
        if let Some(row) = private_by_name.get(&entry.name) {
            let allowed = match media::scoped_prefix(&entry.name) {
                Some(_) => scope_allowed,
                None => row.uploaded_by == Some(auth_user.id),
            };
            if !allowed {
                continue;
            }
            effective_private = true;
        }
        if effective_private {
            apply_presigned_url(&mut entry, state.default_media_backend()).await;
        }
        visible.push(entry);
    }

    // A file's row says which storage holds it, so its entry replaces a copy
    // of the same name on the default storage.
    let elsewhere = on_other_storages(&state, &auth_user, &blocked).await?;
    if !elsewhere.is_empty() {
        let names: std::collections::HashSet<&str> =
            elsewhere.iter().map(|entry| entry.name.as_str()).collect();
        visible.retain(|entry| !names.contains(entry.name.as_str()));
        visible.extend(elsewhere);
        visible.sort_by(|a, b| a.name.cmp(&b.name));
    }
    Ok(Json(visible))
}

/// The most files `GET /api/media` adds from one storage besides the default:
/// the newest ones the caller may see.
const OTHER_STORAGE_LIMIT: usize = 500;

/// Rows read at a time while looking for files the caller may see.
const ROW_BATCH: i64 = 500;

/// The files the caller may see on running storages the default one does not
/// list. Local storages share one folder, so a local default lists them all.
async fn on_other_storages(
    state: &AppState,
    user: &AuthUser,
    blocked: &std::collections::HashSet<String>,
) -> Result<Vec<MediaEntry>, ApiError> {
    let is_local = |name: &String| state.local_media_backends.contains(name);
    let default_is_local = is_local(&state.default_backend);
    let others: Vec<&String> = state
        .media_backends
        .keys()
        .filter(|name| **name != state.default_backend && !(default_is_local && is_local(name)))
        .collect();
    if others.is_empty() {
        return Ok(Vec::new());
    }

    let config = crate::site_config::load(&state.project_dir).await?;
    let mut scopes = std::collections::HashMap::new();
    let mut entries = Vec::new();
    for storage in others {
        let mut found = 0;
        let mut offset = 0_i64;
        'storage: loop {
            let rows = sakka_db::media::list_filtered(
                &state.pool,
                None,
                None,
                Some(storage),
                ROW_BATCH,
                offset,
            )
            .await?;
            let batch_len = rows.len() as i64;
            for row in rows {
                let row = row.row;
                if blocked.contains(&row.filename) {
                    continue;
                }
                let Some(is_private) =
                    admin_media_visibility(state, user, &row, &mut scopes).await?
                else {
                    continue;
                };
                let url =
                    resolve_media_url(state, &config.media, storage, &row.filename, is_private)
                        .await;
                entries.push(MediaEntry {
                    url,
                    name: row.filename,
                    size: u64::try_from(row.size).unwrap_or_default(),
                });
                found += 1;
                if found == OTHER_STORAGE_LIMIT {
                    break 'storage;
                }
            }
            if batch_len < ROW_BATCH {
                break;
            }
            offset += batch_len;
        }
    }
    Ok(entries)
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct AdminMediaEntry {
    pub filename: String,
    pub content_type: String,
    pub size: i64,
    pub sha256: String,
    pub uploaded_at: i64,
    pub uploaded_by: Option<i64>,
    pub uploaded_by_name: Option<String>,
    pub url: String,
    pub backend: String,
    pub backend_kind: sakka_media::BackendKind,
    pub is_private: bool,
    pub used_in: MediaUseSummary,
}

#[derive(Serialize, schemars::JsonSchema, Default)]
pub struct MediaUseSummary {
    pub count: u32,
    pub posts: Vec<MediaUsage>,
}

/// Default page size for paginated list endpoints.
const DEFAULT_PAGE_SIZE: i64 = 100;

/// How long a pre-signed GET URL for private media on an object-store
/// backend stays valid. One hour balances usability (a page held open a
/// while still has working image URLs) against the exposure window if a
/// signed URL leaks (e.g. via a shared screenshot, proxy log, or Referer
/// header).
const PRESIGNED_URL_EXPIRY_SECS: u32 = 3600;

/// Override `entry.url` with a short-lived pre-signed URL if `backend` mints
/// one for this filename. Used by `list()`, whose entries come from the
/// backend's own `list()` call (already carrying a URL — the raw public
/// bucket URL, for S3) rather than from `backend_base_url`. Callers must
/// only invoke this after confirming the entry is authorized for the caller
/// (private-visibility filter already passed), matching `resolve_media_url`'s
/// contract. Local storage and signing failures fall back to the application's
/// gated media route; an unsigned object-store URL is never retained.
pub(super) async fn apply_presigned_url(
    entry: &mut MediaEntry,
    backend: &Arc<dyn sakka_media::MediaBackend>,
) {
    // Sign the private object's URL. If signing fails — or this is the local
    // backend, whose `presigned_url` returns `None` — fail CLOSED to the gated
    // /media path rather than leaving the raw public bucket URL that S3's list()
    // put on the entry (that URL would expose the private object). For the local
    // backend `list()` already produced exactly `/media/{name}`, so this is a
    // value-preserving no-op there.
    entry.url = backend
        .presigned_url(&entry.name, PRESIGNED_URL_EXPIRY_SECS)
        .await
        .unwrap_or_else(|| format!("/media/{}", entry.name));
}

/// Resolve the URL to return for one media row in a list response.
///
/// The local backend serves every file through the app's own gated
/// `/media/{path}` route, which re-checks visibility on every request — so
/// its rows always keep the plain backend URL, private or not. An
/// object-store backend (S3) instead serves the raw bucket object directly;
/// for a PUBLIC row that's fine (the plain public URL), but for a PRIVATE
/// row it would let anyone with the URL bypass the app's visibility check
/// entirely. So a private row on a non-local backend gets a short-lived
/// pre-signed GET URL instead — minted here, which is safe specifically
/// because every caller of this helper has already applied the private-
/// visibility filter before reaching it.
///
/// If signing fails, or the named backend isn't registered at runtime, a
/// private row fails CLOSED to the app's gated `/media` path (which 404s for a
/// non-local object and re-checks visibility) rather than degrading to the raw
/// public bucket URL, which would expose the private object.
pub(super) async fn resolve_media_url(
    state: &AppState,
    media_config: &sakka_content::config::MediaConfig,
    backend: &str,
    filename: &str,
    is_private: bool,
) -> String {
    let plain_url = format!("{}/{}", media_config.backend_base_url(backend), filename);

    if !is_private
        || media::backend_kind_for_name(media_config, backend) == media::BackendKind::Local
    {
        return plain_url;
    }

    // Private object-store row: sign the URL. If signing fails, or the backend is
    // not registered at runtime, fail CLOSED to the app's gated /media path — do
    // NOT fall back to `plain_url` (the raw public bucket URL), which would expose
    // the private object. The gated path 404s for a non-local object and
    // re-checks visibility. (Signing is pure local HMAC and does not fail in
    // practice with our fixed expiry; this guards the principle and any future
    // change such as a configurable expiry.)
    let gated = || format!("/media/{}", filename);
    match state.backend(backend) {
        Some(b) => b
            .presigned_url(filename, PRESIGNED_URL_EXPIRY_SECS)
            .await
            .unwrap_or_else(gated),
        None => gated(),
    }
}

#[derive(Deserialize)]
pub struct AdminMediaQuery {
    pub uploader: Option<i64>,
    pub space: Option<String>,
    pub backend: Option<String>,
    pub post: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Clone, Copy)]
pub(super) struct ScopeRead {
    is_private: bool,
    can_read: bool,
    can_read_private_file: bool,
}

/// Resolve a row's visibility before exposing metadata or signing its URL.
/// Cache per-space decisions so a page with many files in one space needs only
/// one space lookup and one permission lookup.
pub(super) async fn admin_media_visibility(
    state: &AppState,
    user: &AuthUser,
    row: &sakka_db::media::MediaRow,
    scopes: &mut std::collections::HashMap<String, ScopeRead>,
) -> Result<Option<bool>, ApiError> {
    let Some(slug) = media::scoped_prefix(&row.filename) else {
        return Ok((!row.is_private || row.uploaded_by == Some(user.id)).then_some(row.is_private));
    };
    let decision = if let Some(decision) = scopes.get(slug).copied() {
        decision
    } else {
        let decision = match sakka_db::spaces::get(&state.pool, slug).await? {
            None => ScopeRead {
                is_private: true,
                can_read: false,
                can_read_private_file: false,
            },
            Some(space) if !space.visibility.is_readable_without_role() => {
                let allowed =
                    sakka_db::permissions::has_any_role_in_space(&state.pool, user.id, slug)
                        .await?;
                ScopeRead {
                    is_private: true,
                    can_read: allowed,
                    can_read_private_file: allowed,
                }
            }
            Some(_) => ScopeRead {
                is_private: false,
                can_read: true,
                can_read_private_file: sakka_db::permissions::has_write_role_in_space(
                    &state.pool,
                    user.id,
                    slug,
                )
                .await?,
            },
        };
        scopes.insert(slug.to_owned(), decision);
        decision
    };
    if !decision.can_read || (row.is_private && !decision.can_read_private_file) {
        return Ok(None);
    }
    Ok(Some(decision.is_private || row.is_private))
}

/// `GET /api/admin/media[?uploader=<user_id>&limit=100&offset=0]`
///
/// Returns media metadata from the DB index, optionally filtered by uploader.
/// Unlike `GET /api/media`, which also lists files without a row, this returns
/// richer metadata including uploader, sha256, url, and uploader name.
pub async fn list_admin(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(query): Query<AdminMediaQuery>,
) -> Result<Json<Vec<AdminMediaEntry>>, ApiError> {
    let (limit, offset) = clamp_page(query.limit, query.offset, DEFAULT_PAGE_SIZE, 500);

    let config = crate::site_config::load(&state.project_dir).await?;

    let blocked = sakka_db::media::uploads::blocked_names(&state.pool).await?;
    let mut entries = Vec::with_capacity(limit as usize);
    let mut scopes = std::collections::HashMap::new();
    let mut raw_offset = 0_i64;
    let mut visible_before_page = 0_i64;
    let only = match &query.post {
        Some(post) => Some(usage_scan::names_in_post(&state, &auth_user, post).await?),
        None => None,
    };
    // Apply the requested offset to visible rows. Filtering only after SQL's
    // LIMIT/OFFSET would leave pages short and hide later authorized files.
    'listing: loop {
        let rows = sakka_db::media::list_filtered(
            &state.pool,
            query.uploader,
            query.space.as_deref(),
            query.backend.as_deref(),
            500,
            raw_offset,
        )
        .await?;
        let batch_len = rows.len();
        for row in rows {
            let r = row.row;
            let Some(effective_private) =
                admin_media_visibility(&state, &auth_user, &r, &mut scopes).await?
            else {
                continue;
            };
            if only
                .as_ref()
                .is_some_and(|names| !names.contains(&r.filename))
            {
                continue;
            }
            if visible_before_page < offset {
                visible_before_page += 1;
                continue;
            }
            // Failed uploads remain removable without issuing a direct URL to
            // bytes whose storage outcome has not been verified.
            let url = if blocked.contains(&r.filename) {
                format!("/media/{}", r.filename)
            } else {
                resolve_media_url(
                    &state,
                    &config.media,
                    &r.backend,
                    &r.filename,
                    effective_private,
                )
                .await
            };
            entries.push(AdminMediaEntry {
                url,
                backend_kind: sakka_media::backend_kind_for_name(&config.media, &r.backend),
                backend: r.backend,
                filename: r.filename,
                content_type: r.content_type,
                size: r.size,
                sha256: r.sha256,
                uploaded_at: r.uploaded_at,
                uploaded_by: r.uploaded_by,
                uploaded_by_name: if query.uploader.is_some() {
                    None
                } else {
                    row.uploaded_by_name
                },
                is_private: effective_private,
                used_in: MediaUseSummary::default(),
            });
            if entries.len() == limit as usize {
                break 'listing;
            }
        }
        if batch_len < 500 {
            break;
        }
        raw_offset = raw_offset.saturating_add(batch_len as i64);
    }

    if !entries.is_empty() {
        let names: Vec<_> = entries.iter().map(|entry| entry.filename.clone()).collect();
        let mut uses = usage_scan::usage_by_name(&state, &auth_user, &names).await?;
        for entry in &mut entries {
            let posts = uses.remove(&entry.filename).unwrap_or_default();
            entry.used_in = MediaUseSummary {
                count: posts.len() as u32,
                posts: posts.into_iter().take(2).collect(),
            };
        }
    }
    Ok(Json(entries))
}

/// A single media file scoped to one space, as returned to contributors.
///
/// Deliberately slimmer than [`AdminMediaEntry`]: it omits uploader identity,
/// sha256, timestamps, and backend internals. Those are admin-console details;
/// a space contributor only needs to reference the file (filename + URL) and
/// see its size, type, and privacy flag.
#[derive(Serialize, schemars::JsonSchema)]
pub struct SpaceMediaEntry {
    pub filename: String,
    pub url: String,
    pub size: i64,
    pub content_type: String,
    pub is_private: bool,
}

/// Optional filename lookup for the per-space media listing.
#[derive(Deserialize, Default)]
pub struct SpaceMediaQuery {
    /// Exact stored filenames separated by LF.
    pub names: Option<String>,
}

const MAX_NAMED_FILES: usize = 100;

/// `GET /api/spaces/{space}/media` — per-space media, readable-scoped.
///
/// Without a query, returns up to 500 readable files. With `names`, returns the
/// readable matches for one to 100 distinct nonempty filenames, in the same order.
///
/// The contributor-facing counterpart to the admin-only
/// `GET /api/admin/media?space=`. Returns the media files belonging to one
/// space to any caller who can READ that space: a public/unlisted space is
/// open to any authenticated caller; a private space requires a per-space role.
///
/// `require_space_read` returns 404 (not 403) for an unreadable private space,
/// so a non-member cannot even confirm the space exists. Scoped media is stored
/// under the `"{space}/..."` filename prefix, mirroring how `list_admin`'s
/// `space=` filter narrows the index.
///
/// `is_private` rows are filtered with the same per-space decision as the
/// sibling `list` (GET /media) and the byte-serving gate
/// (`can_view_private_media`): a private space's rows go to any member; a
/// public/unlisted space's private rows go to write-role holders only. Without
/// this, the metadata (filename/url/size/type) of files whose bytes the
/// serving gate refuses would leak to any authenticated caller.
pub async fn list_for_space(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
    Query(query): Query<SpaceMediaQuery>,
) -> Result<Json<Vec<SpaceMediaEntry>>, ApiError> {
    let config = crate::site_config::load(&state.project_dir).await?;

    // One decision covers every row: all listed rows share this space.
    let scoped_space = sakka_db::spaces::get(&state.pool, &space)
        .await?
        .ok_or_else(|| ApiError::not_found("space not found"))?;
    let scope_private = !scoped_space.visibility.is_readable_without_role();
    let can_see_private = if scope_private {
        sakka_db::permissions::has_any_role_in_space(&state.pool, auth_user.id, &space).await?
    } else {
        sakka_db::permissions::has_write_role_in_space(&state.pool, auth_user.id, &space).await?
    };
    if scope_private && !can_see_private {
        return Err(ApiError::not_found("space not found"));
    }

    let filtered = if let Some(text) = query.names.as_deref() {
        let mut names = std::collections::HashSet::new();
        for name in text.split('\n').filter(|name| !name.is_empty()) {
            names.insert(name);
            if names.len() > MAX_NAMED_FILES {
                return Err(ApiError::bad_request(format!(
                    "Look up at most {MAX_NAMED_FILES} files at a time"
                )));
            }
        }
        if names.is_empty() {
            return Err(ApiError::bad_request("Name at least one file"));
        }

        // NUL cannot occur in a stored filename or be bound as PostgreSQL text.
        let names = names
            .into_iter()
            .filter(|name| !name.contains('\0'))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        sakka_db::media::list_named_in_space(&state.pool, &space, can_see_private, &names).await?
    } else {
        sakka_db::media::list_in_space(&state.pool, &space, can_see_private, 500).await?
    };

    let mut entries = Vec::with_capacity(filtered.len());
    for r in filtered {
        let effective_private = r.is_private || scope_private;
        let url = resolve_media_url(
            &state,
            &config.media,
            &r.backend,
            &r.filename,
            effective_private,
        )
        .await;
        entries.push(SpaceMediaEntry {
            url,
            filename: r.filename,
            size: r.size,
            content_type: r.content_type,
            is_private: effective_private,
        });
    }

    Ok(Json(entries))
}
