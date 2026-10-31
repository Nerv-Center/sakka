//! Protected retained source locations and conservative, identity-scoped purge.
//! Publication provenance and externally observed source references prevent purge.
use super::*;

pub async fn retained_source_locations(
    pool: &Pool,
    actor: &DocumentReader,
    post: &str,
) -> Result<Vec<PostLocation>, DocumentError> {
    valid_id(post)?;
    let mut tx = pool.begin().await?;
    let head = load_retained_head(&mut tx, post, false).await?;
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
        valid_location(&location)?;
        locations.push(location);
    }
    Ok(locations)
}

/// Purge only an unpublished, unreferenced tombstone after the caller has checked
/// every retained source location on disk. Each database gate is rechecked under
/// the queue lock so another publication cannot start during this transaction.
pub async fn purge_retained_document(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
) -> Result<(), DocumentError> {
    valid_id(post)?;
    let expected = revision(expected)?;
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    let head = load_retained_head(&mut tx, post, true).await?;
    authorize(
        &mut tx,
        actor.user_id(),
        &head.location(),
        Some(head.owner_id),
    )
    .await?;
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
    let legacy_baseline: Option<i64> = sqlx::query_scalar(sq(
        "SELECT legacy_baseline_revision FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(&mut **tx)
    .await?;
    if head.published_revision.is_some() || legacy_baseline.is_some() || head.owner_id.is_none() {
        return Err(DocumentError::Invalid(
            "Published or legacy source history must be retained".into(),
        ));
    }
    for (table, reason) in [
        (
            "post_published_sources",
            "Published source must be retained",
        ),
        (
            "post_route_reservations",
            "Public route must be retired before purge",
        ),
        (
            "post_export_routes",
            "Export generation still refers to this source",
        ),
        (
            "post_document_external_proposals",
            "External source proposal must be resolved before purge",
        ),
        (
            "post_document_external_aliases",
            "External source alias must be resolved before purge",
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
    // A normal DELETE enqueues a public removal even for a private draft.
    // Completed captures may already be globally pruned. The durable published
    // head, source and legacy-baseline checks above prove this identity never
    // published: removal and retirement never clear that provenance. Every
    // capture still present must be an exact successful no-op removal.
    let resource: Option<i64> = sqlx::query_scalar(sq(
        "SELECT id FROM post_publication_resources WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(resource) = resource {
        let operations: Vec<(String, String, i64, String, Option<String>)> = sqlx::query_as(sq(
            "SELECT o.id,o.status,o.revision,o.snapshot_json,c.post_id \
             FROM publication_operations o LEFT JOIN post_publication_claims c ON c.operation_id=o.id \
             WHERE o.resource_kind='post' AND o.resource_id=$1",
        ))
        .bind(resource)
        .fetch_all(&mut **tx)
        .await?;
        for (id, status, captured_revision, snapshot, claimed_post) in &operations {
            let input =
                serde_json::from_str::<crate::publications::posts::PostRemovalInput>(snapshot).ok();
            if status != "succeeded"
                || claimed_post.as_deref() != Some(post)
                || input.as_ref().is_none_or(|input| {
                    input.kind != crate::publications::posts::PostRemovalKind::PostRemoval
                        || input.version != 1
                        || input.post_id != post
                        || input.revision != captured_revision.to_string()
                })
            {
                return Err(DocumentError::Invalid(
                    "Publication history must be retained".into(),
                ));
            }
            sqlx::query(sq("DELETE FROM publication_operations WHERE id=$1"))
                .bind(id)
                .execute(&mut **tx)
                .await?;
        }
        sqlx::query(sq("DELETE FROM post_public_retirements WHERE post_id=$1"))
            .bind(post)
            .execute(&mut **tx)
            .await?;
        sqlx::query(sq(
            "DELETE FROM post_publication_resources WHERE post_id=$1",
        ))
        .bind(post)
        .execute(&mut **tx)
        .await?;
    }
    for (table, reason) in [
        (
            "post_publication_claims",
            "Publication work must finish before purge",
        ),
        (
            "post_public_retirements",
            "Publication retirement history must be retained",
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
    // All remaining rows are exclusively private children of this identity.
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
        "post_document_binding_proofs",
    ] {
        let sql = format!("DELETE FROM {table} WHERE post_id=$1");
        sqlx::query(sq(&sql)).bind(post).execute(&mut **tx).await?;
    }
    sqlx::query(sq("DELETE FROM post_document_revisions WHERE post_id=$1"))
        .bind(post)
        .execute(&mut **tx)
        .await?;
    let changed = sqlx::query(sq("DELETE FROM post_document_heads WHERE post_id=$1 AND draft_revision=$2 AND deleted_at IS NOT NULL"))
        .bind(post).bind(expected).execute(&mut **tx).await?;
    if changed.rows_affected() != 1 {
        return Err(DocumentError::Conflict);
    }
    tx.commit().await?;
    Ok(())
}
