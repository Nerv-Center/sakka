//! Profile changes are committed only while the presenting credential is active.
//! Validation of display text belongs to the HTTP layer.

use super::{Pool, UserRow, lock_active_credential};
use anyhow::Result;

/// Update requested fields and read the result in one credential-current write.
/// `Some(None)` clears the display name; `None` leaves it unchanged.
pub async fn update_profile_with_credential(
    pool: &Pool,
    user_id: i64,
    presenting_hash: &str,
    public_contributions: Option<bool>,
    display_name: Option<Option<&str>>,
) -> Result<Option<UserRow>> {
    let mut tx = crate::begin_write(pool).await?;
    if !lock_active_credential(&mut tx, user_id, presenting_hash).await? {
        return Ok(None);
    }
    if let Some(value) = public_contributions {
        sqlx::query(crate::sq(
            "UPDATE users SET public_contributions=$1 WHERE id=$2",
        ))
        .bind(value)
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    }
    if let Some(value) = display_name {
        sqlx::query(crate::sq("UPDATE users SET display_name=$1 WHERE id=$2"))
            .bind(value)
            .bind(user_id)
            .execute(&mut **tx)
            .await?;
    }
    let row = sqlx::query_as::<_, UserRow>(crate::sq("SELECT * FROM users WHERE id=$1"))
        .bind(user_id)
        .fetch_one(&mut **tx)
        .await?;
    tx.commit().await?;
    Ok(Some(row))
}
