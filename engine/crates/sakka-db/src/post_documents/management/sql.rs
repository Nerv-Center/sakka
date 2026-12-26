//! One SQL snapshot applies fresh authority, suppresses duplicate routes, then pages.
use super::{catalog, schedule_blocked};

/// One page of the posts, or of those whose schedule is blocked.
pub(super) fn inventory(in_space: bool, blocked: bool) -> String {
    let order = if in_space {
        "date DESC NULLS LAST,space,category,slug"
    } else {
        "inventory_date_seconds DESC NULLS LAST,inventory_date_nanos DESC,space,category,slug"
    };
    let filter = if blocked { BLOCKED } else { "" };
    select(
        "*",
        &format!("{filter} ORDER BY {order} LIMIT $3 OFFSET $4"),
    )
}

/// How many posts have a blocked schedule.
pub(super) fn blocked_count() -> String {
    select("COUNT(*)", BLOCKED)
}

const BLOCKED: &str = "WHERE status_blocked_at IS NOT NULL";

/// `output` of the posts the user `$1` may see, in the space `$2` or in all,
/// followed by `tail`.
fn select(output: &str, tail: &str) -> String {
    let released = crate::reach::released("p");
    let file_blocked = schedule_blocked::file_time();
    let blocked_for_admin = schedule_blocked::open_to_administrator();
    let shared_draft = "EXISTS(SELECT 1 FROM post_shares share WHERE p.draft=TRUE AND share.user_id=q.user_id AND share.space_slug=p.space AND share.category_slug=p.category AND share.post_slug=p.slug)";
    let managed_blocked = schedule_blocked::managed_time();
    let live_joins = schedule_blocked::LIVE_JOINS;
    let live_draft = schedule_blocked::LIVE_DRAFT;
    let columns = catalog::METADATA_COLUMNS;
    let joins = catalog::METADATA_JOINS;
    format!("WITH requested AS (SELECT CAST($1 AS BIGINT) AS user_id,CAST($2 AS TEXT) AS space),
 writer_heads AS (
 SELECT h.* FROM requested q JOIN users u ON u.id=q.user_id
 JOIN post_document_heads h ON (h.owner_id=q.user_id OR u.role='admin')
 JOIN spaces s ON s.slug=h.space AND s.space_type='blog'
 JOIN space_permissions permission ON permission.space_slug=h.space AND permission.user_id=q.user_id
 WHERE permission.role IN ('author','editor','space-admin') AND (q.space IS NULL OR h.space=q.space)
 ), writer_routes AS (
 SELECT space,category,slug FROM writer_heads
 UNION SELECT route.space,route.category,route.slug FROM writer_heads h JOIN post_route_reservations route ON route.post_id=h.post_id
 )
 SELECT {output} FROM (
 SELECT 0 AS is_managed,p.space,p.category,p.slug,p.title,p.date,p.summary,p.draft,p.sticky,p.visibility,p.publish_at,p.content_type,
 p.parent_category,p.parent_slug,p.tags,p.file_mtime,p.author_id,p.license,p.cover,
 p.date_sort_seconds AS inventory_date_seconds,p.date_sort_nanos AS inventory_date_nanos,
 CAST(NULL AS TEXT) AS managed_post_id,CAST(NULL AS BIGINT) AS managed_revision,
 CAST(NULL AS TEXT) AS catalog_post_id,CAST(NULL AS BIGINT) AS catalog_revision,CAST(NULL AS TEXT) AS catalog_source_hash,
 CAST(NULL AS TEXT) AS catalog_metadata_json,CAST(NULL AS TEXT) AS catalog_metadata_hash,CAST(NULL AS TEXT) AS catalog_content_type,CAST(NULL AS BIGINT) AS catalog_saved_at,
 CAST(NULL AS TEXT) AS catalog_date,CAST(NULL AS BIGINT) AS catalog_date_sort_seconds,CAST(NULL AS INTEGER) AS catalog_date_sort_nanos,
 CAST(NULL AS TEXT) AS canonical_source_hash,
 CAST(NULL AS BIGINT) AS status_live_version,CAST(NULL AS BIGINT) AS status_base_version,CAST(NULL AS TEXT) AS status_draft_hash,
 CAST(NULL AS BIGINT) AS status_version_found,CAST(NULL AS BOOLEAN) AS status_live_draft,CAST(NULL AS TEXT) AS status_live_hash,
 CAST(NULL AS BIGINT) AS status_published_at,CAST(NULL AS BIGINT) AS status_publisher_id,CAST(NULL AS TEXT) AS status_publisher_name,
 CAST(NULL AS TEXT) AS live_title,CAST(NULL AS TEXT) AS live_visibility,CAST(NULL AS TEXT) AS live_publish_at,
 CAST(NULL AS TEXT) AS status_due_at,FALSE AS status_withdrawn,{file_blocked} AS status_blocked_at,
 CASE WHEN p.author_id=q.user_id OR {shared_draft} THEN FALSE WHEN {blocked_for_admin} THEN TRUE ELSE FALSE END AS limited_editing,
 CAST(NULL AS BIGINT) AS status_draft_saved_at,CAST(NULL AS BIGINT) AS newest_slot_saved_at
 FROM requested q CROSS JOIN posts p JOIN spaces s ON s.slug=p.space
 WHERE (q.space IS NULL OR p.space=q.space)
 AND NOT(p.draft=TRUE AND EXISTS(SELECT 1 FROM post_document_heads h WHERE h.space=p.space AND h.category=p.category AND h.slug=p.slug))
 AND (s.visibility='public' OR EXISTS(SELECT 1 FROM space_permissions permission WHERE permission.user_id=q.user_id AND permission.space_slug=p.space))
 AND ((p.draft=FALSE AND (p.visibility='public' OR (p.visibility='unlisted' AND EXISTS(SELECT 1 FROM space_permissions membership WHERE membership.user_id=q.user_id AND membership.space_slug=p.space))) AND {released})
 OR p.author_id=q.user_id OR {shared_draft}
 OR {blocked_for_admin})
 AND NOT EXISTS(SELECT 1 FROM writer_routes route WHERE route.space=p.space AND route.category=p.category AND route.slug=p.slug
 AND NOT EXISTS(SELECT 1 FROM post_document_heads active WHERE active.space=p.space AND active.category=p.category AND active.slug=p.slug AND active.deleted_at IS NULL
 AND NOT EXISTS(SELECT 1 FROM writer_heads writer WHERE writer.post_id=active.post_id)))
 UNION ALL
 SELECT 1,h.space,h.category,h.slug,NULL,c.authored_date,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,h.owner_id,NULL,NULL,
 c.date_sort_seconds,c.date_sort_nanos,h.post_id,h.draft_revision,{columns},
 h.live_version,h.base_version,h.draft_publish_hash,v.version,{live_draft},v.publish_hash,v.published_at,pu.id,COALESCE(pu.display_name,pu.username),
 lp.title,lp.visibility,lp.publish_at,CASE WHEN sch.state='waiting' THEN sch.due_at ELSE NULL END,gone.post_id IS NOT NULL,{managed_blocked},FALSE,r.created_at,
 (SELECT MAX(s.saved_at) FROM post_document_draft_slots s WHERE s.post_id=h.post_id)
 FROM writer_heads h {joins}
 {live_joins}
 LEFT JOIN users pu ON pu.id=v.published_by
 WHERE h.deleted_at IS NULL
 ) inventory {tail}")
}
