//! Successful content admissions commit an audit event before any private bytes.
use crate::api::investigations::{audit_error, content, current_admin};
use crate::api::{ApiError, auth::AuthUser};
use crate::serve::AppState;
use axum::Extension;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use sakka_db::investigations::{self as store, ContentReference, InvestigationGrant};
use std::sync::Arc;

fn gone() -> ApiError {
    ApiError(
        StatusCode::GONE,
        "Access ended or the content changed. Request access again.".into(),
    )
}

fn owned(
    grant: Option<InvestigationGrant>,
    user: &AuthUser,
) -> Result<InvestigationGrant, ApiError> {
    grant
        .filter(|grant| grant.actor_user_id == Some(user.id))
        .ok_or_else(|| ApiError::not_found("Access record not found"))
}

fn response(
    bytes: Vec<u8>,
    permit: tokio::sync::OwnedSemaphorePermit,
    content_type: &str,
    filename: Option<&str>,
) -> Response {
    let bytes = axum::body::Bytes::from_owner(content::AdmittedBytes { bytes, permit });
    let mut result = bytes.into_response();
    let headers = result.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(content_type)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "sandbox; default-src 'none'; base-uri 'none'; frame-ancestors 'none'",
        ),
    );
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("none"));
    if let Some(filename) = filename {
        let name = filename.rsplit('/').next().unwrap_or("original");
        let encoded = url::form_urlencoded::byte_serialize(name.as_bytes())
            .collect::<String>()
            .replace('+', "%20");
        headers.insert(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_str(&format!(
                "attachment; filename=\"original\"; filename*=UTF-8''{encoded}"
            ))
            .unwrap_or_else(|_| HeaderValue::from_static("attachment")),
        );
    }
    result
}

pub async fn read_content(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Extension(sources): Extension<crate::api::mutation::SourceReadContext>,
    Path(id): Path<String>,
    method: Method,
) -> Result<Response, ApiError> {
    // GET includes complete originals. Ranges and retries are separate audited
    // deliveries; HEAD never records a content view.
    if method != Method::GET {
        return Err(ApiError(
            StatusCode::METHOD_NOT_ALLOWED,
            "Use GET to view content".into(),
        ));
    }
    current_admin(&state, &user).await?;
    let hint = owned(store::get(&state.pool, &id).await?, &user)?;
    let now = sakka_content::dates::now_seconds();
    if hint.ended_at.is_some() || now >= hint.expires_at {
        store::end(&state.pool, &id, None, None, "expired", now)
            .await
            .map_err(audit_error)?;
        return Err(gone());
    }
    let reference: ContentReference = serde_json::from_str(&hint.reference_json)?;
    match &reference {
        ContentReference::Post { .. } => {
            read_post(state, user, id, reference, sources.lease()?).await
        }
        ContentReference::Media { filename } => {
            read_media(state, user, hint, filename.clone()).await
        }
    }
}

async fn read_post(
    state: Arc<AppState>,
    user: AuthUser,
    id: String,
    reference: ContentReference,
    sources: Arc<crate::mutation_store::ReadGate>,
) -> Result<Response, ApiError> {
    let permit = content::admit(&state)?;
    let mut tx = sakka_db::content_references::begin_hold(&state.pool).await?;
    let grant = owned(store::get_in(&mut tx, &id).await?, &user)?;
    if grant.ended_at.is_some() {
        return Err(gone());
    }
    let snapshot = match content::post_snapshot(&state, &mut tx, &reference, permit, sources).await
    {
        Ok(snapshot) => snapshot,
        Err(error) if error.0 == StatusCode::NOT_FOUND => {
            store::end_in(
                &mut tx,
                &grant,
                None,
                None,
                "changed",
                sakka_content::dates::now_seconds(),
            )
            .await
            .map_err(audit_error)?;
            tx.commit().await.map_err(audit_error)?;
            return Err(gone());
        }
        Err(error) => return Err(error),
    };
    if serde_json::to_string(&snapshot.identity)? != grant.identity {
        store::end_in(
            &mut tx,
            &grant,
            None,
            None,
            "changed",
            sakka_content::dates::now_seconds(),
        )
        .await
        .map_err(audit_error)?;
        tx.commit().await.map_err(audit_error)?;
        return Err(gone());
    }
    // Serialization happens before admission too, so no local response failure
    // follows the successful audit commit.
    let bytes = serde_json::to_vec(&snapshot.post)?;
    let allowed = store::record_view_in(
        &mut tx,
        &grant,
        user.id,
        sakka_content::dates::now_seconds(),
    )
    .await
    .map_err(audit_error)?;
    tx.commit().await.map_err(audit_error)?;
    if !allowed {
        return Err(gone());
    }
    Ok(response(bytes, snapshot.permit, "application/json", None))
}

