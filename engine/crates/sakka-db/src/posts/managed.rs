//! Record moves retain published identity; legacy writes cannot claim managed routes.
//! Publication indexing carries existing rows without deleting another address's data.
use std::collections::HashSet;

use crate::content_references::Connection;
use crate::post_documents::{DocumentError, PostLocation};
use crate::posts::PostRow;
use crate::sq;
use sakka_content::content::published_inputs::PublishedPostInput;
use sakka_content::navigation::routes::portable_key;

/// Slugs of one category that editor records hold.
pub struct ManagedSlugs {
    keys: HashSet<String>,
    exact: HashSet<String>,
    active: HashSet<String>,
}

fn fold_managed(
    rows: Vec<(String, Option<String>, String, Option<String>, bool, bool)>,
    category: &str,
) -> ManagedSlugs {
    let category_key = portable_key(category);
    let mut keys = HashSet::new();
    let mut exact = HashSet::new();
    let mut active = HashSet::new();
    for (slug, slug_key, row_category, row_category_key, live, head) in rows {
        if row_category_key.as_deref() == Some(category_key.as_str())
            && let Some(slug_key) = slug_key
        {
            keys.insert(slug_key);
        }
        if row_category == category {
            exact.insert(slug.clone());
            if head && live {
                active.insert(slug);
            }
        }
    }
    ManagedSlugs {
        keys,
        exact,
        active,
    }
}

fn push_bound_list(query: &mut sqlx::QueryBuilder<crate::Db>, values: &[String]) {
    for (index, value) in values.iter().enumerate() {
        if index != 0 {
            query.push(", ");
        }
        query.push_bind(value);
    }
}

impl ManagedSlugs {
    pub fn holds(&self, slug: &str) -> bool {
        self.keys.contains(&portable_key(slug)) || self.exact.contains(slug)
    }

    pub fn active_here(&self, slug: &str) -> bool {
        self.active.contains(slug)
    }
}

/// Read the retained editor identities in one category.
pub async fn managed_slugs_in_category_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
) -> Result<ManagedSlugs, sqlx::Error> {
    let rows: Vec<(String, Option<String>, String, Option<String>, bool, bool)> =
        sqlx::query_as(sq(
            "SELECT slug,slug_key,category,category_key,deleted_at IS NULL AS live,TRUE AS head
 FROM post_document_heads WHERE space=$1 AND (category_key=$2 OR category=$3)
 UNION ALL
 SELECT slug,slug_key,category,category_key,FALSE,FALSE
 FROM post_route_reservations WHERE space=$1 AND (category_key=$2 OR category=$3)",
        ))
        .bind(space)
        .bind(portable_key(category))
        .bind(category)
        .fetch_all(&mut *conn)
        .await?;
    Ok(fold_managed(rows, category))
}

/// Read retained editor identities for only the requested category slugs.
pub async fn managed_slugs_among_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
    slugs: &[String],
) -> Result<ManagedSlugs, sqlx::Error> {
    if slugs.is_empty() {
        return Ok(ManagedSlugs {
            keys: HashSet::new(),
            exact: HashSet::new(),
            active: HashSet::new(),
        });
    }
    let slug_keys: Vec<String> = slugs.iter().map(|slug| portable_key(slug)).collect();
    let mut query = sqlx::QueryBuilder::<crate::Db>::new(
        "SELECT slug,slug_key,category,category_key,deleted_at IS NULL AS live,TRUE AS head
 FROM post_document_heads WHERE space=",
    );
    query
        .push_bind(space)
        .push(" AND (category_key=")
        .push_bind(portable_key(category))
        .push(" OR category=")
        .push_bind(category)
        .push(") AND (slug IN (");
    push_bound_list(&mut query, slugs);
    query.push(") OR slug_key IN (");
    push_bound_list(&mut query, &slug_keys);
    query.push(
        ") )
 UNION ALL
 SELECT slug,slug_key,category,category_key,FALSE,FALSE
 FROM post_route_reservations WHERE space=",
    );
    query
        .push_bind(space)
        .push(" AND (category_key=")
        .push_bind(portable_key(category))
        .push(" OR category=")
        .push_bind(category)
        .push(") AND (slug IN (");
    push_bound_list(&mut query, slugs);
    query.push(") OR slug_key IN (");
    push_bound_list(&mut query, &slug_keys);
    query.push(") )");
    let rows = query
        .build_query_as::<(String, Option<String>, String, Option<String>, bool, bool)>()
        .fetch_all(&mut *conn)
        .await?;
    Ok(fold_managed(rows, category))
}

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
        let json = published_input_at(&json, to)?;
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

