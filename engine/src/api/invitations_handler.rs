use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::api::pagination::clamp_page;
use crate::serve::AppState;
use sakka_auth::sha256_hex;

use super::ApiError;

mod authority;

/// Default page size for paginated list endpoints.
const DEFAULT_PAGE_SIZE: i64 = 100;

/// Valid role strings for the system tier (2-tier model: admin | user).
const VALID_ROLES: &[&str] = &["admin", "user"];

/// Valid scope types.
const VALID_SCOPES: &[&str] = &["site", "space", "category", "post"];

/// Valid identity types.
const VALID_IDENTITY_TYPES: &[&str] = &["email", "oauth", "euid"];

/// Theme metadata — single source of truth for all effect themes.
/// id: technical key stored in DB, used by sakka-effects
/// name: English display name (fallback)
/// i18n: locale → display name
#[derive(Serialize, Clone)]
pub struct ThemeMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub i18n: &'static [(&'static str, &'static str)],
}

const THEMES: &[ThemeMeta] = &[
    ThemeMeta {
        id: "camouflage",
        name: "Camouflage",
        i18n: &[
            ("de", "Tarnung"),
            ("fr", "Camouflage"),
            ("es", "Camuflaje"),
            ("ja", "迷彩"),
        ],
    },
    ThemeMeta {
        id: "lava",
        name: "Lava Lamp",
        i18n: &[
            ("de", "Lavalampe"),
            ("fr", "Lampe à lave"),
            ("es", "Lámpara de lava"),
            ("ja", "ラバランプ"),
        ],
    },
    ThemeMeta {
        id: "prism",
        name: "Prism",
        i18n: &[
            ("de", "Prisma"),
            ("fr", "Prisme"),
            ("es", "Prisma"),
            ("ja", "プリズム"),
        ],
    },
    ThemeMeta {
        id: "mondrian",
        name: "Mondrian",
        i18n: &[
            ("de", "Mondrian"),
            ("fr", "Mondrian"),
            ("es", "Mondrian"),
            ("ja", "モンドリアン"),
        ],
    },
    ThemeMeta {
        id: "topographic",
        name: "Topographic",
        i18n: &[
            ("de", "Topografisch"),
            ("fr", "Topographique"),
            ("es", "Topográfico"),
            ("ja", "地形図"),
        ],
    },
    ThemeMeta {
        id: "grain",
        name: "Film Grain",
        i18n: &[
            ("de", "Filmkorn"),
            ("fr", "Grain de film"),
            ("es", "Grano de película"),
            ("ja", "フィルムグレイン"),
        ],
    },
    ThemeMeta {
        id: "pappi",
        name: "Pappi",
        i18n: &[
            ("de", "Pappi"),
            ("fr", "Pappi"),
            ("es", "Pappi"),
            ("ja", "パッピ"),
        ],
    },
    ThemeMeta {
        id: "starfield",
        name: "Starfield",
        i18n: &[
            ("de", "Sternenfeld"),
            ("fr", "Champ d'étoiles"),
            ("es", "Campo estelar"),
            ("ja", "星空"),
        ],
    },
];

