//! Password replacement. Every replacement revokes the user's sessions and
//! personal API tokens in the same transaction.
//!
//! A user's own change goes through [`update_password_if_current`], which
//! writes under an [`Authorized`] credential write, so a change whose
//! presenting credential was revoked while it was verified never lands.

use anyhow::Result;

use crate::authorized::Authorized;

/// Replace a verified password only if another credential change has not won,
/// and write its audit row in the same transaction. A stale verification
/// never replaces the new password, revokes its credentials or writes the
/// row. The caller commits `write` when this returns `true`.
/// `new_hash` must be an argon2id hash, never plaintext.
pub async fn update_password_if_current(
    write: &mut Authorized,
    expected_hash: &str,
    new_hash: &str,
) -> Result<bool> {
    let Some(id) = write.user_id() else {
        anyhow::bail!("a password change needs a user account");
    };
    if !replace_password_in(write.tx(), id, Some(expected_hash), new_hash).await? {
        return Ok(false);
    }
    let user = id.to_string();
    crate::audit::log_in(
        write.tx(),
        Some(id),
        crate::audit::actions::PASSWORD_CHANGE,
        Some("user"),
        Some(&user),
        None,
        None,
    )
    .await?;
    Ok(true)
}

/// Replace `id`'s password and delete its sessions and API tokens in `tx`.
/// With `expected_hash`, only while the stored hash still equals it. False
/// when no row was updated; the caller then rolls back.
pub(super) async fn replace_password_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    id: i64,
    expected_hash: Option<&str>,
    new_hash: &str,
) -> Result<bool> {
    let now = sakka_content::dates::now_seconds();
    let rows = sqlx::query(crate::sq(
        "UPDATE users SET password_hash = $1, updated_at = $2 WHERE id = $3
         AND (password_hash = $4 OR $5 = FALSE)",
    ))
    .bind(new_hash)
    .bind(now)
    .bind(id)
    .bind(expected_hash.unwrap_or(""))
    .bind(expected_hash.is_some())
    .execute(&mut **tx)
    .await?;
    if rows.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query(crate::sq("DELETE FROM sessions WHERE user_id = $1"))
        .bind(id)
        .execute(&mut **tx)
        .await?;
    sqlx::query(crate::sq("DELETE FROM api_tokens WHERE user_id = $1"))
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(true)
}
