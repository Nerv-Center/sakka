use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::api::pagination::clamp_page;
use crate::serve::AppState;
use sakka_auth::sha256_hex;

use super::ApiError;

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
    Query(params): Query<PaginationParams>,
) -> Result<Json<InvitationListResponse>, ApiError> {
    let (limit, offset) = clamp_page(params.limit, params.offset, DEFAULT_PAGE_SIZE, 500);
    let rows = sakka_db::invitations::list(&state.pool, limit, offset).await?;
    let counts = sakka_db::invitations::count_by_status(&state.pool).await?;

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

/// `POST /api/admin/invitations`
///
/// Creates a new invitation. Returns the raw token (shown once — store it).
/// TTL is controlled by the `invite_ttl_hours` runtime setting (default 72 h).
pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<CreateInvitation>,
) -> Result<Json<CreateInvitationResponse>, ApiError> {
    // Validate role
    let role = payload.role.as_deref().unwrap_or("user");
    if !VALID_ROLES.contains(&role) {
        return Err(ApiError::bad_request(format!("Invalid role: '{role}'")));
    }

    // Validate scope
    let scope_type = payload.scope_type.as_deref().unwrap_or("site");
    if !VALID_SCOPES.contains(&scope_type) {
        return Err(ApiError::bad_request(format!(
            "Invalid scope: '{scope_type}'"
        )));
    }
    if scope_type != "site" && payload.scope_value.is_none() {
        return Err(ApiError::bad_request(
            "scope_value required for non-site scopes",
        ));
    }

    // Validate identity type
    if let Some(ref id_type) = payload.identity_type {
        if !VALID_IDENTITY_TYPES.contains(&id_type.as_str()) {
            return Err(ApiError::bad_request(format!(
                "Invalid identity_type: '{id_type}'"
            )));
        }
        if payload.identity_value.is_none() {
            return Err(ApiError::bad_request(
                "identity_value required when identity_type is set",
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

    let ttl_hours = sakka_db::settings::invite_ttl_hours(&state.pool)
        .await
        .unwrap_or(72);
    let ttl_secs = (ttl_hours as i64) * 3600;

    let raw_token = bs58::encode(uuid::Uuid::new_v4().as_bytes()).into_string();
    let token_hash = sha256_hex(&raw_token);

    let expires_at = chrono::Utc::now().timestamp() + ttl_secs;

    sakka_db::invitations::create(
        &state.pool,
        &sakka_db::invitations::CreateParams {
            token_hash: &token_hash,
            email: payload.email.as_deref(),
            role,
            invited_by: Some(auth_user.id).filter(|&id| id != 0),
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
    Path(space): Path<String>,
    Json(payload): Json<CreateInvitation>,
) -> Result<Json<CreateInvitationResponse>, ApiError> {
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
            return Err(ApiError::bad_request(format!(
                "Invalid identity_type: '{id_type}'"
            )));
        }
        if payload.identity_value.is_none() {
            return Err(ApiError::bad_request(
                "identity_value required when identity_type is set",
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
    let default_ttl = sakka_db::settings::invite_ttl_hours(&state.pool)
        .await
        .unwrap_or(72) as i64;
    let ttl_cap = sakka_db::settings::invite_ttl_cap_hours(&state.pool, &space).await;
    let ttl_hours = default_ttl.min(ttl_cap).max(1);
    let ttl_secs = ttl_hours * 3600;

    let raw_token = bs58::encode(uuid::Uuid::new_v4().as_bytes()).into_string();
    let token_hash = sha256_hex(&raw_token);
    let expires_at = chrono::Utc::now().timestamp() + ttl_secs;

    sakka_db::invitations::create(
        &state.pool,
        &sakka_db::invitations::CreateParams {
            token_hash: &token_hash,
            email: payload.email.as_deref(),
            role,
            invited_by: Some(auth_user.id).filter(|&id| id != 0),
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
    let now = chrono::Utc::now().timestamp();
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

    let found = sakka_db::invitations::delete_one(&state.pool, &token_hash).await?;
    if found {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("invitation not found"))
    }
}

/// `DELETE /api/admin/invitations/expired`
///
/// Purges all expired invitations from the database. Admin only.
pub async fn purge_expired(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    sakka_db::invitations::delete_expired(&state.pool).await?;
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
    Json(payload): Json<UpdateInvitation>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let token_hash = &payload.token_hash;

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

    match sakka_db::invitations::update(&state.pool, token_hash, &params).await? {
        Some(row) => Ok(Json(serde_json::to_value(row).unwrap())),
        None => Err(ApiError::not_found("invitation not found")),
    }
}

/// `DELETE /api/admin/invitations/:token_hash`
///
/// Revokes (deletes) a single invitation by its token hash. Admin only.
pub async fn revoke(
    State(state): State<Arc<AppState>>,
    Path(token_hash): Path<String>,
) -> Result<StatusCode, ApiError> {
    let found = sakka_db::invitations::delete_one(&state.pool, &token_hash).await?;
    if found {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("invitation not found"))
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
mod tests {
    use super::*;
    use crate::api::auth::AuthUser;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    fn admin_user(id: i64) -> AuthUser {
        AuthUser {
            id,
            role: "admin".into(),
            username: "admin".into(),
        }
    }

    /// A user with system role `user` (no system privilege).
    fn member_user(id: i64) -> AuthUser {
        AuthUser {
            id,
            role: "user".into(),
            username: "member".into(),
        }
    }

    /// Create a user (system role `user`), grant them `role` in `space`, return id.
    async fn space_member(state: &Arc<AppState>, username: &str, space: &str, role: &str) -> i64 {
        let hash = crate::api::auth_core::hash_password("password12345").unwrap();
        let id = sakka_db::users::create(&state.pool, username, &hash, sakka_db::users::Role::User)
            .await
            .unwrap();
        sakka_db::permissions::set(&state.pool, id, space, role)
            .await
            .unwrap();
        id
    }

    /// Create a real admin user in the DB and return (user_id, AuthUser).
    async fn create_db_admin(state: &Arc<AppState>) -> (i64, AuthUser) {
        let id = sakka_db::users::create(
            &state.pool,
            "admin",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        (id, admin_user(id))
    }

    #[tokio::test]
    async fn test_create_invitation_returns_token() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let (_, auth) = create_db_admin(&state).await;

        let Json(resp) = create(
            State(state.clone()),
            Extension(auth),
            Json(CreateInvitation {
                email: Some("user@example.com".into()),
                role: Some("user".into()),
                identity_type: None,
                identity_value: None,
                scope_type: None,
                scope_value: None,
                max_uses: None,
                theme: None,
                message: None,
            }),
        )
        .await
        .unwrap();

        assert!(!resp.token.is_empty(), "token must be non-empty");
        assert!(!resp.token_hash.is_empty(), "token_hash must be non-empty");
        assert!(resp.expires_at > 0, "expires_at must be positive");
    }

    // test_create_requires_admin removed — admin gate moved to enforce_policy
    // middleware (Admin label); covered by admin_routes_reject_viewer/author.

    #[tokio::test]
    async fn test_create_rejects_invalid_role() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = create(
            State(state),
            Extension(admin_user(1)),
            Json(CreateInvitation {
                email: None,
                role: Some("superuser".into()),
                identity_type: None,
                identity_value: None,
                scope_type: None,
                scope_value: None,
                max_uses: None,
                theme: None,
                message: None,
            }),
        )
        .await
        .err()
        .expect("should be rejected");

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_create_rejects_invalid_theme() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = create(
            State(state),
            Extension(admin_user(1)),
            Json(CreateInvitation {
                email: None,
                role: None,
                identity_type: None,
                identity_value: None,
                scope_type: None,
                scope_value: None,
                max_uses: None,
                theme: Some("nonexistent".into()),
                message: None,
            }),
        )
        .await
        .err()
        .expect("should be rejected");

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_list_returns_created_invitations() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let (_, auth) = create_db_admin(&state).await;

        // Create two invitations
        for email in ["a@b.com", "c@d.com"] {
            let _ = create(
                State(state.clone()),
                Extension(auth.clone()),
                Json(CreateInvitation {
                    email: Some(email.into()),
                    role: None,
                    identity_type: None,
                    identity_value: None,
                    scope_type: None,
                    scope_value: None,
                    max_uses: None,
                    theme: None,
                    message: None,
                }),
            )
            .await
            .unwrap();
        }

        let Json(resp) = list(
            State(state),
            Query(PaginationParams {
                limit: None,
                offset: None,
            }),
        )
        .await
        .unwrap();

        assert_eq!(resp.invitations.len(), 2);
        assert_eq!(resp.counts.active, 2);
    }

    #[tokio::test]
    async fn test_revoke_deletes_invitation() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let (_, auth) = create_db_admin(&state).await;

        let Json(created) = create(
            State(state.clone()),
            Extension(auth.clone()),
            Json(CreateInvitation {
                email: Some("revoke@test.com".into()),
                role: None,
                identity_type: None,
                identity_value: None,
                scope_type: None,
                scope_value: None,
                max_uses: None,
                theme: None,
                message: None,
            }),
        )
        .await
        .unwrap();

        // Revoke it
        let status = revoke(State(state.clone()), Path(created.token_hash.clone()))
            .await
            .unwrap();
        assert_eq!(status, StatusCode::NO_CONTENT);

        // List should now be empty
        let Json(resp) = list(
            State(state),
            Query(PaginationParams {
                limit: None,
                offset: None,
            }),
        )
        .await
        .unwrap();
        assert_eq!(resp.invitations.len(), 0);
    }

    #[tokio::test]
    async fn test_revoke_nonexistent_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = revoke(State(state), Path("nonexistent_hash".into()))
            .await
            .err()
            .expect("should be rejected");

        assert_eq!(err.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_create_rejects_scope_without_value() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = create(
            State(state),
            Extension(admin_user(1)),
            Json(CreateInvitation {
                email: None,
                role: None,
                identity_type: None,
                identity_value: None,
                scope_type: Some("space".into()),
                scope_value: None,
                max_uses: None,
                theme: None,
                message: None,
            }),
        )
        .await
        .err()
        .expect("should be rejected");

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_create_rejects_identity_type_without_value() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = create(
            State(state),
            Extension(admin_user(1)),
            Json(CreateInvitation {
                email: None,
                role: None,
                identity_type: Some("email".into()),
                identity_value: None,
                scope_type: None,
                scope_value: None,
                max_uses: None,
                theme: None,
                message: None,
            }),
        )
        .await
        .err()
        .expect("should be rejected");

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn space_create_forces_scope_to_path_ignoring_client_value() {
        // SECURITY §12.1 — IDOR: a space-admin of "tech" passes scope_value="cooking";
        // the server must overwrite it with the path "tech".
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sa = space_member(&state, "sa", "tech", "space-admin").await;

        let Json(resp) = create_for_space(
            State(state.clone()),
            Extension(member_user(sa)),
            Path("tech".to_string()),
            Json(CreateInvitation {
                email: None,
                role: Some("author".into()),
                identity_type: None,
                identity_value: None,
                scope_type: Some("space".into()),
                scope_value: Some("cooking".into()), // attacker tries another space
                max_uses: None,
                theme: None,
                message: None,
            }),
        )
        .await
        .expect("space-admin within ceiling should succeed");

        // Read the persisted invite back: scope must be the path, not "cooking".
        let inv = sakka_db::invitations::find_valid(&state.pool, &resp.token_hash)
            .await
            .unwrap()
            .expect("invite exists");
        assert_eq!(inv.scope_type, "space");
        assert_eq!(
            inv.scope_value.as_deref(),
            Some("tech"),
            "scope_value MUST be forced to the path space, not the client value"
        );
    }

    #[tokio::test]
    async fn space_create_rejects_system_role() {
        // SECURITY §12.2 — privilege escalation: a space-admin must not mint an
        // invite carrying a system role (admin/user).
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sa = space_member(&state, "sa", "tech", "space-admin").await;

        for sys_role in ["admin", "user"] {
            let err = create_for_space(
                State(state.clone()),
                Extension(member_user(sa)),
                Path("tech".to_string()),
                Json(CreateInvitation {
                    email: None,
                    role: Some(sys_role.into()),
                    identity_type: None,
                    identity_value: None,
                    scope_type: None,
                    scope_value: None,
                    max_uses: None,
                    theme: None,
                    message: None,
                }),
            )
            .await
            .err()
            .expect("system role must be rejected");
            assert_eq!(
                err.0,
                StatusCode::FORBIDDEN,
                "system role '{sys_role}' must be 403"
            );
        }
    }

    #[tokio::test]
    async fn space_create_rejects_role_above_default_ceiling() {
        // SECURITY §12.2 — default ceiling is editor; space-admin invite is rejected.
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sa = space_member(&state, "sa", "tech", "space-admin").await;

        let err = create_for_space(
            State(state.clone()),
            Extension(member_user(sa)),
            Path("tech".to_string()),
            Json(CreateInvitation {
                email: None,
                role: Some("space-admin".into()),
                identity_type: None,
                identity_value: None,
                scope_type: None,
                scope_value: None,
                max_uses: None,
                theme: None,
                message: None,
            }),
        )
        .await
        .err()
        .expect("space-admin role above editor ceiling must be rejected");
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn space_create_allows_role_at_raised_ceiling() {
        // An instance admin raises tech's ceiling to space-admin; now it's allowed.
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sa = space_member(&state, "sa", "tech", "space-admin").await;
        sakka_db::settings::set(
            &state.pool,
            &sakka_db::settings::space_invite_key("tech", "role_ceiling"),
            "space-admin",
        )
        .await
        .unwrap();

        let Json(resp) = create_for_space(
            State(state.clone()),
            Extension(member_user(sa)),
            Path("tech".to_string()),
            Json(CreateInvitation {
                email: None,
                role: Some("space-admin".into()),
                identity_type: None,
                identity_value: None,
                scope_type: None,
                scope_value: None,
                max_uses: None,
                theme: None,
                message: None,
            }),
        )
        .await
        .expect("at raised ceiling, space-admin invite succeeds");
        let inv = sakka_db::invitations::find_valid(&state.pool, &resp.token_hash)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(inv.role, "space-admin");
    }

    #[tokio::test]
    async fn space_create_writes_audit_row() {
        // SECURITY Pillar 2 — creation is logged with creator, space, role, target.
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sa = space_member(&state, "sa", "tech", "space-admin").await;

        let _ = create_for_space(
            State(state.clone()),
            Extension(member_user(sa)),
            Path("tech".to_string()),
            Json(CreateInvitation {
                email: Some("invitee@example.com".into()),
                role: Some("author".into()),
                identity_type: None,
                identity_value: None,
                scope_type: None,
                scope_value: None,
                max_uses: None,
                theme: None,
                message: Some("welcome".into()),
            }),
        )
        .await
        .expect("create ok");

        let rows = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
        let entry = rows
            .iter()
            .find(|r| r.action == sakka_db::audit::actions::INVITE_CREATE)
            .expect("an invite.create audit row must exist");
        assert_eq!(entry.user_id, Some(sa), "creator recorded");
        assert_eq!(entry.resource_type.as_deref(), Some("invitation"));
        let detail = entry.detail.as_deref().unwrap_or("");
        assert!(detail.contains("tech"), "detail names the space: {detail}");
        assert!(detail.contains("author"), "detail names the role: {detail}");
        assert!(
            detail.contains("invitee@example.com"),
            "detail names the target: {detail}"
        );
    }

    #[tokio::test]
    async fn space_create_clamps_max_uses_and_ttl_to_caps() {
        // SECURITY §12.3 — caps bound the blast radius.
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sa = space_member(&state, "sa", "tech", "space-admin").await;
        // Tight caps: max 3 uses, 24h TTL.
        sakka_db::settings::set(&state.pool, sakka_db::settings::INVITE_MAX_USES_CAP, "3")
            .await
            .unwrap();
        sakka_db::settings::set(&state.pool, sakka_db::settings::INVITE_TTL_CAP_HOURS, "24")
            .await
            .unwrap();

        let before = chrono::Utc::now().timestamp();
        let Json(resp) = create_for_space(
            State(state.clone()),
            Extension(member_user(sa)),
            Path("tech".to_string()),
            Json(CreateInvitation {
                email: None,
                role: Some("author".into()),
                identity_type: None,
                identity_value: None,
                scope_type: None,
                scope_value: None,
                max_uses: Some(9999), // way over the cap
                theme: None,
                message: None,
            }),
        )
        .await
        .expect("succeeds but clamped");

        let inv = sakka_db::invitations::find_valid(&state.pool, &resp.token_hash)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(inv.max_uses, 3, "max_uses clamped down to the cap");
        // expires_at must be within ~24h (cap), not the default 72h.
        let ttl = resp.expires_at - before;
        assert!(
            ttl <= 24 * 3600 + 5,
            "TTL clamped to the 24h cap, got {ttl}s"
        );
        assert!(ttl > 23 * 3600, "TTL should be near the cap, got {ttl}s");
    }

    #[tokio::test]
    async fn space_list_returns_only_this_space() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // One tech invite, one cooking invite (created directly in DB).
        sakka_db::invitations::create(
            &state.pool,
            &sakka_db::invitations::CreateParams {
                token_hash: "tech_inv",
                email: None,
                role: "author",
                invited_by: None,
                ttl_secs: 3600,
                identity_type: None,
                identity_value: None,
                scope_type: "space",
                scope_value: Some("tech"),
                max_uses: 1,
                theme: None,
                message: None,
            },
        )
        .await
        .unwrap();
        sakka_db::invitations::create(
            &state.pool,
            &sakka_db::invitations::CreateParams {
                token_hash: "cook_inv",
                email: None,
                role: "author",
                invited_by: None,
                ttl_secs: 3600,
                identity_type: None,
                identity_value: None,
                scope_type: "space",
                scope_value: Some("cooking"),
                max_uses: 1,
                theme: None,
                message: None,
            },
        )
        .await
        .unwrap();

        let Json(resp) = list_for_space(
            State(state.clone()),
            Path("tech".to_string()),
            Query(PaginationParams {
                limit: None,
                offset: None,
            }),
        )
        .await
        .expect("space-admin can list own space");

        assert_eq!(resp.invitations.len(), 1, "only the tech invite");
        assert_eq!(resp.invitations[0].token_hash, "tech_inv");
    }

    // space_list_rejected_for_other_space_admin previously tested the handler-level
    // require_space_admin gate. That gate now lives in the enforce_policy middleware
    // (SpaceAdmin). Cross-space rejection is covered by the rbac_http_test suite.

    #[tokio::test]
    async fn space_revoke_deletes_own_space_invite() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        sakka_db::invitations::create(
            &state.pool,
            &sakka_db::invitations::CreateParams {
                token_hash: "tech_del",
                email: None,
                role: "author",
                invited_by: None,
                ttl_secs: 3600,
                identity_type: None,
                identity_value: None,
                scope_type: "space",
                scope_value: Some("tech"),
                max_uses: 1,
                theme: None,
                message: None,
            },
        )
        .await
        .unwrap();

        let status = revoke_for_space(
            State(state.clone()),
            Path(("tech".to_string(), "tech_del".to_string())),
        )
        .await
        .expect("revoke own-space invite");
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(
            sakka_db::invitations::find_valid(&state.pool, "tech_del")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn instance_list_includes_redeemers() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let (admin_id, auth) = create_db_admin(&state).await;

        // Create an invite and record a redemption against it.
        let Json(created) = create(
            State(state.clone()),
            Extension(auth.clone()),
            Json(CreateInvitation {
                email: None,
                role: None,
                identity_type: None,
                identity_value: None,
                scope_type: None,
                scope_value: None,
                max_uses: Some(5),
                theme: None,
                message: None,
            }),
        )
        .await
        .unwrap();
        sakka_db::invitations::record_redemption(&state.pool, &created.token_hash, admin_id, None)
            .await
            .unwrap();

        let Json(resp) = list(
            State(state),
            Query(PaginationParams {
                limit: None,
                offset: None,
            }),
        )
        .await
        .unwrap();

        let entry = resp
            .invitations
            .iter()
            .find(|i| i.token_hash == created.token_hash)
            .unwrap();
        assert_eq!(
            entry.redeemers.len(),
            1,
            "redeemed-by populated for oversight"
        );
        assert_eq!(entry.redeemers[0].username, "admin");
    }

    #[tokio::test]
    async fn space_revoke_refuses_cross_space_invite() {
        // SECURITY §12.4 — revoking a "cooking"-scoped invite via the "tech" path
        // returns 404 (scope mismatch, handler-level IDOR protection).
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        sakka_db::invitations::create(
            &state.pool,
            &sakka_db::invitations::CreateParams {
                token_hash: "cook_del",
                email: None,
                role: "author",
                invited_by: None,
                ttl_secs: 3600,
                identity_type: None,
                identity_value: None,
                scope_type: "space",
                scope_value: Some("cooking"),
                max_uses: 1,
                theme: None,
                message: None,
            },
        )
        .await
        .unwrap();

        let err = revoke_for_space(
            State(state.clone()),
            Path(("tech".to_string(), "cook_del".to_string())),
        )
        .await
        .err()
        .expect("must refuse cross-space revoke");
        assert_eq!(
            err.0,
            StatusCode::NOT_FOUND,
            "out-of-scope invite is 404, not revealed"
        );
        // The cooking invite must still exist.
        assert!(
            sakka_db::invitations::find_valid(&state.pool, "cook_del")
                .await
                .unwrap()
                .is_some()
        );
    }

    // ── pagination clamp (negative limit must not disable the cap) ─────────
    //
    // `?limit=-1` must clamp to the floor (1), not fall through to SQLite's
    // negative-LIMIT-means-unbounded behavior.

    #[tokio::test]
    async fn instance_list_clamps_negative_limit() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        for i in 0..5u8 {
            sakka_db::invitations::create(
                &state.pool,
                &sakka_db::invitations::CreateParams {
                    token_hash: &format!("inst_inv_{i}"),
                    email: None,
                    role: "author",
                    invited_by: None,
                    ttl_secs: 3600,
                    identity_type: None,
                    identity_value: None,
                    scope_type: "site",
                    scope_value: None,
                    max_uses: 1,
                    theme: None,
                    message: None,
                },
            )
            .await
            .unwrap();
        }

        let Json(resp) = list(
            State(state),
            Query(PaginationParams {
                limit: Some(-1),
                offset: Some(-1),
            }),
        )
        .await
        .unwrap();

        assert_eq!(
            resp.invitations.len(),
            1,
            "negative limit must clamp to the floor (1), not disable the cap"
        );
        // Unlike list_for_space's page-scoped counts, this handler's `counts`
        // comes from count_by_status() — an independent COUNT(*) over the
        // whole table, no LIMIT. It must report the true totals regardless
        // of how the page itself got clamped.
        assert_eq!(
            resp.counts.active, 5,
            "counts is a page-independent aggregate and must report the true total"
        );
        assert_eq!(resp.counts.used, 0);
        assert_eq!(resp.counts.expired, 0);
    }

    #[tokio::test]
    async fn space_list_clamps_negative_limit() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        for i in 0..5u8 {
            sakka_db::invitations::create(
                &state.pool,
                &sakka_db::invitations::CreateParams {
                    token_hash: &format!("space_inv_{i}"),
                    email: None,
                    role: "author",
                    invited_by: None,
                    ttl_secs: 3600,
                    identity_type: None,
                    identity_value: None,
                    scope_type: "space",
                    scope_value: Some("tech"),
                    max_uses: 1,
                    theme: None,
                    message: None,
                },
            )
            .await
            .unwrap();
        }

        let Json(resp) = list_for_space(
            State(state),
            Path("tech".to_string()),
            Query(PaginationParams {
                limit: Some(-1),
                offset: Some(-1),
            }),
        )
        .await
        .unwrap();

        assert_eq!(
            resp.invitations.len(),
            1,
            "negative limit must clamp to the floor (1), not disable the cap"
        );
    }
}
