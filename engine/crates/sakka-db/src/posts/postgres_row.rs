//! Preserve the public JSON tag representation while PostgreSQL stores indexed arrays.

use crate::posts::PostRow;
use sqlx::{FromRow, Row, postgres::PgRow};

impl<'row> FromRow<'row, PgRow> for PostRow {
    fn from_row(row: &'row PgRow) -> Result<Self, sqlx::Error> {
        let tags: Vec<String> = row.try_get("tags")?;
        Ok(Self {
            space: row.try_get("space")?,
            category: row.try_get("category")?,
            slug: row.try_get("slug")?,
            title: row.try_get("title")?,
            date: row.try_get("date")?,
            summary: row.try_get("summary")?,
            draft: row.try_get("draft")?,
            sticky: row.try_get("sticky")?,
            visibility: row
                .try_get::<super::StoredVisibility, _>("visibility")?
                .into(),
            publish_at: row.try_get("publish_at")?,
            content_type: row.try_get("content_type")?,
            parent_category: row.try_get("parent_category")?,
            parent_slug: row.try_get("parent_slug")?,
            tags: serde_json::to_string(&tags).map_err(|source| sqlx::Error::ColumnDecode {
                index: "tags".into(),
                source: Box::new(source),
            })?,
            file_mtime: row.try_get("file_mtime")?,
            author_id: row.try_get("author_id")?,
            license: row.try_get("license")?,
            cover: row.try_get("cover")?,
        })
    }
}
