use super::{Pool, q};
use anyhow::Result;
use sakka_auth::{
    NetworkZone,
    mac::{MacDecision, MfaRequirement},
};

pub mod administration;

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct InvitationRow {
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
}

/// Parameters for creating an invitation.
pub struct CreateParams<'a> {
    pub token_hash: &'a str,
    pub email: Option<&'a str>,
    pub role: &'a str,
    pub invited_by: Option<i64>,
    pub ttl_secs: i64,
    pub identity_type: Option<&'a str>,
    pub identity_value: Option<&'a str>,
    pub scope_type: &'a str,
    pub scope_value: Option<&'a str>,
    pub max_uses: i64,
    pub theme: Option<&'a str>,
    pub message: Option<&'a str>,
}

/// Create an invitation. `token_hash` must be hex(sha256(raw_token)).
pub async fn create(pool: &Pool, p: &CreateParams<'_>) -> Result<()> {
    let mut tx = pool.begin().await?;
    insert(&mut tx, p).await?;
    tx.commit().await?;
    Ok(())
}

/// Create an invitation only while its credential and current scope authority
/// remain valid. Both checks share the grant transaction with insertion.
pub async fn create_if_authorized(
    pool: &Pool,
    p: &CreateParams<'_>,
    actor: crate::grant_authority::GrantActor<'_>,
) -> Result<crate::grant_authority::GrantStatus> {
    use crate::grant_authority::GrantStatus;
    let scope_space = if p.scope_type == "site" {
        None
    } else {
        match p
            .scope_value
            .and_then(|value| value.split('/').next())
            .filter(|s| !s.is_empty())
        {
            Some(space) => Some(space),
            None => return Ok(GrantStatus::AuthorityRevoked),
        }
    };
    let mut tx = crate::begin_write(pool).await?;
    let status = crate::grant_authority::current(&mut tx, actor, scope_space).await?;
    if status != GrantStatus::Current {
        return Ok(status);
    }
    insert(&mut tx, p).await?;
    tx.commit().await?;
    Ok(GrantStatus::Current)
}

async fn insert(tx: &mut sqlx::Transaction<'_, crate::Db>, p: &CreateParams<'_>) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    let expires_at = now + p.ttl_secs;

    sqlx::query(crate::sq(
        "INSERT INTO invitations
         (token_hash, email, role, invited_by, created_at, expires_at,
          identity_type, identity_value, scope_type, scope_value,
          max_uses, use_count, theme, message)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 0, $12, $13)",
    ))
    .bind(p.token_hash)
    .bind(p.email)
    .bind(p.role)
    .bind(p.invited_by)
    .bind(now)
    .bind(expires_at)
    .bind(p.identity_type)
    .bind(p.identity_value)
    .bind(p.scope_type)
    .bind(p.scope_value)
    .bind(p.max_uses)
    .bind(p.theme)
    .bind(p.message)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

/// Find an invitation that is valid: not expired, not fully used.
/// For multi-use tokens, checks `use_count < max_uses` instead of `used_at IS NULL`.
pub async fn find_valid(pool: &Pool, token_hash: &str) -> Result<Option<InvitationRow>> {
    let now = sakka_content::dates::now_seconds();

    let row = sqlx::query_as::<_, InvitationRow>(crate::sq(
        "SELECT * FROM invitations
         WHERE token_hash = $1
           AND use_count < max_uses
           AND expires_at > $2",
    ))
    .bind(token_hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row)
}

/// Atomically claim one use of an invitation.
/// For single-use (max_uses=1): sets used_at and increments use_count.
/// For multi-use: increments use_count, sets used_at only when fully consumed.
///
/// Returns `Some(row)` if valid and successfully claimed, `None` otherwise.
pub async fn claim(pool: &Pool, token_hash: &str) -> Result<Option<InvitationRow>> {
    let now = sakka_content::dates::now_seconds();

    let row = sqlx::query_as::<_, InvitationRow>(crate::sq(
        "UPDATE invitations
         SET use_count = use_count + 1,
             used_at = CASE
               WHEN use_count + 1 >= max_uses THEN $1
               ELSE used_at
             END
         WHERE token_hash = $2
           AND use_count < max_uses
           AND expires_at > $3
         RETURNING *",
    ))
    .bind(now)
    .bind(token_hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row)
}

