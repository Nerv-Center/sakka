//! The first save records a file as the live copy and the edit as its draft.
//! Opening never writes; this module receives captured bytes and performs no file I/O.
use crate::grant_authority::{GrantActor, WriteActor};
use crate::post_documents::mutations::{insert_head, lock_key, save_authorized_in};
use crate::post_documents::proofs::validate_legacy_bindings;
use crate::post_documents::storage::{
    Head, HeadScope, authorize, find_id, hash, insert_revision, readable_head, state_at, valid_id,
    valid_location,
};
use crate::post_documents::{
    DocumentError, NewVersion, PostDocumentState, PostLocation, SaveMode, VersionOrigin,
    publish_hash,
};
use crate::{Pool, begin_write, sq};
use sakka_content::content::{
    published_inputs::PublishedPostInput,
    source_envelope::{DocumentDraft, SourceEnvelope},
};

#[derive(Clone, serde::Serialize)]
pub struct CreateFromFileRequest {
    pub location: PostLocation,
    pub file_raw: String,
    pub expected_source_hash: String,
    pub request_id: String,
    pub draft_session_id: String,
    pub mode: SaveMode,
    pub document: DocumentDraft,
}

pub fn source_hash(raw: &str) -> String {
    hash(raw.as_bytes())
}

pub fn unsupported_source_reason(
    error: sakka_content::source_error::SourceError,
    raw_len: usize,
) -> String {
    use sakka_content::source_error::SourceError;
    match error {
        SourceError::Limit if raw_len > 8 * 1024 * 1024 => {
            "This post is larger than the editor accepts (file over 8 MiB)".into()
        }
        SourceError::Limit => {
            "This post is larger than the editor accepts (body over 4 MiB)".into()
        }
        SourceError::Invalid(message) if message == "Missing closing frontmatter delimiter" => {
            "This post's settings block does not end with a line of exactly ---".into()
        }
        SourceError::Invalid(message) | SourceError::Missing(message) => message,
    }
}

/// Adopt a file-backed post as a post document with its first save.
pub async fn create_from_file(
    pool: &Pool,
    actor: GrantActor<'_>,
    request: CreateFromFileRequest,
) -> Result<PostDocumentState, DocumentError> {
    create_from_file_audited(pool, actor, request, None).await
}

