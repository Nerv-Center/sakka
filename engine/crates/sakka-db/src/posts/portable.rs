//! Backfill route lookup metadata without loading immutable source or CSV bytes.
use crate::{Pool, begin_write, sq};
use sakka_content::navigation::routes::portable_key;

pub(crate) async fn backfill(pool: &Pool) -> anyhow::Result<()> {
    let mut after_post = String::new();
    loop {
        let mut tx = begin_write(pool).await?;
        let rows: Vec<(String, String, String)> = sqlx::query_as(sq(
            "SELECT post_id,category,slug FROM post_document_heads WHERE post_id>$1 AND (category_key IS NULL OR slug_key IS NULL) ORDER BY post_id LIMIT 256",
        )).bind(&after_post).fetch_all(&mut **tx).await?;
        if rows.is_empty() {
            tx.commit().await?;
            break;
        }
        after_post = rows.last().expect("nonempty batch").0.clone();
        for (post, category, slug) in rows {
            sqlx::query(sq(
                "UPDATE post_document_heads SET category_key=$1,slug_key=$2 WHERE post_id=$3 AND category=$4 AND slug=$5",
            ))
            .bind(portable_key(&category))
            .bind(portable_key(&slug))
            .bind(post)
            .bind(category)
            .bind(slug)
            .execute(&mut **tx)
            .await?;
        }
        tx.commit().await?;
    }
    let mut after_route = (String::new(), String::new(), String::new());
    loop {
        let mut tx = begin_write(pool).await?;
        let rows: Vec<(String, String, String)> = sqlx::query_as(sq(
            "SELECT space,category,slug FROM post_route_reservations WHERE (space,category,slug)>($1,$2,$3) AND (category_key IS NULL OR slug_key IS NULL) ORDER BY space,category,slug LIMIT 256",
        )).bind(&after_route.0).bind(&after_route.1).bind(&after_route.2).fetch_all(&mut **tx).await?;
        if rows.is_empty() {
            tx.commit().await?;
            break;
        }
        after_route = rows.last().expect("nonempty batch").clone();
        for (space, category, slug) in rows {
            sqlx::query(sq("UPDATE post_route_reservations SET category_key=$1,slug_key=$2 WHERE space=$3 AND category=$4 AND slug=$5"))
                .bind(portable_key(&category)).bind(portable_key(&slug)).bind(space).bind(category).bind(slug)
                .execute(&mut **tx).await?;
        }
        tx.commit().await?;
    }
    Ok(())
}
#[cfg(test)]
mod tests;