/// Outcome of invitation redemption after checking current network policy.
#[derive(Debug)]
pub enum InvitationAdmission {
    Created(i64, InvitationRow),
    Invalid,
    ZoneDenied,
    MfaRequired,
}

/// Atomically claim an invitation and create the user who redeems it.
///
/// The current network rule, claim, user row, optional space grant, redemption
/// record, and audit entry share one transaction. A rejected policy or later
/// write failure leaves the invitation unconsumed. The role must still match
/// the caller's preflight check, so a concurrent role change cannot bypass
/// signup restrictions.
pub async fn claim_and_create_user(
    pool: &Pool,
    token_hash: &str,
    expected_role: &str,
    username: &str,
    password_hash: &str,
    force_admin: bool,
    ip_addr: Option<&str>,
    zone: NetworkZone,
) -> Result<InvitationAdmission> {
    let mut tx = crate::begin_write(pool).await?;
    if crate::users::registration_policy_row_in(&mut tx)
        .await?
        .is_none()
    {
        anyhow::bail!("registration policy lock row is missing");
    }
    let system_role = if force_admin || expected_role == "admin" {
        "admin"
    } else {
        "user"
    };
    match crate::users::role_mac_decision_in(&mut tx, system_role, zone).await? {
        MacDecision::Deny => return Ok(InvitationAdmission::ZoneDenied),
        MacDecision::Allow(MfaRequirement::Required) => {
            return Ok(InvitationAdmission::MfaRequired);
        }
        MacDecision::Allow(_) => {}
    }

    let now = sakka_content::dates::now_seconds();
    let invitation = sqlx::query_as::<_, InvitationRow>(crate::sq(
        "UPDATE invitations
         SET use_count = use_count + 1,
             used_at = CASE
               WHEN use_count + 1 >= max_uses THEN $1
               ELSE used_at
             END
         WHERE token_hash = $2
           AND use_count < max_uses
           AND expires_at > $3
           AND role = $4
         RETURNING *",
    ))
    .bind(now)
    .bind(token_hash)
    .bind(now)
    .bind(expected_role)
    .fetch_optional(&mut **tx)
    .await?;

    let Some(invitation) = invitation else {
        return Ok(InvitationAdmission::Invalid);
    };

    let user_id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO users (username, password_hash, role, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING id",
    ))
    .bind(username)
    .bind(password_hash)
    .bind(system_role)
    .bind(now)
    .bind(now)
    .fetch_one(&mut **tx)
    .await?;

    if invitation.scope_type == "space"
        && let Some(ref space_slug) = invitation.scope_value
        && matches!(
            invitation.role.as_str(),
            "reader" | "author" | "editor" | "space-admin"
        )
    {
        sqlx::query(crate::sq(
            "INSERT INTO space_permissions (user_id, space_slug, role)
             VALUES ($1, $2, $3)
             ON CONFLICT(user_id, space_slug) DO UPDATE SET role = excluded.role",
        ))
        .bind(user_id)
        .bind(space_slug)
        .bind(&invitation.role)
        .execute(&mut **tx)
        .await?;
    }

    sqlx::query(crate::sq(
        "INSERT INTO invite_redemptions (token_hash, user_id, redeemed_at, ip_addr)
         VALUES ($1, $2, $3, $4)",
    ))
    .bind(token_hash)
    .bind(user_id)
    .bind(now)
    .bind(ip_addr)
    .execute(&mut **tx)
    .await?;

    let detail = serde_json::json!({
        "scope_type": invitation.scope_type,
        "scope_value": invitation.scope_value,
        "role": invitation.role,
    })
    .to_string();
    let audit_scope = crate::audit::visibility::scope_key(
        &mut tx,
        "invite.redeem",
        Some("invitation"),
        Some(token_hash),
        Some(&detail),
    )
    .await?;
    sqlx::query(crate::sq(
        "INSERT INTO audit_log
         (user_id, action, resource_type, resource_id, detail, ip_addr, created_at, scope_key)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    ))
    .bind(Some(user_id))
    .bind("invite.redeem")
    .bind("invitation")
    .bind(token_hash)
    .bind(detail)
    .bind(ip_addr)
    .bind(now)
    .bind(audit_scope)
    .execute(&mut **tx)
    .await?;

    tx.commit().await?;
    Ok(InvitationAdmission::Created(user_id, invitation))
}

