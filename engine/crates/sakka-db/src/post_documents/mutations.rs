//! Atomic source mutations, draft indexing and lazy legacy capture.
//! Saves never publish source or write files.
use super::*;
use crate::post_documents::{allocate_revision_in, publish_hash};
use proofs::{validate_bindings, validate_legacy_bindings};
use storage::*;

pub(super) async fn lock_key(tx: &mut Tx, key: &str) -> Result<(), DocumentError> {
    #[cfg(feature = "postgres")]
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(key)
        .execute(&mut **tx)
        .await?;
    #[cfg(feature = "sqlite")]
    let _ = (tx, key);
    Ok(())
}
/// First server save; new linked bindings require scoped candidate integration.
pub async fn create_document(
    pool: &Pool,
    actor: GrantActor<'_>,
    request: CreateDocumentRequest,
) -> Result<PostDocumentState, DocumentError> {
    valid_id(&request.request_id)?;
    valid_id(&request.draft_session_id)?;
    let address_follows_title = request.slug.is_none();
    let mut location = PostLocation {
        space: request.space.clone(),
        category: request.category.clone(),
        slug: request
            .slug
            .clone()
            .or(request.title_slug.clone())
            .ok_or_else(|| {
                DocumentError::Invalid(
                    "This title cannot be used as an address. Enter a slug in Settings.".into(),
                )
            })?,
    };
    if !address_follows_title {
        valid_location(&location)?;
    }
    let request_hash =
        hash(&serde_json::to_vec(&request).map_err(|e| DocumentError::Storage(e.into()))?);
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    lock_key(
        &mut tx,
        &format!(
            "document-request:{}:{}:{}",
            actor.user_id(),
            request.space,
            request.request_id
        ),
    )
    .await?;
    authorize(&mut tx, actor.user_id(), &location, None).await?;
    let receipt:Option<(String,i64,String)>=sqlx::query_as(sq("SELECT post_id,revision,request_hash FROM post_document_creation_receipts WHERE actor_id=$1 AND space=$2 AND request_id=$3")).bind(actor.user_id()).bind(&request.space).bind(&request.request_id).fetch_optional(&mut **tx).await?;
    if let Some((post, rev, old_hash)) = receipt {
        if old_hash != request_hash {
            return Err(DocumentError::Conflict);
        }
        let mut h = load_head(&mut tx, &post).await?;
        authorize(&mut tx, actor.user_id(), &h.location(), Some(h.owner_id)).await?;
        let (space,category,slug):(String,String,String)=sqlx::query_as(sq("SELECT space,category,slug FROM post_document_revisions WHERE post_id=$1 AND revision=$2")).bind(&post).bind(rev).fetch_one(&mut **tx).await?;
        h.space = space;
        h.category = category;
        h.slug = slug;
        h.published_revision = None;
        let mut result = state_at(&mut tx, &h, rev).await?;
        result.schedule = None;
        tx.commit().await?;
        return Ok(result);
    }
    if address_follows_title {
        location.slug = crate::post_documents::addresses::free_address_in(
            &mut tx,
            &location.space,
            &location.category,
            &location.slug,
            None,
        )
        .await?;
    }
    lock_key(
        &mut tx,
        &format!(
            "document-location:{}/{}/{}",
            location.space, location.category, location.slug
        ),
    )
    .await?;
    let legacy: Option<String> = sqlx::query_scalar(sq(
        "SELECT slug FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(&location.space)
    .bind(&location.category)
    .bind(&location.slug)
    .fetch_optional(&mut **tx)
    .await?;
    if legacy.is_some() || find_id(&mut tx, &location).await?.is_some() {
        return Err(DocumentError::AddressInUse);
    }
    // A new document has no revision to conflict with, so a taken route can only
    // mean the address is in use.
    crate::publications::posts::assert_route_available(&mut tx, &location, None)
        .await
        .map_err(|error| match error {
            DocumentError::Conflict => DocumentError::AddressInUse,
            other => other,
        })?;
    let envelope = create_envelope(&request.document)?;
    request.mode.validate()?;
    let post_id = uuid::Uuid::new_v4().to_string();
    let now = chrono::Utc::now().timestamp();
    let h = Head {
        post_id,
        space: location.space.clone(),
        category: location.category.clone(),
        slug: location.slug.clone(),
        owner_id: Some(actor.user_id()),
        draft_revision: 1,
        revision_counter: 1,
        published_revision: None,
        legacy_baseline_revision: None,
        live_version: None,
        base_version: None,
        address_follows_title,
        draft_publish_hash: Some(publish_hash(&envelope)?),
        file_removed: false,
        deleted_at: None,
    };
    insert_head(&mut tx, &h, now, None).await?;
    validate_bindings(
        &mut tx,
        &actor,
        &location.space,
        &h.post_id,
        Some(&request.draft_session_id),
        &envelope.draft(),
    )
    .await?;
    insert_revision(&mut tx, &h, 1, &envelope, &actor, now).await?;
    crate::post_documents::addresses::index_draft_in(&mut tx, &h, &envelope).await?;
    sqlx::query(sq("INSERT INTO post_document_creation_receipts(actor_id,space,request_id,request_hash,post_id,revision) VALUES($1,$2,$3,$4,$5,1)")).bind(actor.user_id()).bind(&location.space).bind(&request.request_id).bind(request_hash).bind(&h.post_id).execute(&mut **tx).await.map_err(write_error)?;
    crate::post_documents::slots::record_slot_in(
        &mut tx,
        &h.post_id,
        1,
        &request.mode,
        actor.user_id(),
        now,
    )
    .await?;
    let result = state_at(&mut tx, &h, 1).await?;
    tx.commit().await?;
    Ok(result)
}
async fn insert_head(
    tx: &mut Tx,
    h: &Head,
    now: i64,
    baseline: Option<&str>,
) -> Result<(), DocumentError> {
    sqlx::query(sq("INSERT INTO post_document_heads(post_id,space,category,slug,owner_id,draft_revision,revision_counter,created_at,legacy_baseline_revision,legacy_baseline_hash,category_key,slug_key,draft_publish_hash,address_follows_title) VALUES($1,$2,$3,$4,$5,1,$6,$7,$8,$9,$10,$11,$12,$13)")).bind(&h.post_id).bind(&h.space).bind(&h.category).bind(&h.slug).bind(h.owner_id).bind(h.revision_counter).bind(now).bind(baseline.map(|_|1i64)).bind(baseline).bind(sakka_content::navigation::routes::portable_key(&h.category)).bind(sakka_content::navigation::routes::portable_key(&h.slug)).bind(&h.draft_publish_hash).bind(h.address_follows_title).execute(&mut **tx).await.map_err(write_error)?;
    Ok(())
}
/// CAS applies body, metadata and snapshots as one immutable source revision.
pub async fn save_document(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    document: DocumentDraft,
    title_slug: Option<String>,
) -> Result<PostDocumentState, DocumentError> {
    valid_id(post)?;
    let expected = revision(expected)?;
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    let mut head = lock_writable_head(&mut tx, &actor, post, HeadScope::Active).await?;
    let result = save_authorized_in(
        &mut tx,
        &actor,
        &mut head,
        expected,
        document,
        &SaveMode::default(),
        title_slug.as_deref(),
    )
    .await?;
    tx.commit().await?;
    Ok(result)
}
/// Apply a save with an already locked and freshly authorized head in the caller's transaction.
pub(super) async fn save_authorized_in(
    tx: &mut Tx,
    actor: &WriteActor,
    head: &mut Head,
    expected: i64,
    document: DocumentDraft,
    mode: &SaveMode,
    title_slug: Option<&str>,
) -> Result<PostDocumentState, DocumentError> {
    if expected != head.draft_revision {
        return Err(DocumentError::Conflict);
    }
    let post = head.post_id.clone();
    let base = envelope_at(tx, &post, expected).await?;
    if base.draft().frontmatter != document.frontmatter {
        return Err(DocumentError::Conflict);
    }
    let next = base.apply(&document)?;
    validate_bindings(tx, actor, &head.space, &post, None, &next.draft()).await?;
    mode.validate()?;
    if next.raw() != base.raw() {
        crate::post_documents::addresses::follow_title_in(tx, head, &next, title_slug).await?;
        advance(tx, head, expected, &next, actor).await?;
    } else {
        record_publish_hash_in(tx, head, &next).await?;
    }
    crate::post_documents::slots::record_slot_in(
        tx,
        &post,
        head.draft_revision,
        mode,
        actor.user_id(),
        chrono::Utc::now().timestamp(),
    )
    .await?;
    crate::post_documents::addresses::index_draft_in(tx, head, &next).await?;
    state_at(tx, head, head.draft_revision).await
}
pub(super) async fn advance(
    tx: &mut Tx,
    h: &mut Head,
    expected: i64,
    envelope: &SourceEnvelope,
    actor: &WriteActor,
) -> Result<(), DocumentError> {
    let next = allocate_revision_in(tx, &h.post_id).await?;
    insert_revision(tx, h, next, envelope, actor, chrono::Utc::now().timestamp()).await?;
    let draft_publish_hash = publish_hash(envelope)?;
    let changed=sqlx::query(sq("UPDATE post_document_heads SET draft_revision=$1,category=$2,slug=$3,category_key=$4,slug_key=$5,draft_publish_hash=$6 WHERE post_id=$7 AND draft_revision=$8 AND deleted_at IS NULL")).bind(next).bind(&h.category).bind(&h.slug).bind(sakka_content::navigation::routes::portable_key(&h.category)).bind(sakka_content::navigation::routes::portable_key(&h.slug)).bind(&draft_publish_hash).bind(&h.post_id).bind(expected).execute(&mut **tx).await.map_err(write_error)?;
    if changed.rows_affected() != 1 {
        return Err(DocumentError::Conflict);
    }
    h.draft_revision = next;
    h.revision_counter = next;
    h.draft_publish_hash = Some(draft_publish_hash);
    Ok(())
}
/// Capture trusted engine-read legacy bytes once, preserving nullable index ownership.
/// The injected clock controls public eligibility; no file is reopened here.
pub async fn adopt_legacy_post(
    pool: &Pool,
    actor: GrantActor<'_>,
    location: &PostLocation,
    raw_post: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<PostDocumentState, DocumentError> {
    valid_location(location)?;
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    lock_key(
        &mut tx,
        &format!(
            "document-location:{}/{}/{}",
            location.space, location.category, location.slug
        ),
    )
    .await?;
    authorize(&mut tx, actor.user_id(), location, None).await?;
    if let Some(id) = find_id(&mut tx, location).await? {
        let h = load_head(&mut tx, &id).await?;
        authorize(&mut tx, actor.user_id(), location, Some(h.owner_id)).await?;
        let result = state_at(&mut tx, &h, h.draft_revision).await?;
        tx.commit().await?;
        return Ok(result);
    }
    #[cfg(feature = "postgres")]
    let sql = "SELECT author_id FROM posts WHERE space=$1 AND category=$2 AND slug=$3 FOR SHARE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT author_id FROM posts WHERE space=$1 AND category=$2 AND slug=$3";
    let row: Option<(Option<i64>,)> = sqlx::query_as(sq(sql))
        .bind(&location.space)
        .bind(&location.category)
        .bind(&location.slug)
        .fetch_optional(&mut **tx)
        .await?;
    let owner = row.and_then(|row| row.0);
    authorize(&mut tx, actor.user_id(), location, Some(owner)).await?;
    crate::publications::posts::assert_route_available(&mut tx, location, None).await?;
    let envelope =
        SourceEnvelope::parse(raw_post.into()).map_err(|_| DocumentError::InvalidLegacy)?;
    let d = envelope.draft();
    // Invalid dates are treated as already due by the existing content graph.
    let future = d
        .metadata
        .publish_at
        .as_deref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .filter(|due| *due > now);
    let eligible = !d.metadata.draft
        && matches!(d.metadata.visibility.as_str(), "public" | "unlisted")
        && future.is_none();
    let baseline = eligible.then(|| hash(envelope.raw().as_bytes()));
    let h = Head {
        post_id: uuid::Uuid::new_v4().to_string(),
        space: location.space.clone(),
        category: location.category.clone(),
        slug: location.slug.clone(),
        owner_id: owner,
        draft_revision: 1,
        revision_counter: 1,
        published_revision: None,
        legacy_baseline_revision: baseline.as_ref().map(|_| 1),
        live_version: None,
        base_version: None,
        address_follows_title: false,
        draft_publish_hash: Some(publish_hash(&envelope)?),
        file_removed: false,
        deleted_at: None,
    };
    insert_head(&mut tx, &h, now.timestamp(), baseline.as_deref()).await?;
    // Captured source does not mint connection authority from unproved linked IDs.
    validate_legacy_bindings(&d)?;
    insert_revision(&mut tx, &h, 1, &envelope, &actor, now.timestamp()).await?;
    if baseline.is_some() {
        crate::publications::posts::reserve_route(&mut tx, &h.post_id, location).await?;
    }
    if !d.metadata.draft
        && let Some(due) = future
    {
        sqlx::query(sq("INSERT INTO post_document_schedules(post_id,version,saved_revision,due_at,requested_by,requested_at,request_id,state) VALUES($1,1,1,$2,$3,$4,$5,'waiting')")).bind(&h.post_id).bind(crate::post_schedules::canonical_due_at(&due.to_rfc3339())?).bind(actor.user_id()).bind(now.timestamp()).bind(uuid::Uuid::new_v4().to_string()).execute(&mut **tx).await?;
    }
    let result = state_at(&mut tx, &h, 1).await?;
    tx.commit().await?;
    Ok(result)
}
/// Restore this article's saved full envelope with its own historical snapshots.
pub async fn restore_revision(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    saved: &str,
) -> Result<PostDocumentState, DocumentError> {
    valid_id(post)?;
    let expected = revision(expected)?;
    let saved = revision(saved)?;
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    let mut h = lock_writable_head(&mut tx, &actor, post, HeadScope::Retained).await?;
    let location = h.location();
    if h.draft_revision != expected {
        return Err(DocumentError::Conflict);
    }
    let restored = envelope_at(&mut tx, post, saved).await?;
    let current = envelope_at(&mut tx, post, expected).await?;
    let was_deleted = h.deleted_at.is_some();
    if was_deleted {
        lock_key(
            &mut tx,
            &format!(
                "document-location:{}/{}/{}",
                location.space, location.category, location.slug
            ),
        )
        .await?;
        crate::publications::posts::assert_route_available(&mut tx, &location, Some(post)).await?;
        if find_id(&mut tx, &location).await?.is_some() {
            return Err(DocumentError::Conflict);
        }
        // The candidate validator reads an active head. Reactivate only inside
        // this transaction; any validation failure rolls the change back.
        let changed = sqlx::query(sq("UPDATE post_document_heads SET deleted_at=NULL WHERE post_id=$1 AND draft_revision=$2 AND deleted_at IS NOT NULL"))
            .bind(post).bind(expected).execute(&mut **tx).await.map_err(write_error)?;
        if changed.rows_affected() != 1 {
            return Err(DocumentError::Conflict);
        }
        h.deleted_at = None;
    }
    validate_bindings(
        &mut tx,
        &actor,
        &location.space,
        post,
        None,
        &restored.draft(),
    )
    .await?;
    if was_deleted {
        let mut draft = restored.draft();
        draft.metadata.draft = true;
        draft.metadata.publish_at = None;
        let private = restored.apply(&draft)?;
        advance(&mut tx, &mut h, expected, &private, &actor).await?;
        crate::post_documents::addresses::index_draft_in(&mut tx, &h, &private).await?;
        let result = state_at(&mut tx, &h, h.draft_revision).await?;
        tx.commit().await?;
        return Ok(result);
    }
    if current.raw() != restored.raw() {
        advance(&mut tx, &mut h, expected, &restored, &actor).await?;
    } else {
        record_publish_hash_in(&mut tx, &mut h, &restored).await?;
    }
    let result = state_at(&mut tx, &h, h.draft_revision).await?;
    tx.commit().await?;
    Ok(result)
}
/// Move within a space, retaining identity and each historical captured location.
/// Engine publication integration must guard routes reserved by active operations.
pub async fn move_document(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    location: PostLocation,
) -> Result<PostDocumentState, DocumentError> {
    valid_id(post)?;
    valid_location(&location)?;
    let expected = revision(expected)?;
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    let mut h = lock_writable_head(&mut tx, &actor, post, HeadScope::Active).await?;
    if h.space != location.space {
        return Err(DocumentError::Invalid(
            "Cross-space moves require protected copy".into(),
        ));
    }
    if h.draft_revision != expected {
        return Err(DocumentError::Conflict);
    }
    if h.location() != location {
        lock_key(
            &mut tx,
            &format!(
                "document-location:{}/{}/{}",
                location.space, location.category, location.slug
            ),
        )
        .await?;
        crate::publications::posts::assert_route_available(&mut tx, &location, Some(post)).await?;
        if find_id(&mut tx, &location).await?.is_some() {
            return Err(DocumentError::Conflict);
        }
        let legacy: Option<String> = sqlx::query_scalar(sq(
            "SELECT slug FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
        ))
        .bind(&location.space)
        .bind(&location.category)
        .bind(&location.slug)
        .fetch_optional(&mut **tx)
        .await?;
        if legacy.is_some() {
            return Err(DocumentError::Conflict);
        }
        let current = envelope_at(&mut tx, post, expected).await?;
        let old = h.location();
        h.category = location.category;
        h.slug = location.slug;
        advance(&mut tx, &mut h, expected, &current, &actor).await?;
        if h.never_published() {
            let row: Option<crate::posts::PostRow> = sqlx::query_as(sq(
                "SELECT * FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
            ))
            .bind(&old.space)
            .bind(&old.category)
            .bind(&old.slug)
            .fetch_optional(&mut **tx)
            .await?;
            if let Some(mut row) = row {
                row.category = h.category.clone();
                row.slug = h.slug.clone();
                crate::posts::relocate_row_in(&mut tx, &old.space, &old.category, &old.slug, &row)
                    .await
                    .map_err(DocumentError::Storage)?;
            }
        }
    }
    h.address_follows_title = false;
    sqlx::query(sq(
        "UPDATE post_document_heads SET address_follows_title=FALSE WHERE post_id=$1",
    ))
    .bind(post)
    .execute(&mut **tx)
    .await?;
    let result = state_at(&mut tx, &h, h.draft_revision).await?;
    tx.commit().await?;
    Ok(result)
}
/// Retain deleted identity/history and cancel waiting schedules; no public route mutation.
pub async fn tombstone_document(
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
    let h = lock_writable_head(&mut tx, &actor, post, HeadScope::Active).await?;
    if h.draft_revision != expected {
        return Err(DocumentError::Conflict);
    }
    if h.never_published() {
        sqlx::query(sq(
            "DELETE FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
        ))
        .bind(&h.space)
        .bind(&h.category)
        .bind(&h.slug)
        .execute(&mut **tx)
        .await?;
    }
    sqlx::query(sq(
        "UPDATE post_document_heads SET deleted_at=$1 WHERE post_id=$2",
    ))
    .bind(chrono::Utc::now().timestamp())
    .bind(post)
    .execute(&mut **tx)
    .await?;
    sqlx::query(sq("UPDATE post_document_schedules SET state='cancelled' WHERE post_id=$1 AND state IN ('waiting','blocked')")).bind(post).execute(&mut **tx).await?;
    tx.commit().await?;
    Ok(())
}
