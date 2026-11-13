//! Record moves retain published identity; legacy writes cannot claim managed routes.
//! Publication indexing carries existing rows without deleting another address's data.
use crate::content_references::Connection;
use crate::post_documents::{DocumentError, PostLocation};
use crate::posts::PostRow;
use crate::sq;
use sakka_content::content::published_inputs::PublishedPostInput;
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
pub(crate) async fn carry_record_in(
    conn: &mut Connection,
    from: &PostLocation,
    to: &PostLocation,
) -> Result<Option<String>, DocumentError> {
    let post: Option<String> = sqlx::query_scalar(sq(
        "SELECT post_id FROM post_document_heads WHERE space=$1 AND category=$2 AND slug=$3 AND deleted_at IS NULL",
    ))
    .bind(&from.space).bind(&from.category).bind(&from.slug)
    .fetch_optional(&mut *conn).await?;
    let Some(post) = post else {
        return if managed_at_in(conn, &from.space, &from.category, &from.slug)
            .await?
            .is_none()
        {
            Ok(None)
        } else {
            Err(DocumentError::Conflict)
        };
    };
    if from.space != to.space {
        return Err(DocumentError::CrossSpaceMove);
    }
    let pending: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM publication_operations o JOIN post_publication_resources r ON r.id=o.resource_id WHERE o.resource_kind='post' AND r.post_id=$1 AND o.status IN ('queued','building')",
    )).bind(&post).fetch_one(&mut *conn).await?;
    if pending != 0 {
        return Err(DocumentError::PublishingInProgress);
    }
    sqlx::query(sq(
        "UPDATE post_document_heads SET category=$1,slug=$2,category_key=$3,slug_key=$4,address_follows_title=FALSE WHERE post_id=$5",
    )).bind(&to.category).bind(&to.slug).bind(portable_key(&to.category)).bind(portable_key(&to.slug))
        .bind(&post).execute(&mut *conn).await?;
    let (published_revision, baseline): (Option<i64>, Option<i64>) = sqlx::query_as(sq(
        "SELECT published_revision,legacy_baseline_revision FROM post_document_heads WHERE post_id=$1",
    )).bind(&post).fetch_one(&mut *conn).await?;
    let mut reserve_destination = false;
    if published_revision.is_none()
        && let Some(old) = baseline
    {
        let next = crate::post_documents::allocate_revision_on(conn, &post).await?;
        sqlx::query(sq(
            "INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) SELECT post_id,$1,$2,$3,$4,raw_post,source_hash,created_by,created_at FROM post_document_revisions WHERE post_id=$5 AND revision=$6",
        )).bind(next).bind(&to.space).bind(&to.category).bind(&to.slug).bind(&post).bind(old).execute(&mut *conn).await?;
        sqlx::query(sq(
            "UPDATE post_document_heads SET legacy_baseline_revision=$1 WHERE post_id=$2",
        ))
        .bind(next)
        .bind(&post)
        .execute(&mut *conn)
        .await?;
        reserve_destination = true;
    }
    let published: Option<String> = sqlx::query_scalar(sq(
        "SELECT input_json FROM post_published_sources WHERE post_id=$1",
    ))
    .bind(&post)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(json) = published {
        let mut input: PublishedPostInput =
            serde_json::from_str(&json).map_err(|e| DocumentError::Storage(e.into()))?;
        input.location = to.clone();
        input.validate()?;
        let json = serde_json::to_string(&input).map_err(|e| DocumentError::Storage(e.into()))?;
        sqlx::query(sq(
            "UPDATE post_published_sources SET category=$1,slug=$2,input_json=$3 WHERE post_id=$4",
        ))
        .bind(&to.category)
        .bind(&to.slug)
        .bind(json)
        .bind(&post)
        .execute(&mut *conn)
        .await?;
        reserve_destination = true;
    }
    if reserve_destination {
        sqlx::query(sq(
            "INSERT INTO post_route_reservations(space,category,slug,post_id,category_key,slug_key) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(space,category,slug) DO NOTHING",
        )).bind(&to.space).bind(&to.category).bind(&to.slug).bind(&post)
            .bind(portable_key(&to.category)).bind(portable_key(&to.slug)).execute(&mut *conn).await?;
    }
    Ok(Some(post))
}

/// Exact active-head file state; the caller holds current content-write authority.
pub async fn read_move_file_state_in(
    conn: &mut Connection,
    from: &PostLocation,
) -> Result<Option<(Option<i64>, bool)>, sqlx::Error> {
    sqlx::query_as(sq(
        "SELECT live_version,file_removed FROM post_document_heads WHERE space=$1 AND category=$2 AND slug=$3 AND deleted_at IS NULL",
    )).bind(&from.space).bind(&from.category).bind(&from.slug).fetch_optional(conn).await
}

/// Retain all indexed fields when moving a source that has no file.
/// The caller holds current content-write authority for this address.
pub async fn read_move_row_in(
    conn: &mut Connection,
    from: &PostLocation,
) -> Result<PostRow, sqlx::Error> {
    sqlx::query_as(sq(
        "SELECT * FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(&from.space)
    .bind(&from.category)
    .bind(&from.slug)
    .fetch_one(conn)
    .await
}

/// Draft source supplies a fileless move's response without replacing its index.
/// The caller holds current content-write authority for this address.
pub async fn read_move_draft_source_in(
    conn: &mut Connection,
    from: &PostLocation,
) -> Result<String, sqlx::Error> {
    sqlx::query_scalar(sq(
        "SELECT r.raw_post FROM post_document_heads h JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=h.draft_revision WHERE h.space=$1 AND h.category=$2 AND h.slug=$3 AND h.deleted_at IS NULL",
    )).bind(&from.space).bind(&from.category).bind(&from.slug).fetch_one(conn).await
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

/// Publication indexes captured source while preserving address-bound access identity.
pub(crate) async fn index_published_in(
    conn: &mut Connection,
    input: &PublishedPostInput,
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
            if managed_at_in(conn, &space, &category, &slug)
                .await?
                .as_deref()
                != Some(input.post_id.as_str())
            {
                continue;
            }
            let old_row: Option<PostRow> = sqlx::query_as(sq(
                "SELECT * FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
            ))
            .bind(&space)
            .bind(&category)
            .bind(&slug)
            .fetch_optional(&mut *conn)
            .await?;
            let target: Option<String> = sqlx::query_scalar(sq(
                "SELECT slug FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
            ))
            .bind(&input.location.space)
            .bind(&input.location.category)
            .bind(&input.location.slug)
            .fetch_optional(&mut *conn)
            .await?;
            if let Some(mut row) = old_row.filter(|_| target.is_none()) {
                row.space = input.location.space.clone();
                row.category = input.location.category.clone();
                row.slug = input.location.slug.clone();
                crate::posts::mutations::relocate_row_in(conn, &space, &category, &slug, &row)
                    .await?;
            }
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