/// Find a valid invitation by identity (for identity-based invitations).
/// Used during registration to match an incoming identity against pending invitations.
pub async fn find_by_identity(
    pool: &Pool,
    identity_type: &str,
    identity_value: &str,
) -> Result<Option<InvitationRow>> {
    let now = sakka_content::dates::now_seconds();

    let row = sqlx::query_as::<_, InvitationRow>(crate::sq(
        "SELECT * FROM invitations
         WHERE identity_type = $1
           AND identity_value = $2
           AND use_count < max_uses
           AND expires_at > $3
         LIMIT 1",
    ))
    .bind(identity_type)
    .bind(identity_value)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row)
}

/// Parameters for updating an existing invitation. All fields optional.
pub struct UpdateParams {
    pub role: Option<String>,
    pub scope_type: Option<String>,
    pub scope_value: Option<String>,
    pub max_uses: Option<i64>,
    pub theme: Option<String>,
    pub message: Option<String>,
}

/// Result of an invitation update checked against the presenting credential.
pub enum AuthorizedUpdate {
    Updated(InvitationRow),
    Missing,
    CredentialRevoked,
    AuthorityRevoked,
}

/// Update only while the actor can administer both the stored and requested
/// scopes. The final authority check and row change share one write transaction.
pub async fn update_authorized(
    pool: &Pool,
    token_hash: &str,
    p: &UpdateParams,
    actor: crate::grant_authority::GrantActor<'_>,
) -> Result<AuthorizedUpdate> {
    use crate::grant_authority::GrantStatus;

    // Read only to identify which space rows to lock before the invitation.
    // The locked invitation below must still have this scope before update.
    let Some(hint) = find_by_token_hash(pool, token_hash).await? else {
        return Ok(AuthorizedUpdate::Missing);
    };
    let requested_type = p.scope_type.as_deref().unwrap_or(&hint.scope_type);
    let requested_value = p.scope_value.as_deref().or(hint.scope_value.as_deref());
    let Some(mut spaces) = invitation_scope_spaces(
        &hint.scope_type,
        hint.scope_value.as_deref(),
        requested_type,
        requested_value,
    ) else {
        return Ok(AuthorizedUpdate::AuthorityRevoked);
    };
    spaces.sort_unstable();
    spaces.dedup();

    let mut tx = crate::begin_write(pool).await?;
    match crate::grant_authority::current(&mut tx, actor, None).await? {
        GrantStatus::CredentialRevoked => return Ok(AuthorizedUpdate::CredentialRevoked),
        GrantStatus::AuthorityRevoked => return Ok(AuthorizedUpdate::AuthorityRevoked),
        GrantStatus::Current => {}
    }
    for space in spaces {
        match crate::grant_authority::current(&mut tx, actor, Some(space)).await? {
            GrantStatus::CredentialRevoked => return Ok(AuthorizedUpdate::CredentialRevoked),
            GrantStatus::AuthorityRevoked => return Ok(AuthorizedUpdate::AuthorityRevoked),
            GrantStatus::Current => {}
        }
    }
    let Some(stored) = find_by_token_hash_for_update(&mut tx, token_hash).await? else {
        return Ok(AuthorizedUpdate::Missing);
    };
    if stored.scope_type != hint.scope_type || stored.scope_value != hint.scope_value {
        return Ok(AuthorizedUpdate::AuthorityRevoked);
    }
    let row = update_in(&mut tx, token_hash, p).await?;
    tx.commit().await?;
    Ok(match row {
        Some(row) => AuthorizedUpdate::Updated(row),
        None => AuthorizedUpdate::Missing,
    })
}

fn invitation_scope_spaces<'a>(
    stored_type: &str,
    stored_value: Option<&'a str>,
    requested_type: &str,
    requested_value: Option<&'a str>,
) -> Option<Vec<&'a str>> {
    fn space<'a>(scope_type: &str, value: Option<&'a str>) -> Option<Option<&'a str>> {
        if scope_type == "site" {
            return Some(None);
        }
        value
            .and_then(|value| value.split('/').next())
            .filter(|space| !space.is_empty())
            .map(Some)
    }
    let mut spaces = Vec::new();
    if let Some(space) = space(stored_type, stored_value)? {
        spaces.push(space);
    }
    if let Some(space) = space(requested_type, requested_value)? {
        spaces.push(space);
    }
    Some(spaces)
}

