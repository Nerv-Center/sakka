//! Address-scoped public reads select frozen source with one consistent SQL statement.
use super::*;
/// Read one category or address without loading unrelated private or public sources.
pub async fn read_public_inputs(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: Option<&str>,
) -> Result<PublishedInputOverlay, DocumentError> {
    let sql = scoped_sql(slug.is_some());
    let rows: Vec<(
        i32,
        String,
        i64,
        String,
        Option<String>,
        String,
        String,
        String,
    )> = sqlx::query_as(sq(&sql))
        .bind(space)
        .bind(category)
        .bind(slug)
        .bind(sakka_content::navigation::routes::portable_key(category))
        .bind(slug.map(sakka_content::navigation::routes::portable_key))
        .fetch_all(pool)
        .await?;
    let mut overlay = PublishedInputOverlay::default();
    let mut selected = BTreeMap::new();
    for (priority, post, revision, source, expected_hash, space, category, slug) in rows {
        let location = PostLocation {
            space,
            category,
            slug,
        };
        overlay.suppressed.insert(location.clone());
        let input = match priority {
            0 => {
                let input = decode(&source)?;
                if input.location != location
                    || input.post_id != post
                    || input.revision != revision.to_string()
                {
                    return Err(stored("Published source location mismatch"));
                }
                Some(input)
            }
            1 => {
                if expected_hash.as_deref() != Some(hash(&source).as_str()) {
                    return Err(stored("Legacy source hash mismatch"));
                }
                Some(PublishedPostInput::new(
                    post.clone(),
                    revision.to_string(),
                    location,
                    SourceEnvelope::parse(source)?,
                )?)
            }
            _ => None,
        };
        if let Some(input) = input {
            selected.insert(post, input);
        }
    }
    overlay.posts = selected.into_values().collect();
    overlay.validate()?;
    Ok(overlay)
}

fn scoped_sql(single: bool) -> String {
    // Keep unbackfilled exact metadata readable alongside indexed portable claims. A single-address read
    // also binds the slug as equality so its metadata work cannot grow with its category.
    let head_slug = if single {
        " AND h.slug_key=q.slug_key"
    } else {
        ""
    };
    let reserved_slug = if single {
        " AND r.slug_key=q.slug_key"
    } else {
        ""
    };
    let legacy_head_slug = if single { " AND h.slug=q.slug" } else { "" };
    let legacy_reserved_slug = if single { " AND r.slug=q.slug" } else { "" };
    let candidate_slug = if single { " AND c.slug=q.slug" } else { "" };
    let source_slug = if single { " AND s.slug=q.slug" } else { "" };
    let baseline_slug = if single { " AND r.slug=q.slug" } else { "" };
    format!("WITH requested AS (
 SELECT $1 AS space,$2 AS category,CAST($3 AS TEXT) AS slug,$4 AS category_key,CAST($5 AS TEXT) AS slug_key
), claims AS (
 SELECT h.post_id,h.space,h.category,h.slug FROM requested q CROSS JOIN post_document_heads h
 WHERE h.space=q.space AND h.category_key=q.category_key{head_slug}
 UNION ALL SELECT h.post_id,h.space,h.category,h.slug FROM requested q CROSS JOIN post_document_heads h
 WHERE h.space=q.space AND h.category=q.category{legacy_head_slug} AND (h.category_key IS NULL OR h.slug_key IS NULL)
 UNION ALL SELECT r.post_id,r.space,r.category,r.slug FROM requested q CROSS JOIN post_route_reservations r
 WHERE r.space=q.space AND r.category_key=q.category_key{reserved_slug}
 UNION ALL SELECT r.post_id,r.space,r.category,r.slug FROM requested q CROSS JOIN post_route_reservations r
 WHERE r.space=q.space AND r.category=q.category{legacy_reserved_slug} AND (r.category_key IS NULL OR r.slug_key IS NULL)
), candidates AS (SELECT DISTINCT c.post_id FROM requested q CROSS JOIN claims c WHERE c.space=q.space AND c.category=q.category{candidate_slug})
 SELECT priority,post_id,revision,source,expected_hash,space,category,slug FROM (
 SELECT 0 AS priority,s.post_id,s.revision,s.input_json AS source,CAST(NULL AS TEXT) AS expected_hash,s.space,s.category,s.slug
 FROM requested q CROSS JOIN candidates c CROSS JOIN post_published_sources s JOIN post_document_heads h ON h.post_id=s.post_id AND h.published_revision=s.revision
 WHERE s.post_id=c.post_id AND s.space=q.space AND s.category=q.category{source_slug} AND NOT EXISTS(SELECT 1 FROM post_public_retirements t WHERE t.post_id=s.post_id)
 UNION ALL SELECT 1,h.post_id,r.revision,r.raw_post,h.legacy_baseline_hash,r.space,r.category,r.slug
 FROM requested q CROSS JOIN candidates c CROSS JOIN post_document_heads h JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=h.legacy_baseline_revision
 WHERE h.post_id=c.post_id AND h.published_revision IS NULL AND r.space=q.space AND r.category=q.category{baseline_slug} AND NOT EXISTS(SELECT 1 FROM post_public_retirements t WHERE t.post_id=h.post_id)
 UNION ALL SELECT 2,post_id,0,'',NULL,space,category,slug FROM claims
 ) frozen ORDER BY priority")
}

#[cfg(all(test, feature = "sqlite"))]
mod tests;
