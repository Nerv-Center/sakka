//! Batched metadata for rendering unsaved section pages with current settings.
//! Does not load authored post bodies or modify publication snapshots.

use crate::{Pool, categories::CategoryRow};

pub struct PreviewMetadata {
    pub categories: Vec<CategoryRow>,
    pub theme_configs: Vec<(String, String, String, String)>,
    pub cover_transforms: Vec<(i64, String)>,
}

pub async fn load(pool: &Pool) -> Result<PreviewMetadata, sqlx::Error> {
    let categories = sqlx::query_as(crate::sq(
        "SELECT space,slug,name,description,icon,color,sort_order FROM categories ORDER BY space,sort_order,name"))
        .fetch_all(pool).await?;
    let theme_configs = sqlx::query_as(crate::sq(
        "SELECT theme_slug,scope,key,config FROM theme_configs WHERE key IN ('structure','cards')",
    ))
    .fetch_all(pool)
    .await?;
    let cover_transforms = sqlx::query_as(crate::sq(
        "SELECT id,transforms FROM media_remixes WHERE id IN (SELECT cover_remix_id FROM spaces WHERE cover_remix_id IS NOT NULL)"))
        .fetch_all(pool).await?;
    Ok(PreviewMetadata {
        categories,
        theme_configs,
        cover_transforms,
    })
}
