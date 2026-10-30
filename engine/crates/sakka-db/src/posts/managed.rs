//! Legacy writes cannot claim locations retained by managed authoring or publication.
use crate::content_references::Connection;
use crate::sq;
use sakka_content::navigation::routes::portable_key;
/// Return the retained document identity, including tombstones and public route claims.
pub async fn managed_at_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(sq("WITH requested AS (SELECT $1 AS space,$2 AS category,$3 AS slug,$4 AS category_key,$5 AS slug_key)
 SELECT post_id FROM (
 SELECT h.post_id,CASE WHEN h.deleted_at IS NULL THEN 0 ELSE 2 END AS priority
 FROM requested q CROSS JOIN post_document_heads h WHERE h.space=q.space AND ((h.category_key=q.category_key AND h.slug_key=q.slug_key) OR (h.category=q.category AND h.slug=q.slug))
 UNION ALL SELECT r.post_id,1 AS priority FROM requested q CROSS JOIN post_route_reservations r
 WHERE r.space=q.space AND ((r.category_key=q.category_key AND r.slug_key=q.slug_key) OR (r.category=q.category AND r.slug=q.slug))
 ) managed ORDER BY priority LIMIT 1"))
        .bind(space).bind(category).bind(slug).bind(portable_key(category)).bind(portable_key(slug))
        .fetch_optional(conn).await
}
/// Reject the legacy mutation before it can alter source bytes or disposable indexes.
pub async fn guard_legacy_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
    slug: &str,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        managed_at_in(conn, space, category, slug).await?.is_none(),
        "Managed post requires the document editor"
    );
    Ok(())
}
pub(crate) async fn guard_category_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
) -> Result<(), sqlx::Error> {
    let n: i64 = sqlx::query_scalar(sq("WITH requested AS (SELECT $1 AS space,$2 AS category,$3 AS category_key)
 SELECT COUNT(*) FROM (
 SELECT h.post_id FROM requested q CROSS JOIN post_document_heads h WHERE h.space=q.space AND (h.category_key=q.category_key OR h.category=q.category)
 UNION SELECT r.post_id FROM requested q CROSS JOIN post_route_reservations r WHERE r.space=q.space AND (r.category_key=q.category_key OR r.category=q.category)
 ) managed"))
        .bind(space).bind(category).bind(portable_key(category)).fetch_one(conn).await?;
    if n != 0 {
        return Err(sqlx::Error::Protocol(
            "Managed posts require individual document moves".into(),
        ));
    }
    Ok(())
}

/// Publication alone replaces the disposable metadata row from its exact captured source.
pub(crate) async fn index_published_in(
    conn: &mut Connection,
    input: &sakka_content::content::published_inputs::PublishedPostInput,
) -> anyhow::Result<()> {
    input.validate()?;
    let owner: Option<i64> = sqlx::query_scalar(sq(
        "SELECT owner_id FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&input.post_id)
    .fetch_one(&mut *conn)
    .await?;
    let old:Vec<(String,String,String)>=sqlx::query_as(sq("SELECT space,category,slug FROM post_published_sources WHERE post_id=$1 UNION SELECT r.space,r.category,r.slug FROM post_document_heads h JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=h.legacy_baseline_revision WHERE h.post_id=$2")).bind(&input.post_id).bind(&input.post_id).fetch_all(&mut *conn).await?;
    for (space, category, slug) in old {
        if (space.as_str(), category.as_str(), slug.as_str())
            != (
                &input.location.space,
                &input.location.category,
                &input.location.slug,
            )
        {
            sqlx::query(sq(
                "DELETE FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
            ))
            .bind(space)
            .bind(category)
            .bind(slug)
            .execute(&mut *conn)
            .await?;
        }
    }
    let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(input.envelope.raw())?;
    let row = super::row_from_fm(
        &input.location.space,
        &input.location.category,
        &input.location.slug,
        &fm,
        std::path::Path::new(""),
        owner,
    );
    super::mutations::upsert_index_in(conn, &row).await
}
