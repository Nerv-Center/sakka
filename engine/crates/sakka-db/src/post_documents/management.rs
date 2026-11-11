//! Protected legacy/private inventory; authorization and pagination precede projection.
//! Ordinary list requests select metadata only and never open source or table snapshots.
use super::*;
use sqlx::{FromRow, Row};
mod sql;

pub struct ManagedPostSummary {
    pub location: PostLocation,
    pub metadata: sakka_content::content::source_envelope::PostEditableMetadata,
    pub content_type: String,
    pub saved_at: i64,
}
pub enum ManagementPost {
    Legacy(crate::posts::PostRow),
    Managed(ManagedPostSummary),
}
/// Merge current private metadata for authorized writers with legacy discovery rows.
pub async fn list_management_posts(
    pool: &Pool,
    actor: &DocumentReader,
    space: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Vec<ManagementPost>, DocumentError> {
    if !(1..=500).contains(&limit) || offset < 0 {
        return Err(DocumentError::Invalid("Invalid inventory page".into()));
    }
    let rows = sqlx::query(sq(&sql::inventory(space.is_some())))
        .bind(actor.user_id)
        .bind(space)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;
    rows.into_iter()
        .map(|row| {
            let managed: i32 = row.try_get("is_managed")?;
            if managed == 0 {
                Ok(ManagementPost::Legacy(crate::posts::PostRow::from_row(
                    &row,
                )?))
            } else {
                let post: String = row.try_get("managed_post_id")?;
                let revision: i64 = row.try_get("managed_revision")?;
                let metadata = catalog::metadata_from_row(&row, &post, revision)?;
                Ok(ManagementPost::Managed(ManagedPostSummary {
                    location: PostLocation {
                        space: row.try_get("space")?,
                        category: row.try_get("category")?,
                        slug: row.try_get("slug")?,
                    },
                    metadata,
                    content_type: row.try_get("catalog_content_type")?,
                    saved_at: row.try_get("catalog_saved_at")?,
                }))
            }
        })
        .collect()
}
