//! Exact-item administrative investigations. Temporary grants never widen the
//! ordinary content APIs or issue public media capabilities.

mod clock;
mod content;
mod delivery;
mod model;
mod reference;
pub use delivery::read_content;
pub use model::{
    InvestigationList, InvestigationPostContent, InvestigationRecord, PreparedInvestigation,
};

use crate::api::write_authority::WriteAuthority;
use crate::api::{ApiError, auth::AuthUser};
use crate::serve::AppState;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use model::{CreateRequest, Page, PrepareRequest};
use sakka_db::investigations as store;
use std::sync::Arc;

fn no_store_json(value: impl serde::Serialize) -> Response {
    (
        [
            (header::CACHE_CONTROL, "private, no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(value),
    )
        .into_response()
}

async fn current_admin(state: &AppState, user: &AuthUser) -> Result<(), ApiError> {
    if user.role == "admin"
        && sakka_db::users::find_by_id(&state.pool, user.id)
            .await?
            .is_some_and(|row| row.role == "admin")
    {
        #[cfg(test)]
        crate::api::write_after_revocation::check_point(
            "investigations::current_admin",
            &user.username,
        )
        .await;
        Ok(())
    } else {
        Err(ApiError::forbidden("Administrator permission required"))
    }
}

fn audit_error(error: impl std::fmt::Display) -> ApiError {
    tracing::error!(%error, "Investigation access record could not be saved");
    ApiError::service_unavailable("Could not save the access record. Try again.")
}

async fn record(
    state: &AppState,
    grant: store::InvestigationGrant,
    now: i64,
) -> Result<InvestigationRecord, ApiError> {
    let views = store::view_count(&state.pool, &grant.id).await?;
    InvestigationRecord::from_grant(grant, views, now)
}

async fn records(
    state: &AppState,
    grants: Vec<store::InvestigationGrant>,
    now: i64,
) -> Result<Vec<InvestigationRecord>, ApiError> {
    let ids: Vec<_> = grants.iter().map(|grant| grant.id.clone()).collect();
    let counts = store::view_counts(&state.pool, &ids).await?;
    grants
        .into_iter()
        .map(|grant| {
            let views = counts.get(&grant.id).copied().unwrap_or(0);
            InvestigationRecord::from_grant(grant, views, now)
        })
        .collect()
}

pub async fn prepare(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<PrepareRequest>,
) -> Result<Response, ApiError> {
    let (user, _sources) = crate::api::mutation::read_for_request(&state, user, &headers).await?;
    current_admin(&state, &user).await?;
    let config = crate::site_config::load(&state.project_dir).await?;
    let parsed = reference::normalize(&body.url, &config.base_url)?;
    let now = sakka_content::dates::now_seconds();
    Ok(no_store_json(PreparedInvestigation {
        reference: parsed.reference,
        canonical_reference: parsed.canonical_reference,
        expires_at: now + 3600,
        server_now: now,
    }))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<CreateRequest>,
) -> Result<Response, ApiError> {
    let now = clock::now_seconds();
    if !(20..=1000).contains(&body.reason.trim().chars().count()) {
        return Err(ApiError::bad_request(
            "Reason must contain 20 to 1000 characters",
        ));
    }
    if body.expires_at <= now || body.expires_at > now + 3600 {
        return Err(ApiError::bad_request(
            "The access deadline is invalid. Confirm access again.",
        ));
    }
    let (user, sources) = crate::api::mutation::read_for_request(&state, user, &headers).await?;
    current_admin(&state, &user).await?;
    let config = crate::site_config::load(&state.project_dir).await?;
    let parsed = reference::normalize(&body.url, &config.base_url)?;
    if let store::ContentReference::Media { filename } = &parsed.reference {
        if sakka_db::media::find(&state.pool, filename)
            .await?
            .is_none()
        {
            return Err(content::missing());
        }
        sakka_db::media::versions::ensure(&state.pool, filename).await?;
    }
    let permit = if matches!(parsed.reference, store::ContentReference::Post { .. }) {
        Some(content::admit(&state)?)
    } else {
        None
    };
    let mut tx = sakka_db::content_references::begin_write(&state.pool).await?;
    let (identity, owner_space_key) = match &parsed.reference {
        store::ContentReference::Post { .. } => {
            let snapshot = content::post_snapshot(
                &state,
                &mut tx,
                &parsed.reference,
                permit.expect("post admission"),
                sources.clone(),
            )
            .await?;
            if parsed.post_prefix.as_deref() != Some(snapshot.prefix.as_str()) {
                return Err(content::missing());
            }
            (snapshot.identity, snapshot.owner_key)
        }
        store::ContentReference::Media { .. } => {
            let snapshot = content::media_snapshot(&mut tx, &parsed.reference).await?;
            (snapshot.identity, snapshot.owner_key)
        }
    };
    // The deadline was checked against `now`. The wall clock can step back
    // while the request waits for the source gate; an earlier issue time
    // would put the deadline more than an hour away, and create_in would
    // refuse a deadline this request already accepted.
    let issued = clock::now_seconds().max(now);
    if body.expires_at <= issued {
        return Err(ApiError::bad_request(
            "The access deadline elapsed. Confirm access again.",
        ));
    }
    let grant = store::create_in(
        &mut tx,
        store::NewGrant {
            actor_user_id: user.id,
            actor_name: user.username,
            reference: parsed.reference,
            canonical_reference: parsed.canonical_reference,
            owner_space_key,
            identity: serde_json::to_string(&identity)?,
            reason: body.reason,
            expires_at: body.expires_at,
        },
        issued,
    )
    .await
    .map_err(audit_error)?;
    tx.commit().await.map_err(audit_error)?;
    let mut response = no_store_json(InvestigationRecord::from_grant(grant, 0, issued)?);
    *response.status_mut() = StatusCode::CREATED;
    Ok(response)
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(page): Query<Page>,
) -> Result<Response, ApiError> {
    current_admin(&state, &user).await?;
    let now = sakka_content::dates::now_seconds();
    let grants = store::list_for_actor(
        &state.pool,
        user.id,
        page.limit.unwrap_or(20),
        page.offset.unwrap_or(0),
    )
    .await?;
    let records = records(&state, grants, now).await?;
    Ok(no_store_json(InvestigationList {
        grants: records,
        server_now: now,
    }))
}

pub async fn get(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    current_admin(&state, &user).await?;
    let grant = store::get(&state.pool, &id)
        .await?
        .filter(|grant| grant.actor_user_id == Some(user.id))
        .ok_or_else(|| ApiError::not_found("Access record not found"))?;
    Ok(no_store_json(
        record(&state, grant, sakka_content::dates::now_seconds()).await?,
    ))
}

pub async fn end(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let user = authority.user();
    current_admin(&state, user).await?;
    let mut write = authority.begin(&state).await?;
    store::end_authorized(
        &mut write,
        &id,
        Some(&user.username),
        "revoked",
        sakka_content::dates::now_seconds(),
    )
    .await
    .map_err(audit_error)?
    .ok_or_else(|| ApiError::not_found("Access record not found"))?;
    write.commit().await.map_err(audit_error)?;
    Ok((
        StatusCode::NO_CONTENT,
        [(header::CACHE_CONTROL, "no-store")],
    )
        .into_response())
}

pub async fn space_activity(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(space): Path<String>,
    Query(page): Query<Page>,
) -> Result<Response, ApiError> {
    // The shared SpaceAdmin policy retains instance administration of public
    // spaces. Investigation activity always requires the explicit space role.
    if !sakka_db::permissions::has_space_admin_role(&state.pool, user.id, &space).await? {
        return Err(ApiError::forbidden(
            "Space administrator permission required",
        ));
    }
    let now = sakka_content::dates::now_seconds();
    let grants = store::list_ended_for_space_admin(
        &state.pool,
        user.id,
        &space,
        now,
        page.limit.unwrap_or(20),
        page.offset.unwrap_or(0),
    )
    .await?;
    Ok(no_store_json(InvestigationList {
        grants: records(&state, grants, now).await?,
        server_now: now,
    }))
}

#[cfg(test)]
mod tests;