async fn read_media(
    state: Arc<AppState>,
    user: AuthUser,
    hint: InvestigationGrant,
    filename: String,
) -> Result<Response, ApiError> {
    let permit = content::admit(&state)?;
    let identity: content::Identity = serde_json::from_str(&hint.identity)?;
    let version = identity.media_revision.as_deref().ok_or_else(gone)?;
    let backend_name = identity.backend.as_deref().ok_or_else(gone)?;
    let claim = sakka_db::media::uploads::acquire_for_version(
        &state.pool,
        &filename,
        version,
        backend_name,
    )
    .await?;
    let Some(mut claim) = claim else {
        let mut tx = sakka_db::content_references::begin_hold(&state.pool).await?;
        let grant = owned(store::get_in(&mut tx, &hint.id).await?, &user)?;
        let unchanged = match content::media_snapshot(
            &mut tx,
            &ContentReference::Media {
                filename: filename.clone(),
            },
        )
        .await
        {
            Ok(current) => serde_json::to_string(&current.identity)? == grant.identity,
            Err(error) if error.0 == StatusCode::NOT_FOUND => false,
            Err(error) => return Err(error),
        };
        if grant.ended_at.is_none() && unchanged {
            return Err(ApiError::conflict("The original file is busy. Try again."));
        }
        store::end_in(
            &mut tx,
            &grant,
            None,
            None,
            "changed",
            sakka_content::dates::now_seconds(),
        )
        .await
        .map_err(audit_error)?;
        tx.commit().await.map_err(audit_error)?;
        return Err(gone());
    };
    // This only reads, so a request that ends early leaves nothing in doubt.
    claim.storage_confirmed();
    let result = async {
        let backend = state
            .backend(backend_name)
            .ok_or_else(|| ApiError::service_unavailable("The original file is unavailable"))?;
        let bytes = backend
            .get_sized(&filename, identity.size.map(|size| size as u64))
            .await
            .map_err(|error| {
                tracing::warn!(%error, "Investigation original could not be read");
                ApiError::service_unavailable("Could not read the original file. Try again.")
            })?;
        if bytes.len() > crate::api::media::MAX_FILE_SIZE {
            return Err(ApiError::payload_too_large("Original file exceeds 50 MB"));
        }
        let (bytes, digest, permit) = content::hash_media(bytes, permit).await?;
        let mut tx = sakka_db::content_references::begin_hold(&state.pool).await?;
        let grant = owned(store::get_in(&mut tx, &hint.id).await?, &user)?;
        if grant.ended_at.is_some() {
            return Err(gone());
        }
        let current = content::media_snapshot(
            &mut tx,
            &ContentReference::Media {
                filename: filename.clone(),
            },
        )
        .await;
        let unchanged = match current {
            Ok(current) => {
                serde_json::to_string(&current.identity)? == grant.identity
                    && digest == current.row.sha256
                    && bytes.len() as i64 == current.row.size
            }
            Err(error) if error.0 == StatusCode::NOT_FOUND => false,
            Err(error) => return Err(error),
        };
        if !unchanged {
            store::end_in(
                &mut tx,
                &grant,
                None,
                None,
                "changed",
                sakka_content::dates::now_seconds(),
            )
            .await
            .map_err(audit_error)?;
            tx.commit().await.map_err(audit_error)?;
            return Err(gone());
        }
        let allowed = store::record_view_in(
            &mut tx,
            &grant,
            user.id,
            sakka_content::dates::now_seconds(),
        )
        .await
        .map_err(audit_error)?;
        tx.commit().await.map_err(audit_error)?;
        if !allowed {
            return Err(gone());
        }
        Ok(response(
            bytes,
            permit,
            identity
                .content_type
                .as_deref()
                .unwrap_or("application/octet-stream"),
            Some(&filename),
        ))
    }
    .await;
    if let Err(error) = claim.finish().await {
        tracing::error!(%error, "Investigation filename claim release failed");
    }
    result
}
