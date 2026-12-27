//! Alt text, captions and focal points stored per media file.
//! Files with none of these values have no row; rows are deleted with media and
//! follow renames.

use std::collections::HashMap;

use anyhow::{Result, anyhow};

use crate::{Db, Pool};

pub const FOCAL_MAX: u16 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocalPoint {
    pub x: u16,
    pub y: u16,
}

impl FocalPoint {
    /// None when either coordinate is over FOCAL_MAX.
    pub fn new(x: u16, y: u16) -> Option<Self> {
        (x <= FOCAL_MAX && y <= FOCAL_MAX).then_some(Self { x, y })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaMetadata {
    pub alt_text: Option<String>,
    pub caption: Option<String>,
    pub focal: Option<FocalPoint>,
    pub updated_at: i64,
    pub updated_by: Option<i64>,
}

/// Outer None leaves a field unchanged; Some(None) clears it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetadataPatch {
    pub alt_text: Option<Option<String>>,
    pub caption: Option<Option<String>>,
    pub focal: Option<Option<FocalPoint>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderFacts {
    pub alt_text: Option<String>,
    pub focal: Option<FocalPoint>,
    pub is_private: bool,
    /// The name of the storage that holds the file.
    pub backend: String,
}

#[derive(Debug, sqlx::FromRow)]
struct MetadataRow {
    filename: String,
    alt_text: Option<String>,
    caption: Option<String>,
    focal_x: Option<i64>,
    focal_y: Option<i64>,
    updated_at: i64,
    updated_by: Option<i64>,
}

#[derive(Debug, sqlx::FromRow)]
struct RenderRow {
    filename: String,
    alt_text: Option<String>,
    focal_x: Option<i64>,
    focal_y: Option<i64>,
    is_private: bool,
    backend: String,
}

fn focal_point(focal_x: Option<i64>, focal_y: Option<i64>) -> Result<Option<FocalPoint>> {
    match (focal_x, focal_y) {
        (None, None) => Ok(None),
        (Some(focal_x), Some(focal_y)) => {
            let x = u16::try_from(focal_x)
                .map_err(|_| anyhow!("focal x coordinate does not fit in u16"))?;
            let y = u16::try_from(focal_y)
                .map_err(|_| anyhow!("focal y coordinate does not fit in u16"))?;
            FocalPoint::new(x, y)
                .ok_or_else(|| anyhow!("focal point coordinate is over {FOCAL_MAX}"))
                .map(Some)
        }
        (focal_x, focal_y) => Err(anyhow!(
            "focal point coordinates must be set together (x: {focal_x:?}, y: {focal_y:?})"
        )),
    }
}

impl MetadataRow {
    fn into_metadata(self) -> Result<(String, MediaMetadata)> {
        let focal = focal_point(self.focal_x, self.focal_y)?;
        Ok((
            self.filename,
            MediaMetadata {
                alt_text: self.alt_text,
                caption: self.caption,
                focal,
                updated_at: self.updated_at,
                updated_by: self.updated_by,
            },
        ))
    }
}

impl RenderRow {
    fn into_facts(self) -> Result<(String, RenderFacts)> {
        let focal = focal_point(self.focal_x, self.focal_y)?;
        Ok((
            self.filename,
            RenderFacts {
                alt_text: self.alt_text,
                focal,
                is_private: self.is_private,
                backend: self.backend,
            },
        ))
    }
}

pub async fn get<'e>(
    executor: impl sqlx::Executor<'e, Database = Db>,
    filename: &str,
) -> Result<Option<MediaMetadata>> {
    let row = sqlx::query_as::<_, MetadataRow>(crate::sq(
        "SELECT filename, alt_text, caption, focal_x, focal_y, updated_at, updated_by
         FROM media_metadata WHERE filename = $1",
    ))
    .bind(filename)
    .fetch_optional(executor)
    .await?;
    row.map(MetadataRow::into_metadata)
        .transpose()
        .map(|row| row.map(|(_, metadata)| metadata))
}

/// The stored values of each named file that has a row.
pub async fn get_many(pool: &Pool, filenames: &[String]) -> Result<HashMap<String, MediaMetadata>> {
    let mut out = HashMap::new();
    if filenames.is_empty() {
        return Ok(out);
    }
    for chunk in filenames.chunks(500) {
        let placeholders: Vec<String> = (1..=chunk.len()).map(|i| format!("${i}")).collect();
        let raw = format!(
            "SELECT filename, alt_text, caption, focal_x, focal_y, updated_at, updated_by
             FROM media_metadata WHERE filename IN ({})",
            placeholders.join(", "),
        );
        let sql = crate::q(&raw);
        let mut query = sqlx::query_as::<_, MetadataRow>(sqlx::AssertSqlSafe(sql));
        for filename in chunk {
            query = query.bind(filename);
        }
        for row in query.fetch_all(pool).await? {
            let (filename, metadata) = row.into_metadata()?;
            out.insert(filename, metadata);
        }
    }
    Ok(out)
}

fn normalized_text(value: Option<&Option<String>>) -> Option<String> {
    value.and_then(|value| {
        value.as_deref().and_then(|text| {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_owned())
        })
    })
}