fn published_input_at(json: &str, to: &PostLocation) -> Result<String, DocumentError> {
    let mut input: PublishedPostInput =
        serde_json::from_str(json).map_err(|e| DocumentError::Storage(e.into()))?;
    input.location = to.clone();
    input.validate()?;
    serde_json::to_string(&input).map_err(|e| DocumentError::Storage(e.into()))
}

/// Carry a category's retained editor identities under the caller's write transaction.
/// Published inputs and Trash addresses follow; immutable history keeps its identity.
pub async fn carry_category_records_in(
    conn: &mut Connection,
    space: &str,
    from: &str,
    to: &str,
) -> Result<u64, DocumentError> {
    let heads: Vec<(String, String, Option<i64>, Option<i64>, Option<i64>)> = sqlx::query_as(sq(
        "SELECT post_id,slug,deleted_at,published_revision,legacy_baseline_revision FROM post_document_heads WHERE space=$1 AND (category_key=$2 OR category=$3)",
    )).bind(space).bind(portable_key(from)).bind(from).fetch_all(&mut *conn).await?;
    let reservations: Vec<(String, String, String)> = sqlx::query_as(sq(
        "SELECT category,slug,post_id FROM post_route_reservations WHERE space=$1 AND (category_key=$2 OR category=$3)",
    )).bind(space).bind(portable_key(from)).bind(from).fetch_all(&mut *conn).await?;
    if category_publishing_in(conn, space, from).await? {
        return Err(DocumentError::PublishingInProgress);
    }
    for (post, slug, deleted, _, _) in &heads {
        if !check_head_destination_in(conn, space, to, post, slug, *deleted).await? {
            return Err(DocumentError::AddressInUse);
        }
    }
    for (post, slug, deleted, published, baseline) in &heads {
        carry_head_in(
            conn, space, from, to, post, slug, *deleted, *published, *baseline,
        )
        .await?;
    }
    let categories: Vec<String> = sqlx::query_scalar(sq(
        "SELECT DISTINCT category FROM post_published_sources WHERE space=$1",
    ))
    .bind(space)
    .fetch_all(&mut *conn)
    .await?;
    let from_key = portable_key(from);
    for category in categories {
        if category != from && portable_key(&category) != from_key {
            continue;
        }
        let sources: Vec<(String, String, String)> = sqlx::query_as(sq(
            "SELECT post_id,slug,input_json FROM post_published_sources WHERE space=$1 AND category=$2",
        ))
        .bind(space)
        .bind(category)
        .fetch_all(&mut *conn)
        .await?;
        for (post, slug, json) in sources {
            carry_published_source_in(conn, space, to, post, slug, json).await?;
        }
    }
    for (category, slug, post) in reservations {
        let owns_destination: bool = sqlx::query_scalar(sq(
            "WITH destination AS (SELECT $1 AS post_id,$2 AS space,$3 AS category,$4 AS slug)
 SELECT EXISTS(SELECT 1 FROM post_document_heads h CROSS JOIN destination d WHERE h.post_id=d.post_id AND h.space=d.space AND h.category=d.category AND h.slug=d.slug)
 OR EXISTS(SELECT 1 FROM post_published_sources s CROSS JOIN destination d WHERE s.post_id=d.post_id AND s.space=d.space AND s.category=d.category AND s.slug=d.slug)",
        ))
        .bind(&post)
        .bind(space)
        .bind(to)
        .bind(&slug)
        .fetch_one(&mut *conn)
        .await?;
        if owns_destination {
            carry_reservation_in(conn, space, to, category, slug, post).await?;
        }
    }
    Ok(heads.len() as u64)
}