/// Update an existing invitation. Only non-None fields are changed.
/// Returns the updated row, or None if the invitation doesn't exist.
pub async fn update(
    pool: &Pool,
    token_hash: &str,
    p: &UpdateParams,
) -> Result<Option<InvitationRow>> {
    let mut tx = crate::begin_write(pool).await?;
    let row = update_in(&mut tx, token_hash, p).await?;
    tx.commit().await?;
    Ok(row)
}

async fn update_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    token_hash: &str,
    p: &UpdateParams,
) -> Result<Option<InvitationRow>> {
    if p.role.is_none()
        && p.scope_type.is_none()
        && p.scope_value.is_none()
        && p.max_uses.is_none()
        && p.theme.is_none()
        && p.message.is_none()
    {
        return find_by_token_hash_in(tx, token_hash).await;
    }

    Ok(sqlx::query_as::<_, InvitationRow>(crate::sq(
        "UPDATE invitations SET
         role=COALESCE($1,role), scope_type=COALESCE($2,scope_type),
         scope_value=COALESCE($3,scope_value), max_uses=COALESCE($4,max_uses),
         theme=COALESCE($5,theme), message=COALESCE($6,message)
         WHERE token_hash=$7 RETURNING *",
    ))
    .bind(&p.role)
    .bind(&p.scope_type)
    .bind(&p.scope_value)
    .bind(p.max_uses)
    .bind(&p.theme)
    .bind(&p.message)
    .bind(token_hash)
    .fetch_optional(&mut **tx)
    .await?)
}

/// Fetch one invitation by its token hash, regardless of status (used or
/// expired rows included). Unlike [`find_valid`], this does no validity
/// filtering — it is the read path for ownership checks and revoke, where the
/// row must be found whatever its state. An indexed point lookup on the
/// `token_hash` primary key, so it stays O(1) no matter how many invitations
/// a scope has accumulated.
pub async fn find_by_token_hash(pool: &Pool, token_hash: &str) -> Result<Option<InvitationRow>> {
    let row = sqlx::query_as::<_, InvitationRow>(crate::sq(
        "SELECT * FROM invitations WHERE token_hash = $1",
    ))
    .bind(token_hash)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

async fn find_by_token_hash_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    token_hash: &str,
) -> Result<Option<InvitationRow>> {
    let row = sqlx::query_as::<_, InvitationRow>(crate::sq(
        "SELECT * FROM invitations WHERE token_hash = $1",
    ))
    .bind(token_hash)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row)
}

async fn find_by_token_hash_for_update(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    token_hash: &str,
) -> Result<Option<InvitationRow>> {
    #[cfg(feature = "postgres")]
    let sql = "SELECT * FROM invitations WHERE token_hash = $1 FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT * FROM invitations WHERE token_hash = $1";
    Ok(sqlx::query_as::<_, InvitationRow>(crate::sq(sql))
        .bind(token_hash)
        .fetch_optional(&mut **tx)
        .await?)
}