fn is_valid_theme(id: &str) -> bool {
    THEMES.iter().any(|t| t.id == id)
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct InvitationEntry {
    pub token_hash: String,
    pub email: Option<String>,
    pub role: String,
    pub invited_by: Option<i64>,
    pub created_at: i64,
    pub expires_at: i64,
    pub used_at: Option<i64>,
    pub identity_type: Option<String>,
    pub identity_value: Option<String>,
    pub scope_type: String,
    pub scope_value: Option<String>,
    pub max_uses: i64,
    pub use_count: i64,
    pub theme: Option<String>,
    pub message: Option<String>,
    #[serde(default)]
    pub redeemers: Vec<sakka_db::invitations::RedeemerRow>,
}

impl From<sakka_db::invitations::InvitationRow> for InvitationEntry {
    fn from(r: sakka_db::invitations::InvitationRow) -> Self {
        InvitationEntry {
            token_hash: r.token_hash,
            email: r.email,
            role: r.role,
            invited_by: r.invited_by,
            created_at: r.created_at,
            expires_at: r.expires_at,
            used_at: r.used_at,
            identity_type: r.identity_type,
            identity_value: r.identity_value,
            scope_type: r.scope_type,
            scope_value: r.scope_value,
            max_uses: r.max_uses,
            use_count: r.use_count,
            theme: r.theme,
            message: r.message,
            redeemers: Vec::new(),
        }
    }
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct InvitationListResponse {
    pub invitations: Vec<InvitationEntry>,
    pub counts: sakka_db::invitations::StatusCounts,
}

/// `GET /api/admin/invitations[?limit=100&offset=0]`
///
/// Returns all invitations (pending and used), newest first, plus status counts.
/// Each entry includes a `redeemers` list (username + redeemed_at) so the instance
/// oversight surface can render the "Redeemed by" column. Redeemers for the whole
/// page are resolved in one grouped query, so the endpoint stays at a fixed number
/// of queries regardless of page size (no per-row N+1).
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Query(params): Query<PaginationParams>,
) -> Result<Json<InvitationListResponse>, ApiError> {
    let (limit, offset) = clamp_page(params.limit, params.offset, DEFAULT_PAGE_SIZE, 500);
    let rows =
        sakka_db::invitations::administration::list(&state.pool, user.id, limit, offset).await?;
    let counts = sakka_db::invitations::administration::counts(&state.pool, user.id).await?;

    // Resolve every row's redeemers in ONE grouped query (not per-row), then
    // attach by token. Keeps the oversight list at a fixed query count whatever
    // the page size.
    let tokens: Vec<String> = rows.iter().map(|r| r.token_hash.clone()).collect();
    let mut by_token = sakka_db::invitations::list_redeemers_for_tokens(&state.pool, &tokens)
        .await
        .unwrap_or_default();
    let invitations = rows
        .into_iter()
        .map(|r| {
            let redeemers = by_token.remove(&r.token_hash).unwrap_or_default();
            let mut entry = InvitationEntry::from(r);
            entry.redeemers = redeemers;
            entry
        })
        .collect();
    Ok(Json(InvitationListResponse {
        invitations,
        counts,
    }))
}

#[derive(Deserialize)]
pub struct PaginationParams {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Deserialize)]
pub struct CreateInvitation {
    pub email: Option<String>,
    pub role: Option<String>,
    pub identity_type: Option<String>,
    pub identity_value: Option<String>,
    pub scope_type: Option<String>,
    pub scope_value: Option<String>,
    pub max_uses: Option<i64>,
    pub theme: Option<String>,
    pub message: Option<String>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct CreateInvitationResponse {
    pub token: String,
    pub token_hash: String,
    pub expires_at: i64,
}

/// The stored invite lifetime in hours, clamped to its 1-8760 hour bound.
/// A value saved before that bound existed must neither create an
/// invitation that has already expired nor overflow, or wrap negative, in
/// the expiry arithmetic.
async fn stored_invite_ttl_hours(pool: &sakka_db::Pool) -> i64 {
    let hours = sakka_db::settings::invite_ttl_hours(pool)
        .await
        .unwrap_or(72)
        .clamp(
            sakka_db::settings::INVITE_TTL_HOURS_MIN,
            sakka_db::settings::INVITE_TTL_HOURS_MAX,
        );
    // At most 8760 after the clamp, so the cast is exact.
    hours as i64
}

/// `POST /api/admin/invitations`
///
/// Creates a new invitation. Returns the raw token (shown once — store it).
/// TTL is controlled by the `invite_ttl_hours` runtime setting (default 72 h).
pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(payload): Json<CreateInvitation>,
) -> Result<Json<CreateInvitationResponse>, ApiError> {
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    // Validate role
    let role = payload.role.as_deref().unwrap_or("user");
    if !VALID_ROLES.contains(&role) {
        return Err(ApiError::bad_request(format!("Invalid role: '{role}'")));
    }

    // Validate scope
    let scope_type = payload.scope_type.as_deref().unwrap_or("site");
    authority::require_scope(
        &state,
        &auth_user,
        scope_type,
        payload.scope_value.as_deref(),
    )
    .await?;
    if !VALID_SCOPES.contains(&scope_type) {
        return Err(ApiError::bad_request(format!(
            "Invalid scope: '{scope_type}'"
        )));
    }
    if scope_type != "site" && payload.scope_value.is_none() {
        return Err(ApiError::bad_request(
            "Choose which space, category or post this invitation covers.",
        ));
    }

    // Validate identity type
    if let Some(ref id_type) = payload.identity_type {
        if !VALID_IDENTITY_TYPES.contains(&id_type.as_str()) {
            return Err(ApiError::bad_request(
                "Choose Email or Provider:ID for the recipient.",
            ));
        }
        if payload.identity_value.is_none() {
            return Err(ApiError::bad_request(
                "Enter the recipient's email or provider ID.",
            ));
        }
    }

    // Validate theme
    if let Some(ref theme) = payload.theme
        && !is_valid_theme(theme)
    {
        return Err(ApiError::bad_request(format!("Invalid theme: '{theme}'")));
    }

    // Validate max_uses
    let max_uses = payload.max_uses.unwrap_or(1).max(1);

    let ttl_secs = stored_invite_ttl_hours(&state.pool).await * 3600;

    let raw_token = bs58::encode(uuid::Uuid::new_v4().as_bytes()).into_string();
    let token_hash = sha256_hex(&raw_token);

    let expires_at = sakka_content::dates::now_seconds() + ttl_secs;

    create_with_current_credential(
        &state,
        &auth_user,
        &headers,
        &sakka_db::invitations::CreateParams {
            token_hash: &token_hash,
            email: payload.email.as_deref(),
            role,
            invited_by: Some(auth_user.id).filter(|&id| id != 0),
            issuer: if auth_user.id == 0 {
                sakka_db::invitations::Issuer::GlobalToken
            } else {
                sakka_db::invitations::Issuer::User
            },
            ttl_secs,
            identity_type: payload.identity_type.as_deref(),
            identity_value: payload.identity_value.as_deref(),
            scope_type,
            scope_value: payload.scope_value.as_deref(),
            max_uses,
            theme: payload.theme.as_deref(),
            message: payload.message.as_deref(),
        },
    )
    .await?;

    Ok(Json(CreateInvitationResponse {
        token: raw_token,
        token_hash,
        expires_at,
    }))
}

