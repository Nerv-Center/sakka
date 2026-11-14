//! Retained source locations and identity-scoped purge after publication work.
//! Active export captures and unresolved table sources prevent purge; file cleanup
//! belongs to callers and is limited to the returned source hashes.
use super::*;

pub async fn retained_source_locations(
    pool: &Pool,
    actor: &DocumentReader,
    post: &str,
) -> Result<Vec<PostLocation>, DocumentError> {
    valid_id(post)?;
    let mut tx = pool.begin().await?;
    let head = load_retained_head(&mut tx, post).await?;
    authorize(
        &mut tx,
        actor.user_id,
        &head.location(),
        Some(head.owner_id),
    )
    .await?;
    let rows: Vec<(String, String, String)> = sqlx::query_as(sq(
        "SELECT DISTINCT space,category,slug FROM post_document_revisions WHERE post_id=$1 \
         UNION SELECT space,category,slug FROM post_document_heads WHERE post_id=$2",
    ))
    .bind(post)
    .bind(post)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let mut locations = Vec::with_capacity(rows.len());
    for (space, category, slug) in rows {
        let location = PostLocation {
            space,
            category,
            slug,
        };
        valid_stored_location(&location)?;
        locations.push(location);
    }
    Ok(locations)
}

#[derive(Debug)]
pub struct PurgedPost {
    pub location: PostLocation,
    pub known_hashes: Vec<String>,
}

/// Remove a tombstone and its history once publication work and export captures
/// no longer need it. The queue lock prevents publication admission during purge.
pub async fn purge_retained_document(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
) -> Result<PurgedPost, DocumentError> {
    valid_id(post)?;
    let expected = revision(expected)?;
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    let head = lock_writable_head(&mut tx, &actor, post, HeadScope::Retained).await?;
    let role: Option<String> = sqlx::query_scalar(sq("SELECT role FROM users WHERE id=$1"))
        .bind(actor.user_id())
        .fetch_optional(&mut **tx)
        .await?;
    if role.as_deref() != Some("admin") {
        return Err(DocumentError::Denied);
    }
    if head.deleted_at.is_none() || head.draft_revision != expected {
        return Err(DocumentError::Conflict);
    }
    if publishing_in(&mut tx, post).await? {
        return Err(DocumentError::Invalid(
            "Publication work must finish before purge".into(),
        ));
    }
    for (table, reason) in [
        (
            "post_export_inputs",
            "Export generation still refers to this source",
        ),
        (
            "post_export_routes",
            "Export generation still refers to this source",
        ),
        (
            "table_source_candidates",
            "Table source candidate must be resolved before purge",
        ),
    ] {
        let sql = format!("SELECT CAST(1 AS BIGINT) FROM {table} WHERE post_id=$1 LIMIT 1");
        let found: Option<i64> = sqlx::query_scalar(sq(&sql))
            .bind(post)
            .fetch_optional(&mut **tx)
            .await?;
        if found.is_some() {
            return Err(DocumentError::Invalid(reason.into()));
        }
    }
    // A generation can capture this identity even when it exports no route.
    let captured: Option<i64> = sqlx::query_scalar(sq(
        "SELECT CAST(1 AS BIGINT) FROM post_export_generations WHERE receipt_json LIKE $1 LIMIT 1",
    ))
    .bind(format!("%{post}%"))
    .fetch_optional(&mut **tx)
    .await?;
    if captured.is_some() {
        return Err(DocumentError::Invalid(
            "Retained export generation still refers to this source".into(),
        ));
    }
    let session_candidate: Option<i64> = sqlx::query_scalar(sq(
        "SELECT CAST(1 AS BIGINT) FROM table_source_candidates c \
         JOIN authoring_sessions s ON s.owner_id=c.owner_id AND s.space_slug=c.space_slug AND s.draft_session_id=c.draft_session_id \
         WHERE s.adopted_post_id=$1 LIMIT 1",
    ))
    .bind(post)
    .fetch_optional(&mut **tx)
    .await?;
    if session_candidate.is_some() {
        return Err(DocumentError::Invalid(
            "Table source candidate must be resolved before purge".into(),
        ));
    }
    let known_hashes: Vec<String> = sqlx::query_scalar(sq(
        "SELECT source_hash FROM post_document_revisions WHERE post_id=$1 UNION SELECT source_hash FROM post_document_versions WHERE post_id=$2 ORDER BY source_hash",
    ))
    .bind(post)
    .bind(post)
    .fetch_all(&mut **tx)
    .await?;
    delete_record_rows_in(&mut tx, post).await?;
    let changed = sqlx::query(sq("DELETE FROM post_document_heads WHERE post_id=$1 AND draft_revision=$2 AND deleted_at IS NOT NULL"))
        .bind(post).bind(expected).execute(&mut **tx).await?;
    if changed.rows_affected() != 1 {
        return Err(DocumentError::Conflict);
    }
    let location = head.location();
    if crate::posts::managed_at_in(
        &mut **tx,
        &location.space,
        &location.category,
        &location.slug,
    )
    .await?
    .is_none()
    {
        crate::posts::forget_trashed_row_in(
            &mut **tx,
            &location.space,
            &location.category,
            &location.slug,
        )
        .await
        .map_err(DocumentError::Storage)?;
    }
    tx.commit().await?;
    Ok(PurgedPost {
        location,
        known_hashes,
    })
}

pub(super) async fn delete_record_rows_in(
    tx: &mut Tx<'_>,
    post: &str,
) -> Result<(), DocumentError> {
    let resource: Option<i64> = sqlx::query_scalar(sq(
        "SELECT id FROM post_publication_resources WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_optional(&mut **tx)
    .await?;
    sqlx::query(sq(
        "DELETE FROM authoring_sessions WHERE adopted_post_id=$1",
    ))
    .bind(post)
    .execute(&mut **tx)
    .await?;
    for table in [
        "post_schedule_requests",
        "post_document_schedules",
        "post_document_creation_receipts",
        "post_document_save_receipts",
        "post_document_draft_slots",
        "post_document_binding_proofs",
        "post_document_catalog",
        "post_publication_claims",
    ] {
        let sql = format!("DELETE FROM {table} WHERE post_id=$1");
        sqlx::query(sq(&sql)).bind(post).execute(&mut **tx).await?;
    }
    if let Some(resource) = resource {
        sqlx::query(sq(
            "DELETE FROM publication_operations WHERE resource_kind='post' AND resource_id=$1",
        ))
        .bind(resource)
        .execute(&mut **tx)
        .await?;
    }
    for table in [
        "post_public_retirements",
        "post_publication_resources",
        "post_published_sources",
        "post_route_reservations",
        "post_document_versions",
        "post_document_revisions",
    ] {
        let sql = format!("DELETE FROM {table} WHERE post_id=$1");
        sqlx::query(sq(&sql)).bind(post).execute(&mut **tx).await?;
    }
    Ok(())
}
