//! Backfill validated publication instants without interpreting dates in SQL.
//! Bounded batches preserve date output and do not overwrite concurrent edits.

use crate::Pool;
use anyhow::Result;

pub(crate) async fn backfill(pool: &Pool) -> Result<()> {
    loop {
        let rows: Vec<(String, String, String, String)> = sqlx::query_as(crate::sq(
            "SELECT space, category, slug, date FROM posts
             WHERE date_sort_seconds IS NULL ORDER BY space, category, slug LIMIT 256",
        ))
        .fetch_all(pool)
        .await?;
        if rows.is_empty() {
            return Ok(());
        }
        let mut tx = pool.begin().await?;
        for (space, category, slug, date) in rows {
            let (seconds, nanos) = sakka_content::publication_date::sort_key(&date);
            sqlx::query(crate::sq(
                "UPDATE posts SET date_sort_seconds=$1, date_sort_nanos=$2
                 WHERE space=$3 AND category=$4 AND slug=$5 AND date=$6
                   AND date_sort_seconds IS NULL",
            ))
            .bind(seconds)
            .bind(nanos as i32)
            .bind(space)
            .bind(category)
            .bind(slug)
            .bind(date)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
    }
}