/// `POST /api/spaces/{space}/invitations`
///
/// Create a space-scoped invitation as a space-admin. The trust model is
/// server-enforced: scope_value is FORCED to the path `{space}` (no IDOR into
/// another space), and the role must be a per-space role (system roles
/// admin/user are rejected). Role-ceiling and max_uses/TTL clamping are applied
/// in `clamp_space_invite` (see the caps task). Returns the raw token once.
pub async fn create_for_space(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path(space): Path<String>,
    Json(payload): Json<CreateInvitation>,
) -> Result<Json<CreateInvitationResponse>, ApiError> {
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    // Per-space role only — never a system role — AND at or below the ceiling.
    let role = payload.role.as_deref().unwrap_or("author");
    let ceiling = sakka_db::settings::invite_role_ceiling(&state.pool, &space).await;
    if !sakka_db::settings::role_at_or_below(role, &ceiling) {
        return Err(ApiError::forbidden(format!(
            "invite role '{role}' is not a per-space role at or below this space's ceiling ('{ceiling}')"
        )));
    }

    // Validate identity type (same rules as the instance endpoint).
    if let Some(ref id_type) = payload.identity_type {
        if !VALID_IDENTITY_TYPES.contains(&id_type.as_str()) {
            return Err(ApiError::bad_request(
                "Choose Email or Provider:ID for the recipient.",
            ));
        }
        if payload.identity_value.is_none() {
            return Err(ApiError::bad_request(
                "Enter the recipient's email or provider ID.",
            ));
        }
    }

    // Validate theme.
    if let Some(ref theme) = payload.theme
        && !is_valid_theme(theme)
    {
        return Err(ApiError::bad_request(format!("Invalid theme: '{theme}'")));
    }

    // Clamp max_uses to [1, cap].
    let cap = sakka_db::settings::invite_max_uses_cap(&state.pool, &space).await;
    let max_uses = payload.max_uses.unwrap_or(1).clamp(1, cap);

    // Clamp TTL to [1, cap] hours.
    let default_ttl = stored_invite_ttl_hours(&state.pool).await;
    let ttl_cap = sakka_db::settings::invite_ttl_cap_hours(&state.pool, &space).await;
    let ttl_hours = default_ttl.min(ttl_cap).max(1);
    let ttl_secs = ttl_hours * 3600;

    let raw_token = bs58::encode(uuid::Uuid::new_v4().as_bytes()).into_string();
    let token_hash = sha256_hex(&raw_token);
    let expires_at = sakka_content::dates::now_seconds() + ttl_secs;

    create_with_current_credential(
        &state,
        &auth_user,
        &headers,
        &sakka_db::invitations::CreateParams {
            token_hash: &token_hash,
            email: payload.email.as_deref(),
            role,
            invited_by: Some(auth_user.id).filter(|&id| id != 0),
            issuer: if auth_user.id == 0 {
                sakka_db::invitations::Issuer::GlobalToken
            } else {
                sakka_db::invitations::Issuer::User
            },
            ttl_secs,
            identity_type: payload.identity_type.as_deref(),
            identity_value: payload.identity_value.as_deref(),
            scope_type: "space",               // FORCED — never the client value
            scope_value: Some(space.as_str()), // FORCED to the path
            max_uses,
            theme: payload.theme.as_deref(),
            message: payload.message.as_deref(),
        },
    )
    .await?;

    // Pillar 2 audit: who created what, where, for whom.
    let detail = serde_json::json!({
        "space":    space,
        "role":     role,
        "max_uses": max_uses,
        "ttl_hours": ttl_hours,
        "email":    payload.email,
        "identity_type":  payload.identity_type,
        "identity_value": payload.identity_value,
        "message":  payload.message,
    })
    .to_string();
    let _ = sakka_db::audit::log(
        &state.pool,
        Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::INVITE_CREATE,
        Some("invitation"),
        Some(&token_hash),
        Some(&detail),
        None,
    )
    .await;

    Ok(Json(CreateInvitationResponse {
        token: raw_token,
        token_hash,
        expires_at,
    }))
}