#[derive(Debug, PartialEq, Eq)]
pub enum CarryBatch {
    Carried { done: bool },
    Collision { slug: String },
}

pub async fn carry_category_records_batch_in(
    conn: &mut Connection,
    space: &str,
    from: &str,
    to: &str,
    limit: i64,
) -> Result<CarryBatch, DocumentError> {
    if category_publishing_in(conn, space, from).await? {
        return Err(DocumentError::PublishingInProgress);
    }
    let heads: Vec<(String, String, Option<i64>, Option<i64>, Option<i64>)> = sqlx::query_as(sq(
        "SELECT post_id,slug,deleted_at,published_revision,legacy_baseline_revision
 FROM post_document_heads WHERE space=$1 AND (category_key=$2 OR category=$3)
 ORDER BY post_id LIMIT $4",
    ))
    .bind(space)
    .bind(portable_key(from))
    .bind(from)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;
    for (post, slug, deleted, _, _) in &heads {
        if !check_head_destination_in(conn, space, to, post, slug, *deleted).await? {
            return Ok(CarryBatch::Collision { slug: slug.clone() });
        }
    }
    for (post, slug, deleted, published, baseline) in &heads {
        carry_head_in(
            conn, space, from, to, post, slug, *deleted, *published, *baseline,
        )
        .await?;
    }
    let mut remaining = limit - heads.len() as i64;
    if heads.len() as i64 == limit {
        return Ok(CarryBatch::Carried { done: false });
    }

    let categories: Vec<String> = sqlx::query_scalar(sq(
        "SELECT DISTINCT category FROM post_published_sources WHERE space=$1",
    ))
    .bind(space)
    .fetch_all(&mut *conn)
    .await?;
    let from_key = portable_key(from);
    let mut categories: Vec<String> = categories
        .into_iter()
        .filter(|category| category == from || portable_key(category) == from_key)
        .collect();
    categories.sort();
    for category in categories {
        let sources: Vec<(String, String, String)> = sqlx::query_as(sq(
            "SELECT post_id,slug,input_json FROM post_published_sources
 WHERE space=$1 AND category=$2 ORDER BY post_id LIMIT $3",
        ))
        .bind(space)
        .bind(category)
        .bind(remaining)
        .fetch_all(&mut *conn)
        .await?;
        let count = sources.len() as i64;
        for (post, slug, json) in sources {
            carry_published_source_in(conn, space, to, post, slug, json).await?;
        }
        if count == remaining {
            return Ok(CarryBatch::Carried { done: false });
        }
        remaining -= count;
    }

    let reservations: Vec<(String, String, String)> = sqlx::query_as(sq(
        "SELECT r.category,r.slug,r.post_id FROM post_route_reservations r
 WHERE r.space=$1 AND (r.category_key=$2 OR r.category=$3)
   AND (EXISTS(SELECT 1 FROM post_document_heads h
               WHERE h.post_id=r.post_id AND h.space=r.space
                 AND h.category=$4 AND h.slug=r.slug)
        OR EXISTS(SELECT 1 FROM post_published_sources s
                  WHERE s.post_id=r.post_id AND s.space=r.space
                    AND s.category=$4 AND s.slug=r.slug))
 ORDER BY r.post_id,r.category,r.slug LIMIT $5",
    ))
    .bind(space)
    .bind(portable_key(from))
    .bind(from)
    .bind(to)
    .bind(remaining)
    .fetch_all(&mut *conn)
    .await?;
    let count = reservations.len() as i64;
    for (category, slug, post) in reservations {
        carry_reservation_in(conn, space, to, category, slug, post).await?;
    }
    if count == remaining {
        return Ok(CarryBatch::Carried { done: false });
    }
    Ok(CarryBatch::Carried { done: true })
}

