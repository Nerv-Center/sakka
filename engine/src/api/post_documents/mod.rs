//! Private immutable blog authoring; saves never export source or publish implicitly.
use crate::{api::auth::AuthUser, serve::AppState};
use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};
use sakka_db::grant_authority::GrantActor;
use sakka_db::post_documents::{self as store, DocumentReader, PostDocumentState};
use std::sync::Arc;
mod contracts;
mod draft_actions;
pub(crate) use draft_actions::{discard_draft, unpublish_post};
mod versions;
pub(crate) use versions::{
    draft_slot_source, list_versions, live_comparison, published_version_source,
};
pub(crate) mod errors;
pub(crate) use contracts::DocumentPreview;
use contracts::*;
use errors::AuthoringError;
fn reader(user: &AuthUser) -> DocumentReader {
    DocumentReader::new(user.id)
}
/// What a request presented for a write. Holds the credential hash, so it has no `Debug`.
pub(crate) enum PresentedCredential {
    GlobalToken,
    Personal { user_id: i64, hash: String },
}
impl PresentedCredential {
    pub(crate) fn actor(&self) -> GrantActor<'_> {
        match self {
            Self::GlobalToken => GrantActor::GlobalToken,
            Self::Personal { user_id, hash } => GrantActor::Personal {
                user_id: *user_id,
                presenting_hash: hash,
            },
        }
    }
}
/// Writes recheck the credential this request presented inside their transaction,
/// so a request held past a revocation cannot commit. User 0 is the global token or
/// the development fallback: it has no credential of its own to recheck and holds
/// no space grant.
pub(crate) fn writer(
    state: &AppState,
    user: &AuthUser,
    headers: &HeaderMap,
) -> Result<PresentedCredential, AuthoringError> {
    if user.id == 0 {
        return Ok(PresentedCredential::GlobalToken);
    }
    crate::api::presented_credential_hash(headers, state.is_https)
        .map(|hash| PresentedCredential::Personal {
            user_id: user.id,
            hash,
        })
        .ok_or_else(AuthoringError::credential_revoked)
}
/// Authoring responses must not be retained in shared or browser HTTP caches.
pub(crate) struct PrivateJson<T>(pub T);
impl<T: serde::Serialize> IntoResponse for PrivateJson<T> {
    fn into_response(self) -> Response {
        let mut response = Json(self.0).into_response();
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }
}
pub(crate) async fn create(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(space): Path<String>,
    headers: HeaderMap,
    Json(body): Json<CreateRequest>,
) -> Result<PrivateJson<PostDocumentState>, AuthoringError> {
    let title_slug = title_slug(&body.document.metadata.title).ok();
    let explicit = matches!(body.kind, SaveKindJson::Explicit);
    let credential = writer(&state, &user, &headers)?;
    require_new_cover(&state, &user, &space, None, &body.document).await?;
    // The save and its contributor row run in a task the request does not
    // own, so a dropped request cannot leave the editor out of the post's
    // contributors.
    crate::api::mutation::run_owned(async move {
        let document = store::create_document_audited(
            &state.pool,
            credential.actor(),
            store::CreateDocumentRequest {
                mode: store::SaveMode {
                    kind: body.kind.into(),
                    edit_session: body.edit_session,
                    schedule_version: None,
                },
                space,
                request_id: body.request_id,
                draft_session_id: body.draft_session_id,
                category: body.category,
                slug: body.slug.filter(|slug| !slug.is_empty()),
                title_slug,
                document: body.document,
            },
            Some(sakka_db::audit::PostEntry {
                action: sakka_db::audit::actions::POST_CREATE,
                detail: None,
            }),
        )
        .await?;
        if explicit {
            record_saved_contributor(&state, &user, &document).await;
        }
        Ok::<_, AuthoringError>(PrivateJson(document))
    })
    .await
}
/// Refuse a cover the post does not carry yet, unless it names a media file the
/// writer may use there. The site writes the name into `src` and into a CSS
/// `url()`. The cover the post already carries passes, so the post can still be
/// saved after its file is gone.
async fn require_new_cover(
    state: &Arc<AppState>,
    user: &AuthUser,
    space: &str,
    current: Option<&str>,
    document: &sakka_content::content::source_envelope::DocumentDraft,
) -> Result<(), AuthoringError> {
    let cover = document.metadata.cover.as_deref();
    crate::api::access::require_cover_allowed(
        state,
        user,
        space,
        None,
        cover.filter(|cover| Some(*cover) != current),
    )
    .await?;
    Ok(())
}
/// Record `user` as a contributor of the post an explicit save wrote.
async fn record_saved_contributor(state: &AppState, user: &AuthUser, document: &PostDocumentState) {
    let location = &document.location;
    crate::api::posts::record_contributor(
        state,
        user,
        &location.space,
        &location.category,
        &location.slug,
    )
    .await;
}
/// The slug a first save without one gets, transliterated and cut the same
/// way as the legacy create path so titles in any script and of any length
/// produce an address. A slug that is the name of a device is not free, so the
/// save adds a number to it as it does to one another post holds.
fn title_slug(title: &str) -> Result<String, AuthoringError> {
    let slug = sakka_content::identifier::slug_from_name(title);
    if slug.is_empty() {
        return Err(AuthoringError::invalid(
            "This title cannot be used as an address. Enter a slug in Settings.",
        ));
    }
    Ok(slug)
}
pub(crate) async fn get(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
) -> Result<PrivateJson<PostDocumentState>, AuthoringError> {
    Ok(PrivateJson(
        store::get_document(&state.pool, &reader(&user), &post).await?,
    ))
}
pub(crate) async fn save(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    headers: HeaderMap,
    Json(body): Json<SaveRequest>,
) -> Result<PrivateJson<PostDocumentState>, AuthoringError> {
    let title_slug = title_slug(&body.document.metadata.title).ok();
    let explicit = matches!(body.kind, SaveKindJson::Explicit);
    let credential = writer(&state, &user, &headers)?;
    if body.document.metadata.cover.is_some() {
        let stored = store::get_document(&state.pool, &reader(&user), &post).await?;
        require_new_cover(
            &state,
            &user,
            &stored.location.space,
            stored.document.metadata.cover.as_deref(),
            &body.document,
        )
        .await?;
    }
    // Owned for the same reason as `create`.
    crate::api::mutation::run_owned(async move {
        let document = store::save_document_once_audited(
            &state.pool,
            credential.actor(),
            &post,
            &body.expected_revision,
            &body.request_id,
            body.document,
            store::SaveMode {
                kind: body.kind.into(),
                edit_session: body.edit_session,
                schedule_version: body.expected_schedule_version,
            },
            title_slug,
            explicit.then_some(sakka_db::audit::PostEntry {
                action: sakka_db::audit::actions::POST_UPDATE,
                detail: None,
            }),
            None,
        )
        .await?;
        if explicit {
            record_saved_contributor(&state, &user, &document).await;
        }
        Ok::<_, AuthoringError>(PrivateJson(document))
    })
    .await
}
pub(crate) async fn list(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(space): Path<String>,
    Query(query): Query<PageQuery>,
) -> Result<PrivateJson<Vec<store::PostDocumentSummary>>, AuthoringError> {
    Ok(PrivateJson(
        store::list_documents(
            &state.pool,
            &reader(&user),
            &space,
            query.after.as_deref(),
            query.limit.unwrap_or(50),
        )
        .await?,
    ))
}
pub(crate) async fn history(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    Query(query): Query<HistoryQuery>,
) -> Result<PrivateJson<Vec<store::RevisionSummary>>, AuthoringError> {
    if query.after.is_some() && query.before.is_some() {
        return Err(AuthoringError::invalid("Choose one history cursor"));
    }
    let rows = if query.after.is_some() {
        store::revision_metadata(
            &state.pool,
            &reader(&user),
            &post,
            query.after.as_deref(),
            query.limit.unwrap_or(50),
        )
        .await?
    } else {
        store::revision_metadata_newest(
            &state.pool,
            &reader(&user),
            &post,
            query.before.as_deref(),
            query.limit.unwrap_or(50),
        )
        .await?
    };
    Ok(PrivateJson(rows))
}
pub(crate) async fn revision(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((post, revision)): Path<(String, String)>,
) -> Result<PrivateJson<store::RevisionRecord>, AuthoringError> {
    Ok(PrivateJson(
        store::get_revision(&state.pool, &reader(&user), &post, &revision).await?,
    ))
}
pub(crate) async fn restore(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    headers: HeaderMap,
    Json(body): Json<RestoreRequest>,
) -> Result<PrivateJson<PostDocumentState>, AuthoringError> {
    let source = match (body.revision, body.published_version, body.draft_slot) {
        (Some(r), None, None) => store::RestoreSource::Revision(r),
        (None, Some(v), None) => store::RestoreSource::PublishedVersion(v),
        (None, None, Some(s)) => store::RestoreSource::DraftSlot(s),
        _ => {
            return Err(AuthoringError::invalid(
                "Restore needs exactly one of revision, publishedVersion or draftSlot",
            ));
        }
    };
    let detail = match &source {
        store::RestoreSource::Revision(revision) => format!("Restored revision {revision}"),
        store::RestoreSource::PublishedVersion(version) => {
            format!("Restored published version {version}")
        }
        store::RestoreSource::DraftSlot(slot) => format!("Restored draft slot {slot}"),
    };
    let credential = writer(&state, &user, &headers)?;
    // The restore runs in a task the request does not own, so a dropped
    // request cannot come between its commit and the build request.
    let (pool, queue) = (state.pool.clone(), state.build_queue.clone());
    let renames = state.media_renames.clone();
    let before = crate::builder::change_counters(&state.pool).await;
    let expected_revision = body.expected_revision;
    let schedule_version = body.expected_schedule_version;
    crate::api::mutation::run_owned(async move {
        let publishing = renames.publishing().await;
        let restored = store::restore_version_audited(
            &pool,
            credential.actor(),
            &post,
            &expected_revision,
            source,
            schedule_version.as_deref(),
            Some(sakka_db::audit::PostEntry {
                action: sakka_db::audit::actions::POST_UPDATE,
                detail: Some(&detail),
            }),
            publishing.names(),
        )
        .await;
        drop(publishing);
        let (document, operation) = match restored {
            Ok(restored) => restored,
            Err(error) => {
                if !errors::request_awaited_build(&queue, &error) {
                    crate::builder::build_if_changed_since(&queue, &pool, before).await;
                }
                return Err(AuthoringError::from(error));
            }
        };
        if operation
            .is_some_and(|operation| matches!(operation.status.as_str(), "queued" | "building"))
        {
            queue.build_background();
        }
        Ok::<_, AuthoringError>(PrivateJson(document))
    })
    .await
}
mod preview;
mod preview_page;
pub(crate) use preview::{preview, preview_new};
#[cfg(test)]
mod inflight_tests;
#[cfg(test)]
mod tests;

mod schedule;
pub(crate) use schedule::{cancel_schedule, schedule_post};

#[cfg(test)]
mod preview_context_tests;

mod resolve;
#[cfg(test)]
pub(crate) use resolve::ResolvedPost;
pub(crate) use resolve::{first_save, move_document, resolve, tombstone};
mod publish;
pub(crate) use publish::publish_post;

#[cfg(test)]
mod export_tests;

pub(crate) mod preview_context;
pub(crate) use preview_context::{preview_context, revision_document};

mod export;
mod portable;
pub(crate) use export::{export_revision, restore_bundle};

mod publication_status;
pub(crate) use publication_status::publication_status;

mod legacy_download;
pub(crate) use legacy_download::download_source;
