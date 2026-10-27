//! Read published identity eligibility without consulting mutable authoring heads.
use crate::Pool;
use std::collections::BTreeSet;
/// Successful publication, unlike a frozen legacy baseline, permits managed exports.
pub async fn published_post_ids(pool: &Pool) -> anyhow::Result<BTreeSet<String>> {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT post_id FROM post_document_heads WHERE published_revision IS NOT NULL",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}