async fn check_head_destination_in(
    conn: &mut Connection,
    space: &str,
    to: &str,
    post: &str,
    slug: &str,
    deleted: Option<i64>,
) -> Result<bool, DocumentError> {
    if managed_at_in(conn, space, to, slug)
        .await?
        .is_some_and(|held| held != post)
    {
        return Ok(false);
    }
    let rows: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(space)
    .bind(to)
    .bind(slug)
    .fetch_one(&mut *conn)
    .await?;
    Ok(!(rows != 0
        || (deleted.is_some()
            && crate::content_references::owned(
                &mut *conn,
                "post",
                space,
                to,
                slug,
                crate::content_references::ReferenceState::Trashed,
            )
            .await?
            .is_some())))
}

async fn carry_head_in(
    conn: &mut Connection,
    space: &str,
    from: &str,
    to: &str,
    post: &str,
    slug: &str,
    deleted: Option<i64>,
    published: Option<i64>,
    baseline: Option<i64>,
) -> Result<(), DocumentError> {
    sqlx::query(sq(
        "UPDATE post_document_heads SET category=$1,category_key=$2 WHERE post_id=$3",
    ))
    .bind(to)
    .bind(portable_key(to))
    .bind(post)
    .execute(&mut *conn)
    .await?;
    if published.is_none()
        && let Some(old) = baseline
    {
        let stored: String = sqlx::query_scalar(sq(
            "SELECT category FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
        ))
        .bind(post)
        .bind(old)
        .fetch_one(&mut *conn)
        .await?;
        if stored == from {
            let next = crate::post_documents::allocate_revision_on(conn, post).await?;
            sqlx::query(sq(
                "INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) SELECT post_id,$1,$2,$3,$4,raw_post,source_hash,created_by,created_at FROM post_document_revisions WHERE post_id=$5 AND revision=$6",
            )).bind(next).bind(space).bind(to).bind(slug).bind(post).bind(old).execute(&mut *conn).await?;
            sqlx::query(sq(
                "UPDATE post_document_heads SET legacy_baseline_revision=$1 WHERE post_id=$2",
            ))
            .bind(next)
            .bind(post)
            .execute(&mut *conn)
            .await?;
        }
    }
    if deleted.is_some()
        && let Some(reference) = crate::content_references::owned(
            &mut *conn,
            "post",
            space,
            from,
            slug,
            crate::content_references::ReferenceState::Trashed,
        )
        .await?
    {
        let result = sqlx::query(sq(
            "UPDATE content_references SET category=$1 WHERE key=$2 AND state=1",
        ))
        .bind(to)
        .bind(&reference.key)
        .execute(&mut *conn)
        .await?;
        if result.rows_affected() != 1 {
            return Err(DocumentError::Storage(anyhow::anyhow!(
                "Trash reference changed during category move"
            )));
        }
    }
    Ok(())
}