async fn create_with_current_credential(
    state: &AppState,
    auth_user: &AuthUser,
    headers: &HeaderMap,
    params: &sakka_db::invitations::CreateParams<'_>,
) -> Result<(), ApiError> {
    use sakka_db::grant_authority::{GrantActor, GrantStatus};
    let hash = if auth_user.id == 0 {
        None
    } else {
        Some(
            super::presented_credential_hash(headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };
    let actor = if let Some(ref hash) = hash {
        GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash: hash,
        }
    } else {
        GrantActor::GlobalToken
    };
    match sakka_db::invitations::create_if_authorized(&state.pool, params, actor).await? {
        GrantStatus::Current => Ok(()),
        GrantStatus::CredentialRevoked => Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Credential revoked".into(),
        )),
        GrantStatus::AuthorityRevoked => Err(ApiError::forbidden("Invitation authority revoked")),
    }
}

/// `GET /api/spaces/{space}/invitations[?limit=100&offset=0]`
///
/// List this space's invitations (scope_type='space', scope_value={space}),
/// newest first. Space-admin of this space (or instance admin) only.
pub async fn list_for_space(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Query(params): Query<PaginationParams>,
) -> Result<Json<InvitationListResponse>, ApiError> {
    let (limit, offset) = clamp_page(params.limit, params.offset, DEFAULT_PAGE_SIZE, 500);
    let rows =
        sakka_db::invitations::list_for_scope(&state.pool, "space", &space, limit, offset).await?;
    // Compute counts from the already-fetched, space-scoped rows so the space
    // tab shows counts for this space only — not the instance-wide total.
    let now = sakka_content::dates::now_seconds();
    let counts = sakka_db::invitations::StatusCounts {
        active: rows
            .iter()
            .filter(|r| r.use_count < r.max_uses && r.expires_at > now)
            .count() as i64,
        used: rows.iter().filter(|r| r.use_count >= r.max_uses).count() as i64,
        expired: rows
            .iter()
            .filter(|r| r.expires_at <= now && r.use_count < r.max_uses)
            .count() as i64,
    };
    Ok(Json(InvitationListResponse {
        invitations: rows.into_iter().map(InvitationEntry::from).collect(),
        counts,
    }))
}

