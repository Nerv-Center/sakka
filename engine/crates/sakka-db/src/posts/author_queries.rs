//! Author lookups inside a caller-owned content write transaction.
//!
//! The transaction guard locks the post before this read; this module does
//! not make an authorization decision on its own.

use crate::{Transaction, sq};

pub async fn find_author_id_in(
    tx: &mut Transaction<'_>,
    space: &str,
    category: &str,
    slug: &str,
) -> anyhow::Result<Option<i64>> {
    let row: Option<(Option<i64>,)> = sqlx::query_as(sq(
        "SELECT author_id FROM posts WHERE space = $1 AND category = $2 AND slug = $3",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.and_then(|(id,)| id))
}