/// Delete a single invitation by its token hash (revoke). Returns true if it existed.
pub async fn delete_one(pool: &Pool, token_hash: &str) -> Result<bool> {
    let result = sqlx::query(crate::sq("DELETE FROM invitations WHERE token_hash = $1"))
        .bind(token_hash)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// Outcome of deleting an invitation under current site or space authority.
pub enum AuthorizedDelete {
    Deleted,
    Missing,
    CredentialRevoked,
    AuthorityRevoked,
}

/// Revoke an invitation while holding the current credential and relevant
/// space authority through the delete. A space endpoint supplies its exact
/// scope; the site endpoint requires administrator authority as well as any
/// stored space scope. The initial read is only a lock-order hint: the locked
/// row must still have the same scope before deletion.
pub async fn delete_one_authorized(
    pool: &Pool,
    token_hash: &str,
    actor: crate::grant_authority::GrantActor<'_>,
    required_space: Option<&str>,
) -> Result<AuthorizedDelete> {
    use crate::grant_authority::GrantStatus;

    let Some(hint) = find_by_token_hash(pool, token_hash).await? else {
        return Ok(AuthorizedDelete::Missing);
    };
    let scoped_space = if hint.scope_type == "site" {
        None
    } else {
        let Some(space) = hint
            .scope_value
            .as_deref()
            .and_then(|value| value.split('/').next())
            .filter(|space| !space.is_empty())
        else {
            return Ok(AuthorizedDelete::AuthorityRevoked);
        };
        Some(space)
    };
    if let Some(required) = required_space
        && (hint.scope_type != "space" || hint.scope_value.as_deref() != Some(required))
    {
        return Ok(AuthorizedDelete::Missing);
    }

    let mut tx = crate::begin_write(pool).await?;
    if required_space.is_none() {
        match crate::grant_authority::current(&mut tx, actor, None).await? {
            GrantStatus::Current => {}
            GrantStatus::CredentialRevoked => return Ok(AuthorizedDelete::CredentialRevoked),
            GrantStatus::AuthorityRevoked => return Ok(AuthorizedDelete::AuthorityRevoked),
        }
    }
    if let Some(space) = required_space.or(scoped_space) {
        match crate::grant_authority::current(&mut tx, actor, Some(space)).await? {
            GrantStatus::Current => {}
            GrantStatus::CredentialRevoked => return Ok(AuthorizedDelete::CredentialRevoked),
            GrantStatus::AuthorityRevoked => return Ok(AuthorizedDelete::AuthorityRevoked),
        }
    }
    let Some(locked) = find_by_token_hash_for_update(&mut tx, token_hash).await? else {
        return Ok(AuthorizedDelete::Missing);
    };
    if locked.scope_type != hint.scope_type || locked.scope_value != hint.scope_value {
        return Ok(if required_space.is_some() {
            AuthorizedDelete::Missing
        } else {
            AuthorizedDelete::AuthorityRevoked
        });
    }
    let removed = sqlx::query(crate::sq("DELETE FROM invitations WHERE token_hash = $1"))
        .bind(token_hash)
        .execute(&mut **tx)
        .await?
        .rows_affected()
        != 0;
    tx.commit().await?;
    Ok(if removed {
        AuthorizedDelete::Deleted
    } else {
        AuthorizedDelete::Missing
    })
}

/// Purge expired invitations only while the presenting site administrator's
/// credential and role remain current through the bulk delete.
pub async fn delete_expired_authorized(
    pool: &Pool,
    actor: crate::grant_authority::GrantActor<'_>,
) -> Result<crate::grant_authority::GrantStatus> {
    use crate::grant_authority::GrantStatus;

    let mut tx = crate::begin_write(pool).await?;
    match crate::grant_authority::current(&mut tx, actor, None).await? {
        GrantStatus::Current => {}
        denied => return Ok(denied),
    }
    let now = sakka_content::dates::now_seconds();
    sqlx::query(crate::sq("DELETE FROM invitations WHERE expires_at <= $1"))
        .bind(now)
        .execute(&mut **tx)
        .await?;
    tx.commit().await?;
    Ok(GrantStatus::Current)
}

pub async fn delete_expired(pool: &Pool) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query(crate::sq("DELETE FROM invitations WHERE expires_at <= $1"))
        .bind(now)
        .execute(pool)
        .await?;
    Ok(())
}

/// List invitations (for the admin UI) with pagination.
pub async fn list(pool: &Pool, limit: i64, offset: i64) -> Result<Vec<InvitationRow>> {
    let rows = sqlx::query_as::<_, InvitationRow>(crate::sq(
        "SELECT * FROM invitations ORDER BY created_at DESC LIMIT $1 OFFSET $2",
    ))
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// List invitations restricted to one scope (e.g. scope_type="space",
/// scope_value="tech"), newest first, with pagination. Powers the space-scoped
/// invitation surface so a space-admin only ever sees their own space's invites.
pub async fn list_for_scope(
    pool: &Pool,
    scope_type: &str,
    scope_value: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<InvitationRow>> {
    let rows = sqlx::query_as::<_, InvitationRow>(crate::sq(
        "SELECT * FROM invitations
            WHERE scope_type = $1 AND scope_value = $2
            ORDER BY created_at DESC
            LIMIT $3 OFFSET $4",
    ))
    .bind(scope_type)
    .bind(scope_value)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Count invitations by status for the admin summary.
pub async fn count_by_status(pool: &Pool) -> Result<StatusCounts> {
    let now = sakka_content::dates::now_seconds();

    let row = sqlx::query_as::<_, StatusCounts>(
        crate::sq("SELECT
           COALESCE(SUM(CASE WHEN use_count < max_uses AND expires_at > $1 THEN 1 ELSE 0 END), 0) AS active,
           COALESCE(SUM(CASE WHEN use_count >= max_uses THEN 1 ELSE 0 END), 0) AS used,
           COALESCE(SUM(CASE WHEN expires_at <= $2 AND use_count < max_uses THEN 1 ELSE 0 END), 0) AS expired
         FROM invitations"),
    )
    .bind(now)
    .bind(now)
    .fetch_one(pool)
    .await?;

    Ok(row)
}

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize, schemars::JsonSchema)]
pub struct StatusCounts {
    pub active: i64,
    pub used: i64,
    pub expired: i64,
}

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct RedemptionRow {
    pub id: i64,
    pub token_hash: String,
    pub user_id: i64,
    pub redeemed_at: i64,
    pub ip_addr: Option<String>,
}

/// Record that `user_id` redeemed the invitation `token_hash`. One row per
/// redemption — for multi-use invites this is how "who joined via this link"
/// is answered (the invitations counter only has use_count/used_at).
pub async fn record_redemption(
    pool: &Pool,
    token_hash: &str,
    user_id: i64,
    ip_addr: Option<&str>,
) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query(crate::sq(
        "INSERT INTO invite_redemptions (token_hash, user_id, redeemed_at, ip_addr)
         VALUES ($1, $2, $3, $4)",
    ))
    .bind(token_hash)
    .bind(user_id)
    .bind(now)
    .bind(ip_addr)
    .execute(pool)
    .await?;
    Ok(())
}

/// List redemptions for one invitation, newest first.
pub async fn list_redemptions(pool: &Pool, token_hash: &str) -> Result<Vec<RedemptionRow>> {
    let rows = sqlx::query_as::<_, RedemptionRow>(crate::sq(
        "SELECT * FROM invite_redemptions WHERE token_hash = $1
            ORDER BY redeemed_at DESC, id DESC",
    ))
    .bind(token_hash)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize, schemars::JsonSchema)]
