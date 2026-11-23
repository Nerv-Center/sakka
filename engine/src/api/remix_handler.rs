use std::sync::Arc;

use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};

use super::ApiError;
use super::auth::AuthUser;
use super::responses::DeletedId;
use crate::serve::AppState;

// ── Handlers ─────────────────────────────────────────────────────────

/// Whether `user` may read the image `filename`. A file the caller may not
/// read answers like one that has no remixes.
async fn file_readable(
    state: &Arc<AppState>,
    user: &AuthUser,
    filename: &str,
) -> Result<bool, ApiError> {
    let row = sakka_db::media::find(&state.pool, filename)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match crate::api::access::require_media_filename_read(state, user, filename, row.as_ref()).await
    {
        Ok(()) => Ok(true),
        Err(error)
            if matches!(
                error.status(),
                StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
            ) =>
        {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// The remix `id`, when its image is one `user` may read.
async fn readable_remix(
    state: &Arc<AppState>,
    user: &AuthUser,
    id: i64,
) -> Result<sakka_db::media_remixes::Remix, ApiError> {
    let missing = || ApiError::not_found(format!("Remix {id} not found"));
    let remix = sakka_db::media_remixes::get(&state.pool, id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?
        .ok_or_else(missing)?;
    if !file_readable(state, user, &remix.filename).await? {
        return Err(missing());
    }
    Ok(remix)
}

/// GET /api/admin/remixes/{id} — get a single remix.
pub async fn get_one(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<sakka_db::media_remixes::Remix>, ApiError> {
    Ok(Json(readable_remix(&state, &user, id).await?))
}

/// GET /api/admin/remixes/by-file/{filename} — list remixes for an image.
pub async fn list_for_file(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Vec<sakka_db::media_remixes::Remix>>, ApiError> {
    if !file_readable(&state, &user, &filename).await? {
        return Ok(Json(Vec::new()));
    }
    let remixes = sakka_db::media_remixes::list_for_file(&state.pool, &filename)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    Ok(Json(remixes))
}

#[derive(Deserialize)]
pub struct CreateRemixRequest {
    pub filename: String,
    pub label: String,
    pub transforms: serde_json::Value,
}

async fn begin_current_write(
    state: &AppState,
    user: &AuthUser,
    headers: &HeaderMap,
) -> Result<sakka_db::media_remixes::authorized_write::RemixWrite, ApiError> {
    use sakka_db::grant_authority::GrantActor;
    use sakka_db::media_remixes::authorized_write::BeginRemixWrite;

    let hash = if user.id == 0 {
        None
    } else {
        Some(
            super::presented_credential_hash(headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };
    let actor = match hash.as_deref() {
        Some(presenting_hash) => GrantActor::Personal {
            user_id: user.id,
            presenting_hash,
        },
        None => GrantActor::GlobalToken,
    };
    match sakka_db::media_remixes::authorized_write::begin(&state.pool, actor).await? {
        BeginRemixWrite::Granted(writer) => Ok(writer),
        BeginRemixWrite::CredentialRevoked => Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Credential revoked".into(),
        )),
        BeginRemixWrite::AuthorityRevoked => {
            Err(ApiError::forbidden("Administrator permission required"))
        }
    }
}

/// POST /api/admin/remixes — create a remix.
pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<CreateRemixRequest>,
) -> Result<Json<sakka_db::media_remixes::Remix>, ApiError> {
    if body.filename.is_empty() {
        return Err(ApiError::bad_request("filename is required"));
    }
    if !body.transforms.is_object() {
        return Err(ApiError::bad_request("transforms must be a JSON object"));
    }
    validate_transforms(&body.transforms)?;

    let transforms_str = serde_json::to_string(&body.transforms)?;
    let writer = begin_current_write(&state, &user, &headers).await?;
    let id = writer
        .create(&body.filename, &body.label, &transforms_str)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;

    let remix = sakka_db::media_remixes::get(&state.pool, id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?
        .ok_or_else(|| ApiError::internal("Failed to read created remix"))?;

    Ok(Json(remix))
}

#[derive(Deserialize)]
pub struct UpdateRemixRequest {
    pub label: String,
    pub transforms: serde_json::Value,
}

/// PUT /api/admin/remixes/{id} — update a remix.
pub async fn update(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<UpdateRemixRequest>,
) -> Result<Json<sakka_db::media_remixes::Remix>, ApiError> {
    if !body.transforms.is_object() {
        return Err(ApiError::bad_request("transforms must be a JSON object"));
    }
    validate_transforms(&body.transforms)?;

    let transforms_str = serde_json::to_string(&body.transforms)?;
    let writer = begin_current_write(&state, &user, &headers).await?;
    let updated = writer
        .update(id, &body.label, &transforms_str)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;

    if !updated {
        return Err(ApiError::not_found(format!("Remix {id} not found")));
    }

    let remix = sakka_db::media_remixes::get(&state.pool, id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?
        .ok_or_else(|| ApiError::not_found(format!("Remix {id} not found")))?;

    Ok(Json(remix))
}

/// DELETE /api/admin/remixes/{id} — delete a remix.
pub async fn delete(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
) -> Result<Json<DeletedId>, ApiError> {
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("remix-delete", &user.username).await;
    let writer = begin_current_write(&state, &user, &headers).await?;
    let deleted = writer.delete(id).await.map_err(|e| anyhow::anyhow!(e))?;

    if !deleted {
        return Err(ApiError::not_found(format!("Remix {id} not found")));
    }

    Ok(Json(DeletedId { deleted: id }))
}

/// GET /api/admin/remixes/{id}/usage — which spaces use this remix.
#[derive(Serialize, schemars::JsonSchema)]
pub struct RemixUsage {
    pub spaces: Vec<String>,
}

pub async fn usage(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<RemixUsage>, ApiError> {
    readable_remix(&state, &user, id).await?;
    let spaces = sakka_db::media_remixes::spaces_using_remix(&state.pool, id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;

    Ok(Json(RemixUsage { spaces }))
}

// ── Validation ───────────────────────────────────────────────────────

/// Validate the transforms JSON. v1 only allows `focal`.
fn validate_transforms(transforms: &serde_json::Value) -> Result<(), ApiError> {
    if let Some(focal) = transforms.get("focal") {
        let s = focal
            .as_str()
            .ok_or_else(|| ApiError::bad_request("focal must be a string like '50% 50%'"))?;
        // Validate format: "N% N%" where N is 0-100
        let parts: Vec<&str> = s.split_whitespace().collect();
        if parts.len() != 2
            || !parts.iter().all(|p| {
                p.ends_with('%')
                    && p[..p.len() - 1]
                        .parse::<f32>()
                        .is_ok_and(|n| (0.0..=100.0).contains(&n))
            })
        {
            return Err(ApiError::bad_request(
                "focal must be 'X% Y%' where X and Y are 0-100",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use tower::ServiceExt;

    mod inflight;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        let token_hash = crate::api::auth::hash_password("test-token").expect("hash");
        Arc::new(AppState {
            api_token_hash: Some(token_hash),
            ..crate::serve::test_app_state(tmp, pool.clone()).await
        })
    }

    async fn admin_session(pool: &sakka_db::Pool) -> String {
        let hash = crate::api::auth::hash_password("password123").expect("hash");
        let id = sakka_db::users::create(pool, "admin1", &hash, sakka_db::users::Role::Admin)
            .await
            .expect("create user");
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(pool, &token, id, 604800)
            .await
            .expect("create session");
        token
    }

    fn json_request(
        method: &str,
        uri: &str,
        token: &str,
        body: serde_json::Value,
    ) -> axum::http::Request<axum::body::Body> {
        axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("cookie", format!("sakka_session={token}"))
            .header("content-type", "application/json")
            .body(axum::body::Body::from(
                serde_json::to_string(&body).unwrap(),
            ))
            .unwrap()
    }

    fn get_request(uri: &str, token: &str) -> axum::http::Request<axum::body::Body> {
        axum::http::Request::builder()
            .uri(uri)
            .header("cookie", format!("sakka_session={token}"))
            .body(axum::body::Body::empty())
            .unwrap()
    }

    async fn response_json(resp: axum::response::Response) -> serde_json::Value {
        let body = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap();
        serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null)
    }

    #[tokio::test]
    async fn crud_lifecycle() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        // Create
        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/remixes", &token,
            serde_json::json!({ "filename": "photo.jpg", "label": "face crop", "transforms": { "focal": "30% 20%" } }),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body["filename"], "photo.jpg");
        assert_eq!(body["label"], "face crop");
        let id = body["id"].as_i64().unwrap();

        // Get
        let resp = app
            .clone()
            .oneshot(get_request(&format!("/admin/remixes/{id}"), &token))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body["label"], "face crop");

        // List by file
        let resp = app
            .clone()
            .oneshot(get_request("/admin/remixes/by-file/photo.jpg", &token))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body.as_array().unwrap().len(), 1);

        // Update
        let resp = app.clone().oneshot(json_request(
            "PUT", &format!("/admin/remixes/{id}"), &token,
            serde_json::json!({ "label": "updated crop", "transforms": { "focal": "70% 80%" } }),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body["label"], "updated crop");

        // Usage (empty)
        let resp = app
            .clone()
            .oneshot(get_request(&format!("/admin/remixes/{id}/usage"), &token))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = response_json(resp).await;
        assert!(body["spaces"].as_array().unwrap().is_empty());

        // Delete
        let resp = app
            .clone()
            .oneshot(json_request(
                "DELETE",
                &format!("/admin/remixes/{id}"),
                &token,
                serde_json::json!({}),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // Verify gone
        let resp = app
            .clone()
            .oneshot(get_request(&format!("/admin/remixes/{id}"), &token))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn create_rejects_invalid_focal() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/remixes", &token,
            serde_json::json!({ "filename": "photo.jpg", "label": "bad", "transforms": { "focal": "invalid" } }),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn create_rejects_out_of_range_focal() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/remixes", &token,
            serde_json::json!({ "filename": "photo.jpg", "label": "bad", "transforms": { "focal": "150% 50%" } }),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn create_rejects_non_object_transforms() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/remixes", &token,
            serde_json::json!({ "filename": "photo.jpg", "label": "bad", "transforms": "not an object" }),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn create_rejects_empty_filename() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app
            .clone()
            .oneshot(json_request(
                "POST",
                "/admin/remixes",
                &token,
                serde_json::json!({ "filename": "", "label": "bad", "transforms": {} }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_nonexistent_returns_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app
            .clone()
            .oneshot(json_request(
                "PUT",
                "/admin/remixes/999",
                &token,
                serde_json::json!({ "label": "ghost", "transforms": {} }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn delete_nonexistent_returns_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app
            .clone()
            .oneshot(json_request(
                "DELETE",
                "/admin/remixes/999",
                &token,
                serde_json::json!({}),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn list_by_file_empty() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app
            .clone()
            .oneshot(get_request("/admin/remixes/by-file/nothing.jpg", &token))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = response_json(resp).await;
        assert!(body.as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn create_with_empty_transforms_succeeds() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/remixes", &token,
            serde_json::json!({ "filename": "photo.jpg", "label": "placeholder", "transforms": {} }),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }
}
