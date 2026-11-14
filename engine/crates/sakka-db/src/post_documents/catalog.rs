//! Derived private metadata bound to the current immutable source revision.
//! This projection never contains source, frontmatter, table bindings or CSV bytes.
use super::*;
use sakka_content::content::source_envelope::PostEditableMetadata;
use sqlx::Row;
mod backfill;
pub(crate) use backfill::{SkippedHead, backfill};

/// Join only revision identity metadata; no immutable source column is selected.
pub(super) const METADATA_JOINS: &str = "LEFT JOIN post_document_catalog c ON c.post_id=h.post_id
 LEFT JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=h.draft_revision AND r.source_hash=c.source_hash";
pub(super) const METADATA_COLUMNS: &str = "c.post_id AS catalog_post_id,c.revision AS catalog_revision,c.source_hash AS catalog_source_hash,
 c.metadata_json AS catalog_metadata_json,c.metadata_hash AS catalog_metadata_hash,c.content_type AS catalog_content_type,c.saved_at AS catalog_saved_at,
 c.authored_date AS catalog_date,c.date_sort_seconds AS catalog_date_sort_seconds,c.date_sort_nanos AS catalog_date_sort_nanos,
 r.source_hash AS canonical_source_hash";

pub(super) fn corrupt() -> DocumentError {
    DocumentError::Storage(anyhow::anyhow!(
        "Private post metadata is missing, stale or corrupt"
    ))
}
fn metadata_hash(
    post: &str,
    rev: i64,
    source_hash: &str,
    json: &str,
    content_type: &str,
    saved: i64,
) -> Result<String, DocumentError> {
    let bytes = serde_json::to_vec(&(post, rev, source_hash, json, content_type, saved))
        .map_err(|e| DocumentError::Storage(e.into()))?;
    Ok(storage::hash(&bytes))
}
/// Called only after inserting the canonical revision, in that same write transaction.
pub(super) async fn capture_in(
    tx: &mut Tx<'_>,
    post: &str,
    revision: i64,
    source_hash: &str,
    metadata: &PostEditableMetadata,
    content_type: &str,
    saved: i64,
) -> Result<(), DocumentError> {
    let json = serde_json::to_string(metadata).map_err(|e| DocumentError::Storage(e.into()))?;
    let (seconds, nanos) = sakka_content::publication_date::sort_key(&metadata.date);
    let nanos = nanos as i32;
    let checksum = metadata_hash(post, revision, source_hash, &json, content_type, saved)?;
    sqlx::query(sq("INSERT INTO post_document_catalog(post_id,revision,source_hash,metadata_json,metadata_hash,content_type,saved_at,authored_date,date_sort_seconds,date_sort_nanos)
 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT(post_id) DO UPDATE SET revision=excluded.revision,source_hash=excluded.source_hash,metadata_json=excluded.metadata_json,metadata_hash=excluded.metadata_hash,content_type=excluded.content_type,saved_at=excluded.saved_at,authored_date=excluded.authored_date,date_sort_seconds=excluded.date_sort_seconds,date_sort_nanos=excluded.date_sort_nanos"))
        .bind(post).bind(revision).bind(source_hash).bind(json).bind(checksum).bind(content_type).bind(saved).bind(&metadata.date).bind(seconds).bind(nanos).execute(&mut **tx).await?;
    Ok(())
}
/// Decode an already-authorized joined row, rejecting a projection for any other source.
pub(super) fn metadata_from_row(
    row: &crate::Row,
    expected_post: &str,
    expected_revision: i64,
) -> Result<PostEditableMetadata, DocumentError> {
    let post: String = row.try_get("catalog_post_id")?;
    let revision: i64 = row.try_get("catalog_revision")?;
    let source_hash: String = row.try_get("catalog_source_hash")?;
    let canonical_hash: String = row.try_get("canonical_source_hash")?;
    if post != expected_post || revision != expected_revision || source_hash != canonical_hash {
        return Err(corrupt());
    }
    let json: String = row.try_get("catalog_metadata_json")?;
    let checksum: String = row.try_get("catalog_metadata_hash")?;
    let content_type: String = row.try_get("catalog_content_type")?;
    let saved: i64 = row.try_get("catalog_saved_at")?;
    let date: String = row.try_get("catalog_date")?;
    let seconds: i64 = row.try_get("catalog_date_sort_seconds")?;
    let nanos: i32 = row.try_get("catalog_date_sort_nanos")?;
    if checksum != metadata_hash(&post, revision, &source_hash, &json, &content_type, saved)? {
        return Err(corrupt());
    }
    let metadata: PostEditableMetadata = serde_json::from_str(&json).map_err(|_| corrupt())?;
    let expected_sort = sakka_content::publication_date::sort_key(&metadata.date);
    if metadata.date != date
        || (seconds, nanos) != (expected_sort.0, expected_sort.1 as i32)
        || sakka_content::content::post_visibility::PostVisibility::parse(&metadata.visibility)
            .is_none()
    {
        return Err(corrupt());
    }
    Ok(metadata)
}

#[cfg(test)]
mod tests;
