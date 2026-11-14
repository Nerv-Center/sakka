//! Drafts that name a media file, for the media library's usage counts; nothing here writes.

use crate::grant_authority::{GrantError, space_grant};
use crate::post_documents::storage::{Tx, check_grant};
use crate::post_documents::{DocumentError, DocumentReader, PostLocation};
use crate::{Pool, sq};
use std::collections::HashMap;

const SELECT: &str = "SELECT h.space,h.category,h.slug,h.owner_id,r.raw_post \
    FROM post_document_heads h JOIN post_document_revisions r \
    ON r.post_id=h.post_id AND r.revision=h.draft_revision WHERE h.deleted_at IS NULL";

async fn openable(
    tx: &mut Tx<'_>,
    reader: &DocumentReader,
    rows: Vec<(String, String, String, Option<i64>, String)>,
) -> Result<Vec<(PostLocation, String)>, DocumentError> {
    let mut grants = HashMap::new();
    let mut result = Vec::new();
    for (space, category, slug, owner, text) in rows {
        if !grants.contains_key(&space) {
            let grant = match space_grant(tx, reader.user_id, &space).await {
                Ok(grant) => Some(grant),
                Err(GrantError::Hidden | GrantError::Denied) => None,
                Err(error) => return Err(error.into()),
            };
            grants.insert(space.clone(), grant);
        }
        if let Some(Some(grant)) = grants.get(&space) {
            if check_grant(grant, reader.user_id, Some(owner)).is_ok() {
                result.push((
                    PostLocation {
                        space,
                        category,
                        slug,
                    },
                    text,
                ));
            }
        }
    }
    Ok(result)
}

/// Find active drafts naming this exact filename under current editor access.
pub async fn drafts_using(
    pool: &Pool,
    reader: &DocumentReader,
    filename: &str,
) -> Result<Vec<PostLocation>, DocumentError> {
    let escaped = filename
        .replace('!', "!!")
        .replace('%', "!%")
        .replace('_', "!_");
    let pattern = format!("%\"{escaped}\"%");
    let needle = format!("\"{filename}\"");
    let mut tx = pool.begin().await?;
    let sql =
        format!("{SELECT} AND r.raw_post LIKE $1 ESCAPE '!' ORDER BY h.space,h.category,h.slug");
    let rows: Vec<(String, String, String, Option<i64>, String)> = sqlx::query_as(sq(&sql))
        .bind(pattern)
        .fetch_all(&mut *tx)
        .await?;
    let rows = rows
        .into_iter()
        .filter(|row| row.4.contains(&needle))
        .collect();
    let result = openable(&mut tx, reader, rows).await?;
    tx.commit().await?;
    Ok(result.into_iter().map(|(location, _)| location).collect())
}

/// Read active draft texts the reader may open, optionally at one exact address.
pub async fn draft_texts(
    pool: &Pool,
    reader: &DocumentReader,
    location: Option<&PostLocation>,
) -> Result<Vec<(PostLocation, String)>, DocumentError> {
    let mut tx = pool.begin().await?;
    let rows = match location {
        Some(location) => {
            let sql = format!(
                "{SELECT} AND h.space=$1 AND h.category=$2 AND h.slug=$3 ORDER BY h.space,h.category,h.slug"
            );
            sqlx::query_as(sq(&sql))
                .bind(&location.space)
                .bind(&location.category)
                .bind(&location.slug)
                .fetch_all(&mut *tx)
                .await?
        }
        None => {
            let sql = format!("{SELECT} ORDER BY h.space,h.category,h.slug");
            sqlx::query_as(sq(&sql)).fetch_all(&mut *tx).await?
        }
    };
    let result = openable(&mut tx, reader, rows).await?;
    tx.commit().await?;
    Ok(result)
}
