//! Per-post access control: bit index assignment and user bitmask management.

use sqlx::SqlitePool;

/// Assign a `bit_index` to a post if it doesn't already have one.
/// Returns the (possibly pre-existing) bit_index.
pub async fn ensure_bit_index(
    pool: &SqlitePool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<u32, sqlx::Error> {
    // Check if already assigned
    let existing: Option<(i64,)> = sqlx::query_as(
        "SELECT bit_index FROM posts WHERE space = ? AND category = ? AND slug = ? AND bit_index IS NOT NULL",
    )
    .bind(space).bind(category).bind(slug)
    .fetch_optional(pool)
    .await?;

    if let Some((idx,)) = existing {
        return Ok(idx as u32);
    }

    // Assign next available index
    let max: (Option<i64>,) = sqlx::query_as("SELECT MAX(bit_index) FROM posts")
        .fetch_one(pool)
        .await?;
    let next = max.0.map_or(0, |m| m + 1);

    sqlx::query(
        "UPDATE posts SET bit_index = ? WHERE space = ? AND category = ? AND slug = ?",
    )
    .bind(next).bind(space).bind(category).bind(slug)
    .execute(pool)
    .await?;

    Ok(next as u32)
}

/// Get the `bit_index` for a post, if assigned.
pub async fn get_bit_index(
    pool: &SqlitePool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<u32>, sqlx::Error> {
    let row: Option<(Option<i64>,)> = sqlx::query_as(
        "SELECT bit_index FROM posts WHERE space = ? AND category = ? AND slug = ?",
    )
    .bind(space).bind(category).bind(slug)
    .fetch_optional(pool)
    .await?;

    Ok(row.and_then(|(idx,)| idx.map(|i| i as u32)))
}

/// Ensure a `share_nonce` exists for a post. Returns the nonce.
pub async fn ensure_share_nonce(
    pool: &SqlitePool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<String, sqlx::Error> {
    let existing: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT share_nonce FROM posts WHERE space = ? AND category = ? AND slug = ?",
    )
    .bind(space).bind(category).bind(slug)
    .fetch_optional(pool)
    .await?;

    if let Some((Some(nonce),)) = existing {
        return Ok(nonce);
    }

    let nonce = sakka_auth::generate_token();
    sqlx::query(
        "UPDATE posts SET share_nonce = ? WHERE space = ? AND category = ? AND slug = ?",
    )
    .bind(&nonce).bind(space).bind(category).bind(slug)
    .execute(pool)
    .await?;

    Ok(nonce)
}

/// Rotate a post's share_nonce, revoking all outstanding share links.
pub async fn rotate_share_nonce(
    pool: &SqlitePool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<String, sqlx::Error> {
    let nonce = sakka_auth::generate_token();
    sqlx::query(
        "UPDATE posts SET share_nonce = ? WHERE space = ? AND category = ? AND slug = ?",
    )
    .bind(&nonce).bind(space).bind(category).bind(slug)
    .execute(pool)
    .await?;

    Ok(nonce)
}

/// Get the user's post_access bitmask.
pub async fn get_user_mask(pool: &SqlitePool, user_id: i64) -> Result<Vec<u8>, sqlx::Error> {
    let row: Option<(Option<Vec<u8>>,)> = sqlx::query_as(
        "SELECT post_access FROM users WHERE id = ?",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    Ok(row.and_then(|(m,)| m).unwrap_or_default())
}

/// Grant a user access to a post (set the bit).
pub async fn grant(
    pool: &SqlitePool,
    user_id: i64,
    bit_index: u32,
) -> Result<(), sqlx::Error> {
    let mask = get_user_mask(pool, user_id).await?;
    let new_mask = sakka_auth::bitfield::set_bit(&mask, bit_index);
    sqlx::query("UPDATE users SET post_access = ? WHERE id = ?")
        .bind(&new_mask).bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Revoke a user's access to a post (clear the bit).
pub async fn revoke(
    pool: &SqlitePool,
    user_id: i64,
    bit_index: u32,
) -> Result<(), sqlx::Error> {
    let mask = get_user_mask(pool, user_id).await?;
    let new_mask = sakka_auth::bitfield::clear_bit(&mask, bit_index);
    let blob: Option<&[u8]> = if new_mask.is_empty() { None } else { Some(&new_mask) };
    sqlx::query("UPDATE users SET post_access = ? WHERE id = ?")
        .bind(blob).bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Check if a user has access to a post by bit_index.
pub async fn has_access(
    pool: &SqlitePool,
    user_id: i64,
    bit_index: u32,
) -> Result<bool, sqlx::Error> {
    let mask = get_user_mask(pool, user_id).await?;
    Ok(sakka_auth::bitfield::has_bit(&mask, bit_index))
}

/// List all bit_indices a user has access to.
pub async fn list_access(
    pool: &SqlitePool,
    user_id: i64,
) -> Result<Vec<u32>, sqlx::Error> {
    let mask = get_user_mask(pool, user_id).await?;
    Ok(sakka_auth::bitfield::set_indices(&mask))
}