async fn carry_published_source_in(
    conn: &mut Connection,
    space: &str,
    to: &str,
    post: String,
    slug: String,
    json: String,
) -> Result<(), DocumentError> {
    let json = published_input_at(
        &json,
        &PostLocation {
            space: space.into(),
            category: to.into(),
            slug,
        },
    )?;
    sqlx::query(sq(
        "UPDATE post_published_sources SET category=$1,input_json=$2 WHERE post_id=$3",
    ))
    .bind(to)
    .bind(json)
    .bind(post)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

async fn carry_reservation_in(
    conn: &mut Connection,
    space: &str,
    to: &str,
    category: String,
    slug: String,
    post: String,
) -> Result<(), DocumentError> {
    sqlx::query(sq(
        "INSERT INTO post_route_reservations(space,category,slug,post_id,category_key,slug_key) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(space,category,slug) DO NOTHING",
    ))
    .bind(space)
    .bind(to)
    .bind(&slug)
    .bind(&post)
    .bind(portable_key(to))
    .bind(portable_key(&slug))
    .execute(&mut *conn)
    .await?;
    sqlx::query(sq(
        "DELETE FROM post_route_reservations WHERE space=$1 AND category=$2 AND slug=$3 AND post_id=$4",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .bind(post)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Active editor slugs in a category, including records with no content file.
/// The caller holds the content-write transaction for relocation.
pub async fn active_heads_in_category_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(sq(
        "SELECT slug FROM post_document_heads WHERE space=$1 AND (category_key=$2 OR category=$3) AND deleted_at IS NULL ORDER BY slug",
    )).bind(space).bind(portable_key(category)).bind(category).fetch_all(conn).await
}

/// Read a bounded page of active editor slugs, excluding already selected files.
pub async fn active_heads_in_category_page_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
    excluding: &[String],
    limit: i64,
) -> Result<Vec<String>, sqlx::Error> {
    let mut query =
        sqlx::QueryBuilder::<crate::Db>::new("SELECT slug FROM post_document_heads WHERE space=");
    query
        .push_bind(space)
        .push(" AND (category_key=")
        .push_bind(portable_key(category))
        .push(" OR category=")
        .push_bind(category)
        .push(") AND deleted_at IS NULL");
    if !excluding.is_empty() {
        query.push(" AND slug NOT IN (");
        push_bound_list(&mut query, excluding);
        query.push(")");
    }
    query.push(" ORDER BY slug LIMIT ").push_bind(limit);
    query
        .build_query_scalar::<String>()
        .fetch_all(&mut *conn)
        .await
}

/// Whether the live copy of the active head is a draft (`None` without one) and
/// whether its file was removed; the caller holds current content-write authority.
pub async fn read_move_file_state_in(
    conn: &mut Connection,
    from: &PostLocation,
) -> Result<Option<(Option<bool>, bool)>, sqlx::Error> {
    sqlx::query_as(sq(
        "SELECT v.draft,h.file_removed FROM post_document_heads h LEFT JOIN post_document_versions v ON v.post_id=h.post_id AND v.version=h.live_version WHERE h.space=$1 AND h.category=$2 AND h.slug=$3 AND h.deleted_at IS NULL",
    )).bind(&from.space).bind(&from.category).bind(&from.slug).fetch_optional(conn).await
}

/// Whether the site's exports hold a file for the active post at `from`:
/// it has a live version, its file was not removed outside the editor,
/// and the Trash did not retire its public source. `None` when no active
/// post is at `from`. The caller holds current content-write authority.
pub async fn read_move_expects_file_in(
    conn: &mut Connection,
    from: &PostLocation,
) -> Result<Option<bool>, sqlx::Error> {
    sqlx::query_scalar(sq(
        "SELECT h.live_version IS NOT NULL AND h.file_removed=FALSE AND NOT EXISTS(SELECT 1 FROM post_public_retirements t WHERE t.post_id=h.post_id) FROM post_document_heads h WHERE h.space=$1 AND h.category=$2 AND h.slug=$3 AND h.deleted_at IS NULL",
    ))
    .bind(&from.space)
    .bind(&from.category)
    .bind(&from.slug)
    .fetch_optional(conn)
    .await
}

/// Whether `raw`, the file of the active post at `from`, is text that the site
/// wrote or recorded for it, when the post was taken off the site. `None` while
/// the site may show the post, and when no active post is at `from`. A
/// withdrawal whose build failed leaves the public text in the file, so a move
/// removes such a file and keeps one that somebody changed outside the site.
/// The caller holds current content-write authority for this address.
pub async fn read_withdrawn_file_in(
    conn: &mut Connection,
    from: &PostLocation,
    raw: &str,
) -> Result<Option<bool>, DocumentError> {
    // A post taken over from a file has its public text in the baseline until
    // it has a live version.
    let withdrawn: Option<(String, Option<String>)> = sqlx::query_as(sq(
        "SELECT h.post_id,COALESCE(v.source_hash,b.source_hash) FROM post_document_heads h JOIN post_public_retirements t ON t.post_id=h.post_id LEFT JOIN post_document_versions v ON v.post_id=h.post_id AND v.version=h.live_version LEFT JOIN post_document_revisions b ON b.post_id=h.post_id AND b.revision=h.legacy_baseline_revision WHERE h.space=$1 AND h.category=$2 AND h.slug=$3 AND h.deleted_at IS NULL",
    ))
    .bind(&from.space)
    .bind(&from.category)
    .bind(&from.slug)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((post, live_hash)) = withdrawn else {
        return Ok(None);
    };
    // An outside edit of a withdrawn post is recorded as a draft of its text.
    if live_hash.is_some_and(|live| {
        live == crate::post_documents::source_hash(raw)
            || crate::post_documents::is_drafted_as(raw, &live)
    }) {
        return Ok(Some(true));
    }
    crate::post_exports::contains_source_in(conn, &post, raw)
        .await
        .map(Some)
        .map_err(DocumentError::Storage)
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

/// The slugs of the posts at `space`/`category` whose index row is a draft,
/// so readers have no version of them. A category delete keeps the index row
/// of an editor-managed post, so this row says whether the moved post is one.
pub async fn draft_slugs_in_category_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
) -> Result<HashSet<String>, sqlx::Error> {
    let slugs: Vec<String> = sqlx::query_scalar(sq(
        "SELECT slug FROM posts WHERE space=$1 AND category=$2 AND draft=TRUE",
    ))
    .bind(space)
    .bind(category)
    .fetch_all(conn)
    .await?;
    Ok(slugs.into_iter().collect())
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

/// The refusal of a change to a category while a post in it is published.
pub(crate) const CATEGORY_IS_PUBLISHING: &str =
    "A post in this category is being published. Try again in a moment.";

pub(crate) async fn guard_category_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
) -> Result<(), sqlx::Error> {
    if category_publishing_in(conn, space, category).await? {
        return Err(sqlx::Error::Protocol(CATEGORY_IS_PUBLISHING.into()));
    }
    Ok(())
}

pub async fn category_publishing_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
) -> Result<bool, sqlx::Error> {
    let n: i64 = sqlx::query_scalar(sq("WITH requested AS (SELECT $1 AS space,$2 AS category,$3 AS category_key)
 SELECT COUNT(*) FROM publication_operations o JOIN post_publication_resources resource ON resource.id=o.resource_id
 WHERE o.resource_kind='post' AND o.status IN ('queued','building') AND resource.post_id IN (
 SELECT h.post_id FROM requested q CROSS JOIN post_document_heads h WHERE h.space=q.space AND (h.category_key=q.category_key OR h.category=q.category)
 UNION SELECT r.post_id FROM requested q CROSS JOIN post_route_reservations r WHERE r.space=q.space AND (r.category_key=q.category_key OR r.category=q.category)
 )"))
        .bind(space).bind(category).bind(portable_key(category)).fetch_one(conn).await?;
    Ok(n != 0)
}

pub(crate) async fn category_has_heads_in(
    conn: &mut Connection,
    space: &str,
    category: &str,
) -> Result<bool, sqlx::Error> {
    let n: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM post_document_heads WHERE space=$1 AND (category_key=$2 OR category=$3)",
    )).bind(space).bind(portable_key(category)).bind(category).fetch_one(conn).await?;
    Ok(n != 0)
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