/// `DELETE /api/spaces/{space}/invitations/{token_hash}`
///
/// Revoke a space-scoped invitation. Space-admin of this space (or instance
/// admin) only, AND the target invite MUST be scoped to `{space}` — a space-admin
/// cannot revoke another space's invite (returns 404 to avoid revealing it).
pub async fn revoke_for_space(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Path((space, token_hash)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    // Verify the invite exists AND is scoped to THIS space before deleting.
    // A direct point lookup on the token_hash primary key — not a scan — so a
    // space with thousands of invites still revokes in O(1), and an invite is
    // never silently un-revokable for sitting beyond a page window. Missing or
    // wrong-space → 404 (don't reveal another space's invite exists).
    let owned = sakka_db::invitations::find_by_token_hash(&state.pool, &token_hash)
        .await?
        .is_some_and(|r| {
            r.scope_type == "space" && r.scope_value.as_deref() == Some(space.as_str())
        });
    if !owned {
        return Err(ApiError::not_found("invitation not found"));
    }

    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("space-invite-delete", &user.username).await;
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    let hash = super::presented_credential_hash(&headers, state.is_https);
    let actor = invitation_delete_actor(&user, hash.as_deref())?;
    let result =
        sakka_db::invitations::delete_one_authorized(&state.pool, &token_hash, actor, Some(&space))
            .await?;
    invitation_delete_status(result)
}

/// `DELETE /api/admin/invitations/expired`
///
/// Purges all expired invitations from the database. Admin only.
pub async fn purge_expired(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("invite-purge", &user.username).await;
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    let hash = super::presented_credential_hash(&headers, state.is_https);
    let actor = invitation_delete_actor(&user, hash.as_deref())?;
    match sakka_db::invitations::delete_expired_authorized(&state.pool, actor).await? {
        sakka_db::grant_authority::GrantStatus::Current => {}
        sakka_db::grant_authority::GrantStatus::CredentialRevoked => {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "Credential revoked".into(),
            ));
        }
        sakka_db::grant_authority::GrantStatus::AuthorityRevoked => {
            return Err(ApiError::forbidden("Administrator permission required"));
        }
    }
    Ok(Json(serde_json::json!({ "purged": true })))
}

/// `PUT /api/admin/invitations/:token_hash`
///
/// Update editable fields on an existing invitation. Admin only.
#[derive(Deserialize)]
pub struct UpdateInvitation {
    pub token_hash: String,
    pub role: Option<String>,
    pub scope_type: Option<String>,
    pub scope_value: Option<String>,
    pub max_uses: Option<i64>,
    pub theme: Option<String>,
    pub message: Option<String>,
}

pub async fn update_invitation(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(payload): Json<UpdateInvitation>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    let token_hash = &payload.token_hash;
    let current = authority::require_invitation(&state, &user, token_hash).await?;
    authority::require_scope(
        &state,
        &user,
        payload.scope_type.as_deref().unwrap_or(&current.scope_type),
        payload
            .scope_value
            .as_deref()
            .or(current.scope_value.as_deref()),
    )
    .await?;

    // Validate role if provided
    if let Some(ref role) = payload.role
        && !VALID_ROLES.contains(&role.as_str())
    {
        return Err(ApiError::bad_request(format!("invalid role: {role}")));
    }
    // Validate scope_type if provided
    if let Some(ref scope) = payload.scope_type
        && !VALID_SCOPES.contains(&scope.as_str())
    {
        return Err(ApiError::bad_request(format!(
            "invalid scope_type: {scope}"
        )));
    }

    let params = sakka_db::invitations::UpdateParams {
        role: payload.role,
        scope_type: payload.scope_type,
        scope_value: payload.scope_value,
        max_uses: payload.max_uses,
        theme: payload.theme,
        message: payload.message,
    };

    let presenting_hash = if user.id == 0 {
        None
    } else {
        Some(
            super::presented_credential_hash(&headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };
    let actor = match presenting_hash.as_deref() {
        Some(hash) => sakka_db::grant_authority::GrantActor::Personal {
            user_id: user.id,
            presenting_hash: hash,
        },
        None => sakka_db::grant_authority::GrantActor::GlobalToken,
    };
    match sakka_db::invitations::update_authorized(&state.pool, token_hash, &params, actor).await? {
        sakka_db::invitations::AuthorizedUpdate::Updated(row) => {
            Ok(Json(serde_json::to_value(row)?))
        }
        sakka_db::invitations::AuthorizedUpdate::Missing => {
            Err(ApiError::not_found("invitation not found"))
        }
        sakka_db::invitations::AuthorizedUpdate::CredentialRevoked => Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Credential revoked".into(),
        )),
        sakka_db::invitations::AuthorizedUpdate::AuthorityRevoked => {
            Err(ApiError::forbidden("Administrator permission required"))
        }
    }
}

