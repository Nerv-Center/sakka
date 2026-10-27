//! Repair a derived projection with at most one complete canonical source in memory.
use super::*;

pub(crate) async fn backfill(pool: &Pool) -> Result<(), DocumentError> {
    let mut after = String::new();
    let sql = format!(
        "SELECT h.post_id,h.draft_revision,{METADATA_COLUMNS} FROM post_document_heads h {METADATA_JOINS} WHERE h.post_id>$1 ORDER BY h.post_id LIMIT 1"
    );
    loop {
        let Some(row) = sqlx::query(sq(&sql))
            .bind(&after)
            .fetch_optional(pool)
            .await?
        else {
            return Ok(());
        };
        let post: String = row.try_get("post_id")?;
        let revision: i64 = row.try_get("draft_revision")?;
        after = post.clone();
        if metadata_from_row(&row, &post, revision).is_ok() {
            continue;
        }
        let source:Option<(String,String,i64)>=sqlx::query_as(sq("SELECT raw_post,source_hash,created_at FROM post_document_revisions WHERE post_id=$1 AND revision=$2"))
            .bind(&post).bind(revision).fetch_optional(pool).await?;
        let Some((raw, expected_hash, saved)) = source else {
            let exists: Option<String> = sqlx::query_scalar(sq(
                "SELECT post_id FROM post_document_heads WHERE post_id=$1",
            ))
            .bind(&post)
            .fetch_optional(pool)
            .await?;
            if exists.is_some() {
                return Err(corrupt());
            } else {
                continue;
            }
        };
        if storage::hash(raw.as_bytes()) != expected_hash {
            return Err(corrupt());
        }
        let envelope = SourceEnvelope::parse(raw)?;
        let mut tx = begin_write(pool).await?;
        #[cfg(feature = "postgres")]
        let lock_sql = "SELECT draft_revision FROM post_document_heads WHERE post_id=$1 FOR UPDATE";
        #[cfg(feature = "sqlite")]
        let lock_sql = "SELECT draft_revision FROM post_document_heads WHERE post_id=$1";
        let current: Option<i64> = sqlx::query_scalar(sq(lock_sql))
            .bind(&post)
            .fetch_optional(&mut **tx)
            .await?;
        if current == Some(revision) {
            capture_in(
                &mut tx,
                &post,
                revision,
                &expected_hash,
                envelope.metadata(),
                envelope.content_type(),
                saved,
            )
            .await?;
        }
        tx.commit().await?;
    }
}
