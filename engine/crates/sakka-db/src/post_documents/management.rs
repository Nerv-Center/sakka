//! Authorized draft inventory with live metadata and status, paged before projection.
//! Ordinary list requests select metadata only and never open source or table snapshots.
use super::*;
use crate::post_documents::status::{LiveStatusInput, StatusInput, status_from};
use sqlx::{FromRow, Row};
mod sql;

pub struct ManagedPostSummary {
    pub location: PostLocation,
    pub metadata: sakka_content::content::source_envelope::PostEditableMetadata,
    pub content_type: String,
    pub status: PostStatus,
    pub live_title: Option<String>,
    pub live_visibility: Option<String>,
    pub modified: Option<i64>,
}
pub enum ManagementPost {
    Legacy {
        row: crate::posts::PostRow,
        /// The publication time of the row does not publish it.
        schedule_blocked: bool,
        /// The user edits it as an administrator, so only its text and schedule.
        limited_editing: bool,
    },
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
    list(pool, actor, space, false, limit, offset).await
}

/// The posts [`list_management_posts`] gives `actor` whose schedule is blocked.
pub async fn list_blocked_posts(
    pool: &Pool,
    actor: &DocumentReader,
    space: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Vec<ManagementPost>, DocumentError> {
    list(pool, actor, space, true, limit, offset).await
}

/// How many posts [`list_blocked_posts`] gives `actor` in all spaces, on all
/// pages.
pub async fn count_blocked_posts(
    pool: &Pool,
    actor: &DocumentReader,
) -> Result<i64, DocumentError> {
    Ok(sqlx::query_scalar(sq(&sql::blocked_count()))
        .bind(actor.user_id)
        .bind(None::<&str>)
        .fetch_one(pool)
        .await?)
}

async fn list(
    pool: &Pool,
    actor: &DocumentReader,
    space: Option<&str>,
    blocked: bool,
    limit: i64,
    offset: i64,
) -> Result<Vec<ManagementPost>, DocumentError> {
    if !(1..=500).contains(&limit) || offset < 0 {
        return Err(DocumentError::Invalid("Invalid inventory page".into()));
    }
    let rows = sqlx::query(sq(&sql::inventory(space.is_some(), blocked)))
        .bind(actor.user_id)
        .bind(space)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;
    let now = sakka_content::dates::now_seconds();
    rows.into_iter()
        .map(|row| {
            let managed: i32 = row.try_get("is_managed")?;
            let blocked_at: Option<String> = row.try_get("status_blocked_at")?;
            if managed == 0 {
                Ok(ManagementPost::Legacy {
                    row: crate::posts::PostRow::from_row(&row)?,
                    schedule_blocked: blocked_at.is_some(),
                    limited_editing: row.try_get("limited_editing")?,
                })
            } else {
                let post: String = row.try_get("managed_post_id")?;
                let revision: i64 = row.try_get("managed_revision")?;
                let metadata = catalog::metadata_from_row(&row, &post, revision)?;
                let live_version: Option<i64> = row.try_get("status_live_version")?;
                let live_draft: Option<bool> = row.try_get("status_live_draft")?;
                let base_version: Option<i64> = row.try_get("status_base_version")?;
                let draft_hash: Option<String> = row.try_get("status_draft_hash")?;
                let live_hash: Option<String> = row.try_get("status_live_hash")?;
                let live_publish_at: Option<String> = row.try_get("live_publish_at")?;
                let due_at: Option<String> = row.try_get("status_due_at")?;
                let live = if let Some(version) = live_version {
                    if row
                        .try_get::<Option<i64>, _>("status_version_found")?
                        .is_none()
                    {
                        return Err(catalog::corrupt());
                    }
                    let person_id: Option<i64> = row.try_get("status_publisher_id")?;
                    let person_name: Option<String> = row.try_get("status_publisher_name")?;
                    Some(LiveStatusInput {
                        version,
                        draft: live_draft.unwrap_or_default(),
                        withdrawn: row.try_get("status_withdrawn")?,
                        publish_at: live_publish_at.as_deref(),
                        publish_hash: live_hash.as_deref().ok_or_else(catalog::corrupt)?,
                        published_at: row.try_get("status_published_at")?,
                        published_by: person_id
                            .zip(person_name)
                            .map(|(id, name)| Person { id, name }),
                    })
                } else {
                    None
                };
                let status = status_from(
                    StatusInput {
                        live,
                        draft_publish_hash: draft_hash.as_deref(),
                        live_version,
                        base_version,
                        waiting_due_at: due_at.as_deref(),
                        blocked_at: blocked_at.as_deref(),
                        draft_saved_at: row.try_get("status_draft_saved_at")?,
                    },
                    now,
                );
                Ok(ManagementPost::Managed(ManagedPostSummary {
                    location: PostLocation {
                        space: row.try_get("space")?,
                        category: row.try_get("category")?,
                        slug: row.try_get("slug")?,
                    },
                    metadata,
                    content_type: row.try_get("catalog_content_type")?,
                    status,
                    live_title: if live_version.is_some() && live_draft == Some(false) {
                        row.try_get("live_title")?
                    } else {
                        None
                    },
                    live_visibility: if live_version.is_some() && live_draft == Some(false) {
                        row.try_get("live_visibility")?
                    } else {
                        None
                    },
                    modified: row.try_get("newest_slot_saved_at")?,
                }))
            }
        })
        .collect()
}