/// `DELETE /api/admin/invitations/:token_hash`
///
/// Revokes (deletes) a single invitation by its token hash. Admin only.
pub async fn revoke(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Path(token_hash): Path<String>,
) -> Result<StatusCode, ApiError> {
    authority::require_invitation(&state, &user, &token_hash).await?;
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("admin-invite-delete", &user.username).await;
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    let hash = super::presented_credential_hash(&headers, state.is_https);
    let actor = invitation_delete_actor(&user, hash.as_deref())?;
    let result =
        sakka_db::invitations::delete_one_authorized(&state.pool, &token_hash, actor, None).await?;
    invitation_delete_status(result)
}

fn invitation_delete_actor<'a>(
    user: &AuthUser,
    presenting_hash: Option<&'a str>,
) -> Result<sakka_db::grant_authority::GrantActor<'a>, ApiError> {
    use sakka_db::grant_authority::GrantActor;
    if user.id == 0 {
        return Ok(GrantActor::GlobalToken);
    }
    let hash = presenting_hash
        .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?;
    Ok(GrantActor::Personal {
        user_id: user.id,
        presenting_hash: hash,
    })
}

fn invitation_delete_status(
    result: sakka_db::invitations::AuthorizedDelete,
) -> Result<StatusCode, ApiError> {
    use sakka_db::invitations::AuthorizedDelete;
    match result {
        AuthorizedDelete::Deleted => Ok(StatusCode::NO_CONTENT),
        AuthorizedDelete::Missing => Err(ApiError::not_found("invitation not found")),
        AuthorizedDelete::CredentialRevoked => Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Credential revoked".into(),
        )),
        AuthorizedDelete::AuthorityRevoked => {
            Err(ApiError::forbidden("Invitation authority revoked"))
        }
    }
}

/// `GET /api/invite/:token` (public)
///
/// Returns invitation details for the landing page (no auth required).
/// Only returns non-sensitive fields: role, scope, theme, message, site info.
pub async fn get_public(
    State(state): State<Arc<AppState>>,
    Path(token): Path<String>,
) -> Result<Json<PublicInvitationResponse>, ApiError> {
    let token_hash = sha256_hex(&token);
    let inv = sakka_db::invitations::find_valid(&state.pool, &token_hash)
        .await?
        .ok_or_else(|| ApiError::not_found("invitation not found or expired"))?;

    let site_title = sakka_db::settings::get(&state.pool, sakka_db::settings::SITE_TITLE)
        .await?
        .unwrap_or_default();
    let site_description =
        sakka_db::settings::get(&state.pool, sakka_db::settings::SITE_DESCRIPTION)
            .await?
            .unwrap_or_default();

    Ok(Json(PublicInvitationResponse {
        role: inv.role,
        scope_type: inv.scope_type,
        scope_value: inv.scope_value,
        theme: inv.theme,
        message: inv.message,
        expires_at: inv.expires_at,
        site_title,
        site_description,
    }))
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct PublicInvitationResponse {
    // Raw `invitations.role`/`scope_type` passthrough — not a closed union.
    // Unlike `MySpacePermission.role`, this value is never normalized through
    // an exhaustive enum match: `role` alone spans two disjoint vocabularies
    // (system roles from `create`'s VALID_ROLES, or per-space roles from
    // `create_for_space`'s ceiling check) depending on `scope_type`.
    pub role: String,
    pub scope_type: String,
    pub scope_value: Option<String>,
    pub theme: Option<String>,
    pub message: Option<String>,
    pub expires_at: i64,
    pub site_title: String,
    pub site_description: String,
}

/// `GET /api/admin/invitation-themes`
///
/// Returns all available invitation landing page themes with i18n metadata.
/// This is the single source of truth for theme IDs and display names.
pub async fn list_themes() -> Result<Json<Vec<ThemeResponse>>, ApiError> {
    Ok(Json(
        THEMES
            .iter()
            .map(|t| ThemeResponse {
                id: t.id.to_string(),
                name: t.name.to_string(),
                i18n: t
                    .i18n
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            })
            .collect(),
    ))
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct ThemeResponse {
    pub id: String,
    pub name: String,
    pub i18n: std::collections::HashMap<String, String>,
}

#[cfg(test)]
mod inflight_tests;
#[cfg(test)]
mod inflight_update_tests;
#[cfg(test)]
mod tests;