/// Applies `patch` to `filename`'s row in one statement, so patches naming
/// different fields never overwrite each other. Text is trimmed and empty text
/// clears the field; a row left with no value is deleted. Fails when the file
/// has no media row.
pub async fn apply_in(
    tx: &mut crate::WriteTransaction,
    filename: &str,
    patch: &MetadataPatch,
    user_id: Option<i64>,
) -> Result<MediaMetadata> {
    let alt_text = normalized_text(patch.alt_text.as_ref());
    let caption = normalized_text(patch.caption.as_ref());
    let focal = patch.focal.as_ref().and_then(|focal| focal.as_ref());
    let focal_x = focal.map(|focal| i64::from(focal.x));
    let focal_y = focal.map(|focal| i64::from(focal.y));
    let updated_at = sakka_content::dates::now_seconds();

    sqlx::query(crate::sq(
        "INSERT INTO media_metadata
            (filename, alt_text, caption, focal_x, focal_y, updated_at, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT(filename) DO UPDATE SET
             alt_text   = CASE WHEN $8  THEN excluded.alt_text ELSE media_metadata.alt_text END,
             caption    = CASE WHEN $9  THEN excluded.caption  ELSE media_metadata.caption END,
             focal_x    = CASE WHEN $10 THEN excluded.focal_x  ELSE media_metadata.focal_x END,
             focal_y    = CASE WHEN $10 THEN excluded.focal_y  ELSE media_metadata.focal_y END,
             updated_at = excluded.updated_at,
             updated_by = excluded.updated_by",
    ))
    .bind(filename)
    .bind(alt_text)
    .bind(caption)
    .bind(focal_x)
    .bind(focal_y)
    .bind(updated_at)
    .bind(user_id)
    .bind(patch.alt_text.is_some())
    .bind(patch.caption.is_some())
    .bind(patch.focal.is_some())
    .execute(&mut ***tx)
    .await?;

    sqlx::query(crate::sq(
        "DELETE FROM media_metadata
         WHERE filename = $1 AND alt_text IS NULL AND caption IS NULL AND focal_x IS NULL",
    ))
    .bind(filename)
    .execute(&mut ***tx)
    .await?;

    match get(&mut ***tx, filename).await? {
        Some(metadata) => Ok(metadata),
        None => Ok(MediaMetadata {
            alt_text: None,
            caption: None,
            focal: None,
            updated_at,
            updated_by: user_id,
        }),
    }
}

const RENDER_FACTS: &str = "SELECT media.filename, m.alt_text, m.focal_x, m.focal_y,
            media.is_private, media.backend
     FROM media LEFT JOIN media_metadata m ON m.filename = media.filename";

/// Alt text and focal point of every file that has either, with the file's
/// privacy and storage, keyed by filename.
pub async fn for_render(pool: &Pool) -> Result<HashMap<String, RenderFacts>> {
    render_facts(
        pool,
        "SELECT m.filename, m.alt_text, m.focal_x, m.focal_y, media.is_private, media.backend
         FROM media_metadata m JOIN media ON media.filename = m.filename
         WHERE m.alt_text IS NOT NULL OR m.focal_x IS NOT NULL",
    )
    .await
}

/// [`for_render`] for every media file, also one with neither.
pub async fn for_render_all(pool: &Pool) -> Result<HashMap<String, RenderFacts>> {
    render_facts(pool, RENDER_FACTS).await
}

async fn render_facts(pool: &Pool, query: &str) -> Result<HashMap<String, RenderFacts>> {
    sqlx::query_as::<_, RenderRow>(crate::sq(query))
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(RenderRow::into_facts)
        .collect()
}

/// [`for_render_all`] for the named files only, leaving out names with no row.
pub async fn for_render_many(
    pool: &Pool,
    filenames: &[String],
) -> Result<HashMap<String, RenderFacts>> {
    let mut out = HashMap::new();
    for chunk in filenames.chunks(500) {
        let placeholders: Vec<String> = (1..=chunk.len()).map(|i| format!("${i}")).collect();
        let raw = format!(
            "{RENDER_FACTS} WHERE media.filename IN ({})",
            placeholders.join(", "),
        );
        let mut query = sqlx::query_as::<_, RenderRow>(crate::sq(&raw));
        for filename in chunk {
            query = query.bind(filename);
        }
        for row in query.fetch_all(pool).await? {
            let (filename, facts) = row.into_facts()?;
            out.insert(filename, facts);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