/// [`create_from_file`] that also commits `audit`, by the checked actor, with
/// the first save, on the post's address. A replayed request writes no row.
pub async fn create_from_file_audited(
    pool: &Pool,
    actor: GrantActor<'_>,
    request: CreateFromFileRequest,
    audit: Option<crate::audit::PostEntry<'_>>,
) -> Result<PostDocumentState, DocumentError> {
    valid_location(&request.location)?;
    valid_id(&request.request_id)?;
    valid_id(&request.draft_session_id)?;
    let request_hash =
        hash(&serde_json::to_vec(&request).map_err(|error| DocumentError::Storage(error.into()))?);
    let location = &request.location;
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    lock_key(
        &mut tx,
        &format!(
            "document-request:{}:{}:{}",
            actor.user_id(),
            location.space,
            request.request_id
        ),
    )
    .await?;
    lock_key(
        &mut tx,
        &format!(
            "document-location:{}/{}/{}",
            location.space, location.category, location.slug
        ),
    )
    .await?;
    let receipt: Option<(String, i64, String)> = sqlx::query_as(sq("SELECT post_id,revision,request_hash FROM post_document_creation_receipts WHERE actor_id=$1 AND space=$2 AND request_id=$3"))
        .bind(actor.user_id()).bind(&location.space).bind(&request.request_id).fetch_optional(&mut **tx).await?;
    if let Some((post, revision, old_hash)) = receipt {
        if old_hash != request_hash {
            return Err(DocumentError::Conflict);
        }
        let mut head = readable_head(&mut tx, actor.user_id(), &post, HeadScope::Active).await?;
        let (space, category, slug): (String, String, String) = sqlx::query_as(sq("SELECT space,category,slug FROM post_document_revisions WHERE post_id=$1 AND revision=$2"))
            .bind(&post).bind(revision).fetch_one(&mut **tx).await?;
        head.space = space;
        head.category = category;
        head.slug = slug;
        let result = state_at(&mut tx, &head, revision).await?;
        tx.commit().await?;
        return Ok(result);
    }
    if find_id(&mut tx, location).await?.is_some() {
        return Err(DocumentError::Conflict);
    }
    if source_hash(&request.file_raw) != request.expected_source_hash {
        return Err(DocumentError::FileChanged);
    }
    authorize(&mut tx, actor.user_id(), location, None).await?;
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
    let owner = row.as_ref().and_then(|row| row.0);
    authorize(&mut tx, actor.user_id(), location, Some(owner)).await?;
    crate::publications::posts::assert_route_available(&mut tx, location, None).await?;
    let raw_len = request.file_raw.len();
    let envelope = SourceEnvelope::parse(request.file_raw.clone()).map_err(|error| {
        DocumentError::UnsupportedSource(unsupported_source_reason(error, raw_len))
    })?;
    validate_legacy_bindings(&envelope.draft())?;
    let now = sakka_content::dates::now_seconds();
    let mut head = Head {
        post_id: uuid::Uuid::new_v4().to_string(),
        space: location.space.clone(),
        category: location.category.clone(),
        slug: location.slug.clone(),
        owner_id: owner,
        draft_revision: 1,
        revision_counter: 1,
        published_revision: None,
        legacy_baseline_revision: None,
        live_version: None,
        base_version: None,
        address_follows_title: false,
        draft_publish_hash: Some(publish_hash(&envelope)?),
        file_removed: false,
        deleted_at: None,
    };
    insert_head(&mut tx, &head, now, None).await?;
    insert_revision(&mut tx, &head, 1, &envelope, &actor, now).await?;
    let input = PublishedPostInput::new(
        head.post_id.clone(),
        "1".into(),
        location.clone(),
        envelope.clone(),
    )?;
    let input_json =
        serde_json::to_string(&input).map_err(|error| DocumentError::Storage(error.into()))?;
    sqlx::query(sq("INSERT INTO post_published_sources(post_id,revision,input_json,operation_id,generation,space,category,slug) VALUES($1,1,$2,NULL,NULL,$3,$4,$5)"))
        .bind(&head.post_id).bind(input_json).bind(&location.space).bind(&location.category).bind(&location.slug).execute(&mut **tx).await?;
    sqlx::query(sq(
        "UPDATE post_document_heads SET published_revision=1 WHERE post_id=$1",
    ))
    .bind(&head.post_id)
    .execute(&mut **tx)
    .await?;
    crate::publications::posts::reserve_route(&mut tx, &head.post_id, location).await?;
    let version = crate::post_documents::versions::record_version_in(
        &mut tx,
        NewVersion {
            post: &head.post_id,
            revision: 1,
            raw: &request.file_raw,
            origin: VersionOrigin::Legacy,
            draft: envelope.metadata().draft,
            note: None,
            by: None,
            now,
            moves_base: true,
        },
    )
    .await?;
    head.published_revision = Some(1);
    head.live_version = Some(version);
    head.base_version = Some(version);
    if row.is_none() {
        crate::posts::index_published_in(&mut tx, &input)
            .await
            .map_err(DocumentError::Storage)?;
    }
    let result = save_authorized_in(
        &mut tx,
        &actor,
        &mut head,
        1,
        request.document,
        &request.mode,
        Some(&request.draft_session_id),
        None,
    )
    .await?;
    sqlx::query(sq("INSERT INTO post_document_creation_receipts(actor_id,space,request_id,request_hash,post_id,revision) VALUES($1,$2,$3,$4,$5,$6)"))
        .bind(actor.user_id()).bind(&location.space).bind(&request.request_id).bind(request_hash).bind(&head.post_id).bind(head.draft_revision).execute(&mut **tx).await?;
    if let Some(entry) = audit {
        entry
            .log_in(
                &mut tx,
                actor.account_id(),
                &head.space,
                &head.category,
                &head.slug,
            )
            .await
            .map_err(DocumentError::Storage)?;
    }
    tx.commit().await?;
    Ok(result)
}
