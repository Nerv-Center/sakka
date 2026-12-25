//! Atomic source mutations, draft indexing.
//! Saves never publish source or write files.
use super::*;
use crate::post_documents::{allocate_revision_in, publish_hash};
use proofs::validate_bindings;
use storage::*;

pub(super) async fn lock_key(tx: &mut Tx<'_>, key: &str) -> Result<(), DocumentError> {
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
    create_document_audited(pool, actor, request, None).await
}

/// [`create_document`] that also commits `audit`, by the checked actor, with
/// the new document, on its address. A replayed request writes no row.
pub async fn create_document_audited(
    pool: &Pool,
    actor: GrantActor<'_>,
    request: CreateDocumentRequest,
    audit: Option<crate::audit::PostEntry<'_>>,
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
        valid_new_location(&location)?;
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
        let mut h = readable_head(&mut tx, actor.user_id(), &post, HeadScope::Active).await?;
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
    let now = sakka_content::dates::now_seconds();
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
    if let Some(entry) = audit {
        entry
            .log_in(&mut tx, actor.account_id(), &h.space, &h.category, &h.slug)
            .await
            .map_err(DocumentError::Storage)?;
    }
    let result = state_at(&mut tx, &h, 1).await?;
    tx.commit().await?;
    Ok(result)
}
pub(super) async fn insert_head(
    tx: &mut Tx<'_>,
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
        None,
        title_slug.as_deref(),
    )
    .await?;
    tx.commit().await?;
    Ok(result)
}
/// Apply a save with an already locked and freshly authorized head in the caller's transaction.
pub(super) async fn save_authorized_in(
    tx: &mut Tx<'_>,
    actor: &WriteActor,
    head: &mut Head,
    expected: i64,
    document: DocumentDraft,
    mode: &SaveMode,
    draft_session: Option<&str>,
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
    sakka_content::content::publish_at::check_change(
        base.metadata().publish_at.as_deref(),
        document.metadata.publish_at.as_deref(),
    )
    .map_err(|message| DocumentError::Invalid(message.into()))?;
    let next = base.apply(&document)?;
    validate_bindings(tx, actor, &head.space, &post, draft_session, &next.draft()).await?;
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
        sakka_content::dates::now_seconds(),
    )
    .await?;
    crate::post_documents::addresses::index_draft_in(tx, head, &next).await?;
    state_at(tx, head, head.draft_revision).await
}
pub(super) async fn advance(
    tx: &mut Tx<'_>,
    h: &mut Head,
    expected: i64,
    envelope: &SourceEnvelope,
    actor: &WriteActor,
) -> Result<(), DocumentError> {
    let next = allocate_revision_in(tx, &h.post_id).await?;
    insert_revision(
        tx,
        h,
        next,
        envelope,
        actor,
        sakka_content::dates::now_seconds(),
    )
    .await?;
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
/// [`restore_revision_audited`] for tests, with no audit row and no file being renamed.
#[cfg(any(test, feature = "test-support"))]
pub async fn restore_revision(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    saved: &str,
) -> Result<(PostDocumentState, Option<crate::publications::Operation>), DocumentError> {
    restore_revision_audited(pool, actor, post, expected, saved, None, &[]).await
}

/// Restore this article's saved full envelope with its own historical snapshots.
/// Commits `audit`, by the checked actor, with the restore, on the post's
/// address after it. A restore from the trash that would publish a post again is
/// refused while one of its files is in `renaming`.
pub async fn restore_revision_audited(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    saved: &str,
    audit: Option<crate::audit::PostEntry<'_>>,
    renaming: &[String],
) -> Result<(PostDocumentState, Option<crate::publications::Operation>), DocumentError> {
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
        if crate::post_documents::file_edits::publishing_in(&mut tx, post).await? {
            return Err(DocumentError::PublishingInProgress);
        }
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
        crate::posts::restore_row_in(
            &mut tx,
            &crate::post_documents::addresses::draft_row(&h, &private)?,
            true,
        )
        .await
        .map_err(DocumentError::Storage)?;
        let mut operation = None;
        let stored = format!("{}/{}/{}", h.space, h.category, h.slug);
        if crate::post_documents::addresses::repair_slug_in(&mut tx, &mut h).await? {
            let address = format!("{}/{}/{}", h.space, h.category, h.slug);
            crate::audit::log_in(
                &mut tx,
                actor.account_id(),
                crate::audit::actions::POST_UPDATE,
                Some("post"),
                Some(&address),
                Some(&format!("Restored from {stored}")),
                None,
            )
            .await
            .map_err(DocumentError::Storage)?;
        }
        // A post the site build still leaves out, because its space or
        // category breaks the rule, comes back unpublished: publishing it
        // would be refused, and it must still be able to leave the trash.
        // A published live version is followed by an unpublish of its own
        // text, recorded as a finished unpublish records it, so the post
        // reads like one unpublished before it was trashed and its draft
        // edits stay unpublished changes. A live version that is already an
        // unpublish is left as it is.
        let location = h.location();
        let publishable = crate::publications::posts::publishable(
            &location.space,
            &location.category,
            &location.slug,
        )
        .is_ok();
        if let Some(version) = h.live_version.filter(|_| !publishable) {
            let (raw, draft): (String, bool) = sqlx::query_as(sq(
                "SELECT raw_post,draft FROM post_document_versions WHERE post_id=$1 AND version=$2",
            ))
            .bind(post)
            .bind(version)
            .fetch_one(&mut **tx)
            .await?;
            if !draft {
                let unpublished =
                    crate::publications::posts::unpublished_form(&SourceEnvelope::parse(raw)?)?;
                let revision = allocate_revision_in(&mut tx, post).await?;
                insert_revision_at(
                    &mut tx,
                    post,
                    &location,
                    revision,
                    &unpublished,
                    actor.user_id(),
                    sakka_content::dates::now_seconds(),
                )
                .await?;
                h.live_version = Some(
                    crate::publications::posts::record_live_version_in(
                        &mut tx,
                        post,
                        revision,
                        &unpublished,
                        Some(actor.user_id()),
                        None,
                    )
                    .await?,
                );
                // Recording the live version moved the stored base with it.
                h.base_version = h.live_version;
            }
        }
        if let Some(version) = h.live_version.filter(|_| publishable) {
            let revision: Option<i64> = sqlx::query_scalar(sq(
                "SELECT revision FROM post_document_versions WHERE post_id=$1 AND version=$2 AND draft=FALSE",
            ))
            .bind(post)
            .bind(version)
            .fetch_optional(&mut **tx)
            .await?;
            if let Some(revision) = revision {
                operation = Some(
                    crate::publications::posts::republish_in(
                        &mut tx, &actor, post, revision, renaming,
                    )
                    .await?,
                );
            }
        }
        if let Some(entry) = audit {
            entry
                .log_in(&mut tx, actor.account_id(), &h.space, &h.category, &h.slug)
                .await
                .map_err(DocumentError::Storage)?;
        }
        let result = state_at(&mut tx, &h, h.draft_revision).await?;
        tx.commit().await?;
        return Ok((result, operation));
    }
    if current.raw() != restored.raw() {
        advance(&mut tx, &mut h, expected, &restored, &actor).await?;
    } else {
        record_publish_hash_in(&mut tx, &mut h, &restored).await?;
    }
    if let Some(entry) = audit {
        entry
            .log_in(&mut tx, actor.account_id(), &h.space, &h.category, &h.slug)
            .await
            .map_err(DocumentError::Storage)?;
    }
    let result = state_at(&mut tx, &h, h.draft_revision).await?;
    tx.commit().await?;
    Ok((result, None))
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
    .bind(sakka_content::dates::now_seconds())
    .bind(post)
    .execute(&mut **tx)
    .await?;
    sqlx::query(sq("UPDATE post_document_schedules SET state='cancelled' WHERE post_id=$1 AND state IN ('waiting','blocked')")).bind(post).execute(&mut **tx).await?;
    tx.commit().await?;
    Ok(())
}