pub struct RedeemerRow {
    pub user_id: i64,
    pub username: String,
    pub redeemed_at: i64,
}

/// List the redeemers of one invitation with usernames resolved (one indexed
/// join). Powers the instance oversight "Redeemed by" column.
pub async fn list_redeemers(pool: &Pool, token_hash: &str) -> Result<Vec<RedeemerRow>> {
    let rows = sqlx::query_as::<_, RedeemerRow>(crate::sq(
        "SELECT ir.user_id AS user_id, u.username AS username, ir.redeemed_at AS redeemed_at \
            FROM invite_redemptions ir JOIN users u ON u.id = ir.user_id \
            WHERE ir.token_hash = $1 ORDER BY ir.redeemed_at DESC",
    ))
    .bind(token_hash)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

#[derive(sqlx::FromRow)]
struct RedeemerWithToken {
    token_hash: String,
    user_id: i64,
    username: String,
    redeemed_at: i64,
}

/// Batched sibling of [`list_redeemers`]: resolve the redeemers of many
/// invitations in a single indexed query, grouped by `token_hash`. Powers the
/// instance oversight list without an N+1 (one query per invitation row).
/// Tokens with no redemptions are simply absent from the map — callers default
/// to an empty list. Empty input → empty map. Each group preserves newest-first
/// order, matching [`list_redeemers`].
pub async fn list_redeemers_for_tokens(
    pool: &Pool,
    tokens: &[String],
) -> Result<std::collections::HashMap<String, Vec<RedeemerRow>>> {
    let mut out: std::collections::HashMap<String, Vec<RedeemerRow>> =
        std::collections::HashMap::new();
    if tokens.is_empty() {
        return Ok(out);
    }
    // Chunk to stay well under the per-statement bind-parameter limit
    // (SQLite ~999, Postgres 65535). 500 matches the other batched helpers.
    for chunk in tokens.chunks(500) {
        let placeholders: Vec<String> = (1..=chunk.len()).map(|i| format!("${i}")).collect();
        let raw = format!(
            "SELECT ir.token_hash AS token_hash, ir.user_id AS user_id, \
             u.username AS username, ir.redeemed_at AS redeemed_at \
             FROM invite_redemptions ir JOIN users u ON u.id = ir.user_id \
             WHERE ir.token_hash IN ({}) ORDER BY ir.redeemed_at DESC",
            placeholders.join(", "),
        );
        let sql = q(&raw);
        let mut query = sqlx::query_as::<_, RedeemerWithToken>(sqlx::AssertSqlSafe(sql));
        for t in chunk {
            query = query.bind(t);
        }
        for row in query.fetch_all(pool).await? {
            out.entry(row.token_hash).or_default().push(RedeemerRow {
                user_id: row.user_id,
                username: row.username,
                redeemed_at: row.redeemed_at,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
