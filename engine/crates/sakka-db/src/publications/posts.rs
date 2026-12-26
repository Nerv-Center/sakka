//! Captured managed-post publication and durable route claims; no filesystem I/O.
use super::Operation;
use crate::grant_authority::{GrantActor, WriteActor};
use crate::post_documents::{
    DocumentError, HeadScope, PostLocation, lock_visible_head, refuse_during_rename_in,
};
use crate::publications::{PostAction, SucceededPost};
use crate::{Db, Pool, begin_write, sq};
use sakka_content::content::{
    frontmatter::Frontmatter,
    publish_at::hidden_by_publish_at,
    published_inputs::{PublishedInputOverlay, PublishedPostInput},
    source_envelope::SourceEnvelope,
};
use sakka_content::navigation::routes::portable_key;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
type Tx<'a> = sqlx::Transaction<'a, Db>;

#[derive(Debug, Clone, Copy)]
#[cfg_attr(any(test, feature = "test-support"), derive(Default))]
pub struct PublishOptions<'a> {
    pub expected_live_version: Option<i64>,
    pub note: Option<&'a str>,
    /// The media files that are being renamed. A version that names one, or whose
    /// live copy does, is refused with [`DocumentError::FileBeingRenamed`].
    pub renaming: &'a [String],
    /// An audit row committed with a newly admitted publication, by the
    /// checked actor, on the post's address. A request that replays an
    /// admission or joins a queued publication of the same revision writes
    /// none.
    pub audit: Option<crate::audit::PostEntry<'a>>,
}

pub fn normalize_note(note: Option<&str>) -> Result<Option<String>, DocumentError> {
    let Some(note) = note else {
        return Ok(None);
    };
    let note = note.replace("\r\n", "\n");
    let note = note.trim();
    if note
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        return Err(DocumentError::Invalid(
            "The note can only contain text, tabs and line breaks.".into(),
        ));
    }
    if note.is_empty() {
        return Ok(None);
    }
    if note.chars().count() > 500 {
        return Err(DocumentError::Invalid(
            "The note can be at most 500 characters.".into(),
        ));
    }
    Ok(Some(note.to_owned()))
}

pub(crate) enum CaptureForm {
    Publish,
    AsIs,
}

pub(crate) struct Admission<'a> {
    pub form: CaptureForm,
    pub expected_live_version: Option<i64>,
    pub note: Option<String>,
    /// See [`PublishOptions::renaming`]; a draft form is never refused for it.
    pub renaming: &'a [String],
}
fn id(value: &str) -> Result<(), DocumentError> {
    if uuid::Uuid::parse_str(value)
        .ok()
        .is_none_or(|parsed| parsed.to_string() != value)
    {
        return Err(DocumentError::Invalid(
            "Invalid publication identity".into(),
        ));
    }
    Ok(())
}
fn revision(value: &str) -> Result<i64, DocumentError> {
    let number = value
        .parse::<i64>()
        .map_err(|_| DocumentError::Invalid("Invalid publication revision".into()))?;
    if number <= 0 || number.to_string() != value {
        return Err(DocumentError::Invalid(
            "Invalid publication revision".into(),
        ));
    }
    Ok(number)
}
fn hash(raw: &str) -> String {
    Sha256::digest(raw.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn stored(message: &str) -> DocumentError {
    DocumentError::Storage(anyhow::anyhow!("{message}"))
}
pub(crate) fn decode(json: &str) -> Result<PublishedPostInput, DocumentError> {
    let input: PublishedPostInput =
        serde_json::from_str(json).map_err(|e| DocumentError::Storage(e.into()))?;
    input
        .validate()
        .map_err(|e| DocumentError::Storage(e.into()))?;
    Ok(input)
}
pub(crate) async fn authorize(
    tx: &mut Tx<'_>,
    actor: &WriteActor,
    post: &str,
) -> Result<(), DocumentError> {
    let (head, grant) = lock_visible_head(tx, actor, post, HeadScope::Active).await?;
    if !grant.may_write_post(actor.user_id(), head.owner_id) {
        return Err(DocumentError::Denied);
    }
    Ok(())
}
/// Whether `frontmatter` needs no grant to read, by its own fields alone.
pub fn publicly_readable(frontmatter: &Frontmatter) -> bool {
    !frontmatter.draft
        && frontmatter.visibility.is_readable_without_grant()
        && !hidden_by_publish_at(frontmatter.publish_at.as_deref())
}
/// Whether the source readers get for this post today needs no grant. A post
/// whose publication time is refused is not public.
pub(crate) async fn currently_public(tx: &mut Tx<'_>, post: &str) -> Result<bool, DocumentError> {
    let published: Option<String> = sqlx::query_scalar(sq("SELECT s.input_json FROM post_published_sources s JOIN post_document_heads h ON h.post_id=s.post_id AND h.published_revision=s.revision WHERE s.post_id=$1 AND NOT EXISTS(SELECT 1 FROM post_public_retirements t WHERE t.post_id=s.post_id)")).bind(post).fetch_optional(&mut **tx).await?;
    if let Some(json) = published {
        let input = decode(&json)?;
        return released_in(tx, &input.location, &input.envelope.frontmatter()?).await;
    }
    let baseline: Option<(String, String, String, String)> = sqlx::query_as(sq("SELECT r.raw_post,h.space,h.category,h.slug FROM post_document_heads h JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=h.legacy_baseline_revision WHERE h.post_id=$1 AND h.published_revision IS NULL AND NOT EXISTS(SELECT 1 FROM post_public_retirements t WHERE t.post_id=h.post_id)")).bind(post).fetch_optional(&mut **tx).await?;
    let Some((raw, space, category, slug)) = baseline else {
        return Ok(false);
    };
    let location = PostLocation {
        space,
        category,
        slug,
    };
    released_in(tx, &location, &SourceEnvelope::parse(raw)?.frontmatter()?).await
}
/// Whether `frontmatter`, the source readers get for the post at `location`,
/// needs no grant and its publication time is not refused. Call it before the
/// post changes: a new time takes the refusal away.
pub async fn released_in(
    tx: &mut Tx<'_>,
    location: &PostLocation,
    frontmatter: &Frontmatter,
) -> Result<bool, DocumentError> {
    if !publicly_readable(frontmatter) {
        return Ok(false);
    }
    let refused = crate::post_schedules::refused_schedule_at(&mut **tx, location)
        .await
        .map_err(DocumentError::Storage)?;
    Ok(!refused.refuses(location, frontmatter.publish_at.as_deref()))
}
/// Readers and later generations stop getting this post's source, and the active
/// generation stays closed until a newer one has activated. A failed build leaves
/// the post withdrawn. Call last in the transaction: the gate takes the revision
/// that this transaction's public changes end on.
async fn withdraw_public_source(tx: &mut Tx<'_>, post: &str) -> Result<(), DocumentError> {
    sqlx::query(sq("INSERT INTO post_public_retirements(post_id,retired_at) VALUES($1,$2) ON CONFLICT(post_id) DO NOTHING")).bind(post).bind(sakka_content::dates::now_millis()).execute(&mut **tx).await?;
    crate::build_revision::mark_privacy_change_in(tx).await?;
    Ok(())
}
/// Check an admission's identities before it locks the queue.
fn valid_admission(post: &str, expected: &str, request: &str) -> Result<i64, DocumentError> {
    id(post)?;
    id(request)?;
    revision(expected)
}
/// [`enqueue_post_with`] for tests, with no file being renamed.
#[cfg(any(test, feature = "test-support"))]
pub async fn enqueue_post(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    request: &str,
) -> Result<Operation, DocumentError> {
    enqueue_post_with(
        pool,
        actor,
        post,
        expected,
        request,
        PublishOptions::default(),
    )
    .await
}

/// A request explicitly selects a retained revision, independently of the current draft.
pub async fn enqueue_post_with(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    expected: &str,
    request: &str,
    options: PublishOptions<'_>,
) -> Result<Operation, DocumentError> {
    let note = normalize_note(options.note)?;
    let mut tx = begin_write(pool).await?;
    let expected = valid_admission(post, expected, request)?;
    let now = crate::sidebars::lock_queue(&mut tx).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    let (operation, admitted) = admit_in(
        &mut tx,
        &actor,
        now,
        post,
        expected,
        request,
        Admission {
            form: CaptureForm::Publish,
            expected_live_version: options.expected_live_version,
            note,
            renaming: options.renaming,
        },
    )
    .await?;
    if admitted && let Some(entry) = options.audit {
        let (space, category, slug): (String, String, String) = sqlx::query_as(sq(
            "SELECT space,category,slug FROM post_document_heads WHERE post_id=$1",
        ))
        .bind(post)
        .fetch_one(&mut **tx)
        .await?;
        entry
            .log_in(&mut tx, actor.account_id(), &space, &category, &slug)
            .await
            .map_err(DocumentError::Storage)?;
    }
    tx.commit().await?;
    Ok(operation)
}
/// Admit a schedule inside the caller's write transaction, for the requester it
/// stored. Dispatch presents no credential: the requester's session may be long
/// gone. The account must not be disabled, and the current grant and owner checks
/// still apply. `true` means a new queue row.
pub(crate) async fn enqueue_scheduled_in(
    tx: &mut Tx<'_>,
    requested_by: i64,
    post: &str,
    expected: &str,
    request: &str,
    renaming: &[String],
) -> Result<(Operation, bool), DocumentError> {
    let expected = valid_admission(post, expected, request)?;
    let now = crate::sidebars::lock_queue(tx).await?;
    let actor = WriteActor::enabled_requester(tx, requested_by).await?;
    admit_in(
        tx,
        &actor,
        now,
        post,
        expected,
        request,
        Admission {
            form: CaptureForm::Publish,
            expected_live_version: None,
            note: None,
            renaming,
        },
    )
    .await
}
pub(crate) async fn republish_in(
    tx: &mut Tx<'_>,
    actor: &WriteActor,
    post: &str,
    revision: i64,
    renaming: &[String],
) -> Result<Operation, DocumentError> {
    let now = crate::sidebars::lock_queue(tx).await?;
    let (operation, _) = admit_in(
        tx,
        actor,
        now,
        post,
        revision,
        &uuid::Uuid::new_v4().to_string(),
        Admission {
            form: CaptureForm::Publish,
            expected_live_version: None,
            note: None,
            renaming,
        },
    )
    .await?;
    Ok(operation)
}

/// Refuse to publish a post the site build would leave out because a part of
/// its stored address breaks the identifier rule. Moving it fixes that.
pub(crate) fn publishable(space: &str, category: &str, slug: &str) -> Result<(), DocumentError> {
    sakka_content::identifier::check_address(space, category, slug).map_err(|error| {
        DocumentError::Invalid(format!(
            "{error}. Move the post to a new address before publishing."
        ))
    })
}

/// Record `envelope` as the post's live version, as a finished publication
/// does: a draft envelope records an unpublish, any other a publish. A publish
/// ends a blocked schedule.
pub(crate) async fn record_live_version_in(
    tx: &mut Tx<'_>,
    post: &str,
    revision: i64,
    envelope: &SourceEnvelope,
    by: Option<i64>,
    note: Option<&str>,
) -> Result<i64, DocumentError> {
    let draft = envelope.metadata().draft;
    if !draft {
        sqlx::query(sq(
            "UPDATE post_document_schedules SET state='cancelled' WHERE post_id=$1 AND state='blocked'",
        ))
        .bind(post)
        .execute(&mut **tx)
        .await?;
    }
    crate::post_documents::versions::record_version_in(
        tx,
        crate::post_documents::NewVersion {
            post,
            revision,
            raw: envelope.raw(),
            origin: if draft {
                crate::post_documents::VersionOrigin::Unpublish
            } else {
                crate::post_documents::VersionOrigin::Editor
            },
            draft,
            note,
            by,
            now: sakka_content::dates::now_seconds(),
            moves_base: true,
        },
    )
    .await
}

/// The version of the waiting schedule that publishing `revision` replaces, which
/// would publish the post a second time: one of the same or older text. A renamed
/// file gives the scheduled text a new number, which can be above the draft's.
///
/// Decided when the publication is requested: text saved while it is built moves
/// the schedule, but nobody chose to publish that text.
async fn replaced_schedule_in(
    tx: &mut Tx<'_>,
    post: &str,
    revision: i64,
) -> Result<Option<i64>, DocumentError> {
    Ok(sqlx::query_scalar(sq(
        "SELECT s.version FROM post_document_schedules s JOIN post_document_heads h ON h.post_id=s.post_id WHERE s.post_id=$1 AND s.state='waiting' AND (s.saved_revision<=$2 OR h.draft_revision=$2)",
    ))
    .bind(post)
    .bind(revision)
    .fetch_optional(&mut **tx)
    .await?)
}

async fn admit_in(
    tx: &mut Tx<'_>,
    actor: &WriteActor,
    now: i64,
    post: &str,
    expected: i64,
    request: &str,
    admission: Admission<'_>,
) -> Result<(Operation, bool), DocumentError> {
    authorize(tx, actor, post).await?;
    sqlx::query(sq("INSERT INTO post_publication_resources(post_id) VALUES($1) ON CONFLICT(post_id) DO NOTHING")).bind(post).execute(&mut **tx).await?;
    let resource: i64 = sqlx::query_scalar(sq(
        "SELECT id FROM post_publication_resources WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(&mut **tx)
    .await?;
    let old:Option<Operation>=sqlx::query_as(sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE request_id=$1")).bind(request).fetch_optional(&mut **tx).await?;
    if let Some(op) = old {
        let creator: Option<i64> = sqlx::query_scalar(sq(
            "SELECT requested_by FROM post_publication_claims WHERE operation_id=$1",
        ))
        .bind(&op.id)
        .fetch_optional(&mut **tx)
        .await?;
        if op.resource_kind != "post"
            || op.resource_id != resource
            || op.revision != expected
            || creator != Some(actor.user_id())
        {
            return Err(DocumentError::Conflict);
        }
        sqlx::query(sq(
            "UPDATE post_document_heads SET address_follows_title=FALSE WHERE post_id=$1",
        ))
        .bind(post)
        .execute(&mut **tx)
        .await?;
        return Ok((op, false));
    }
    if let Some(expected_live) = admission.expected_live_version {
        let live: Option<i64> = sqlx::query_scalar(sq(
            "SELECT live_version FROM post_document_heads WHERE post_id=$1",
        ))
        .bind(post)
        .fetch_one(&mut **tx)
        .await?;
        if live != Some(expected_live) {
            return Err(DocumentError::LiveChanged);
        }
    }
    let pending:Option<Operation>=sqlx::query_as(sq("SELECT id,resource_kind,resource_id,revision,snapshot_json,status,generation,details FROM publication_operations WHERE resource_kind='post' AND resource_id=$1 AND status IN ('queued','building')")).bind(resource).fetch_optional(&mut **tx).await?;
    if let Some(op) = pending {
        if op.revision != expected {
            let draft: i64 = sqlx::query_scalar(sq(
                "SELECT draft_revision FROM post_document_heads WHERE post_id=$1",
            ))
            .bind(post)
            .fetch_one(&mut **tx)
            .await?;
            // Waiting does not help somebody whose working draft is not the newest.
            return Err(if draft > expected {
                DocumentError::Conflict
            } else {
                DocumentError::PublishingInProgress
            });
        }
        sqlx::query(sq(
            "UPDATE post_document_heads SET address_follows_title=FALSE WHERE post_id=$1",
        ))
        .bind(post)
        .execute(&mut **tx)
        .await?;
        return Ok((op, false));
    }
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')",
    )
    .fetch_one(&mut **tx)
    .await?;
    if count >= 64 {
        return Err(DocumentError::QueueFull);
    }
    let source:Option<(String,String,String,String,String)>=sqlx::query_as(sq("SELECT r.raw_post,r.source_hash,h.space,h.category,h.slug FROM post_document_revisions r JOIN post_document_heads h ON h.post_id=r.post_id WHERE r.post_id=$1 AND r.revision=$2")).bind(post).bind(expected).fetch_optional(&mut **tx).await?;
    let (raw, source_hash, space, category, slug) = source.ok_or(DocumentError::Missing)?;
    if hash(&raw) != source_hash {
        return Err(stored("Stored source hash mismatch"));
    }
    let original = SourceEnvelope::parse(raw)?;
    let envelope = match admission.form {
        CaptureForm::Publish => crate::post_documents::publish_form(&original)?,
        CaptureForm::AsIs => original,
    };
    // Only a publication needs an address the build accepts; unpublishing a
    // post the build leaves out stays allowed.
    if !envelope.metadata().draft {
        publishable(&space, &category, &slug)?;
        refuse_during_rename_in(tx, post, envelope.raw(), admission.renaming).await?;
    }
    let input = PublishedPostInput::new(
        post.into(),
        expected.to_string(),
        PostLocation {
            space,
            category,
            slug,
        },
        envelope,
    )?;
    reserve_route(tx, post, &input.location).await?;
    let json = serde_json::to_string(&input).map_err(|e| DocumentError::Storage(e.into()))?;
    let op = Operation {
        id: uuid::Uuid::new_v4().to_string(),
        resource_kind: "post".into(),
        resource_id: resource,
        revision: expected,
        snapshot_json: json,
        status: "queued".into(),
        generation: None,
        details: None,
    };
    sqlx::query(sq("INSERT INTO publication_operations(id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) VALUES($1,$2,'post',$3,$4,$5,'queued',$6,$7)")).bind(&op.id).bind(request).bind(resource).bind(expected).bind(&op.snapshot_json).bind(now).bind(now).execute(&mut **tx).await?;
    let replaces = match admission.form {
        CaptureForm::Publish => replaced_schedule_in(tx, post, expected).await?,
        CaptureForm::AsIs => None,
    };
    sqlx::query(sq("INSERT INTO post_publication_claims(operation_id,post_id,requested_by,space,category,slug,note,replaces_schedule) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")).bind(&op.id).bind(post).bind(actor.user_id()).bind(&input.location.space).bind(&input.location.category).bind(&input.location.slug).bind(admission.note).bind(replaces).execute(&mut **tx).await?;
    if currently_public(tx, post).await? && !publicly_readable(&input.envelope.frontmatter()?) {
        crate::posts::index_published_in(tx, &input)
            .await
            .map_err(|e| match e.downcast_ref::<sqlx::Error>() {
                Some(sqlx::Error::Protocol(reason)) => DocumentError::Invalid(reason.clone()),
                _ => DocumentError::Storage(e),
            })?;
        withdraw_public_source(tx, post).await?;
    }
    sqlx::query(sq(
        "UPDATE post_document_heads SET address_follows_title=FALSE WHERE post_id=$1",
    ))
    .bind(post)
    .execute(&mut **tx)
    .await?;
    Ok((op, true))
}
/// Decode only the operation's immutable capture, never a draft head or file.
pub(super) async fn input(pool: &Pool, op: &Operation) -> anyhow::Result<PublishedPostInput> {
    anyhow::ensure!(
        op.resource_kind == "post",
        "Unsupported publication resource"
    );
    let input = decode(&op.snapshot_json)?;
    let post: String = sqlx::query_scalar(sq(
        "SELECT post_id FROM post_publication_resources WHERE id=$1",
    ))
    .bind(op.resource_id)
    .fetch_one(pool)
    .await?;
    anyhow::ensure!(
        post == input.post_id && op.revision.to_string() == input.revision,
        "Post publication identity mismatch"
    );
    Ok(input)
}
/// Call under the global queue lock before assigning a current or public route.
pub(crate) async fn assert_route_available(
    tx: &mut Tx<'_>,
    location: &PostLocation,
    owner: Option<&str>,
) -> Result<(), DocumentError> {
    let head:Vec<String>=sqlx::query_scalar(sq("SELECT post_id FROM post_document_heads WHERE space=$1 AND ((category_key=$2 AND slug_key=$3) OR (category=$4 AND slug=$5)) AND deleted_at IS NULL")).bind(&location.space).bind(portable_key(&location.category)).bind(portable_key(&location.slug)).bind(&location.category).bind(&location.slug).fetch_all(&mut **tx).await?;
    if head.iter().any(|post| Some(post.as_str()) != owner) {
        return Err(DocumentError::Conflict);
    }
    let reserved: Vec<String> = sqlx::query_scalar(sq(
        "SELECT post_id FROM post_route_reservations WHERE space=$1 AND ((category_key=$2 AND slug_key=$3) OR (category=$4 AND slug=$5))",
    ))
    .bind(&location.space)
    .bind(portable_key(&location.category))
    .bind(portable_key(&location.slug))
    .bind(&location.category)
    .bind(&location.slug)
    .fetch_all(&mut **tx)
    .await?;
    if reserved.iter().any(|post| Some(post.as_str()) != owner) {
        return Err(DocumentError::Conflict);
    }
    if owner.is_some() && head.is_empty() && reserved.is_empty() {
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
    }
    Ok(())
}
pub(crate) async fn reserve_route(
    tx: &mut Tx<'_>,
    post: &str,
    location: &PostLocation,
) -> Result<(), DocumentError> {
    assert_route_available(tx, location, Some(post)).await?;
    sqlx::query(sq("INSERT INTO post_route_reservations(space,category,slug,post_id,category_key,slug_key) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(space,category,slug) DO UPDATE SET category_key=excluded.category_key,slug_key=excluded.slug_key")).bind(&location.space).bind(&location.category).bind(&location.slug).bind(post).bind(sakka_content::navigation::routes::portable_key(&location.category)).bind(sakka_content::navigation::routes::portable_key(&location.slug)).execute(&mut **tx).await?;
    Ok(())
}
async fn required_routes(
    tx: &mut Tx<'_>,
) -> Result<Vec<(String, String, String, String)>, DocumentError> {
    Ok(sqlx::query_as("SELECT s.post_id,s.space,s.category,s.slug FROM post_published_sources s WHERE NOT EXISTS(SELECT 1 FROM post_public_retirements t WHERE t.post_id=s.post_id) UNION SELECT h.post_id,r.space,r.category,r.slug FROM post_document_heads h JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=h.legacy_baseline_revision WHERE h.published_revision IS NULL AND NOT EXISTS(SELECT 1 FROM post_public_retirements t WHERE t.post_id=h.post_id) UNION SELECT c.post_id,c.space,c.category,c.slug FROM post_publication_claims c JOIN publication_operations o ON o.id=c.operation_id WHERE o.status IN ('queued','building') UNION SELECT e.post_id,e.space,e.category,e.slug FROM post_export_routes e JOIN post_export_generations g ON g.generation=e.generation WHERE g.finalized=FALSE OR e.generation=(SELECT active_generation FROM post_export_state WHERE id=1)").fetch_all(&mut **tx).await?)
}
/// Drop only claims unreferenced by published, pending, active or unfinished exports.
pub(crate) async fn reconcile_routes(tx: &mut Tx<'_>) -> Result<(), DocumentError> {
    let invalid:i64=sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads h WHERE h.published_revision IS NOT NULL AND NOT EXISTS(SELECT 1 FROM post_published_sources s WHERE s.post_id=h.post_id AND s.revision=h.published_revision)").fetch_one(&mut **tx).await?;
    if invalid != 0 {
        return Err(stored("Published post source is missing"));
    }
    let required = required_routes(tx).await?;
    let required_set: BTreeSet<_> = required.iter().cloned().collect();
    let current: Vec<(String, String, String, String)> =
        sqlx::query_as("SELECT post_id,space,category,slug FROM post_route_reservations")
            .fetch_all(&mut **tx)
            .await?;
    for (post, space, category, slug) in current {
        if !required_set.contains(&(post.clone(), space.clone(), category.clone(), slug.clone())) {
            sqlx::query(sq("DELETE FROM post_route_reservations WHERE space=$1 AND category=$2 AND slug=$3 AND post_id=$4")).bind(space).bind(category).bind(slug).bind(post).execute(&mut **tx).await?;
        }
    }
    for (post, space, category, slug) in required {
        reserve_route(
            tx,
            &post,
            &PostLocation {
                space,
                category,
                slug,
            },
        )
        .await?;
    }
    Ok(())
}
/// Build an immutable overlay from published captures or frozen eligible baselines.
pub async fn list_published_inputs(
    pool: &Pool,
    override_input: Option<&PublishedPostInput>,
) -> Result<PublishedInputOverlay, DocumentError> {
    let mut tx = begin_write(pool).await?;
    crate::sidebars::hold_queue(&mut tx).await?;
    let mut overlay = PublishedInputOverlay::default();
    let locations:Vec<(String,String,String)>=sqlx::query_as("SELECT space,category,slug FROM post_document_heads UNION SELECT r.space,r.category,r.slug FROM post_document_heads h JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=h.legacy_baseline_revision UNION SELECT space,category,slug FROM post_route_reservations").fetch_all(&mut **tx).await?;
    for (space, category, slug) in locations {
        overlay.suppressed.insert(PostLocation {
            space,
            category,
            slug,
        });
    }
    let mut selected = BTreeMap::new();
    let published:Vec<(String,i64)>=sqlx::query_as("SELECT s.input_json,h.published_revision FROM post_published_sources s JOIN post_document_heads h ON h.post_id=s.post_id WHERE NOT EXISTS(SELECT 1 FROM post_public_retirements t WHERE t.post_id=h.post_id)").fetch_all(&mut **tx).await?;
    for (json, revision) in published {
        let input = decode(&json)?;
        if input.revision != revision.to_string() {
            return Err(stored("Published revision mismatch"));
        }
        selected.insert(input.post_id.clone(), input);
    }
    let baselines:Vec<(String,i64,String,String,String,String,String,String)>=sqlx::query_as("SELECT h.post_id,h.legacy_baseline_revision,h.legacy_baseline_hash,r.raw_post,r.space,r.category,r.slug,r.source_hash FROM post_document_heads h JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=h.legacy_baseline_revision WHERE h.published_revision IS NULL AND NOT EXISTS(SELECT 1 FROM post_public_retirements t WHERE t.post_id=h.post_id)").fetch_all(&mut **tx).await?;
    for (post, revision, baseline_hash, raw, space, category, slug, source_hash) in baselines {
        if hash(&raw) != baseline_hash || baseline_hash != source_hash {
            return Err(stored("Legacy baseline hash mismatch"));
        }
        let input = PublishedPostInput::new(
            post.clone(),
            revision.to_string(),
            PostLocation {
                space,
                category,
                slug,
            },
            SourceEnvelope::parse(raw)?,
        )?;
        selected.insert(post, input);
    }
    if let Some(input) = override_input {
        input.validate()?;
        let pending:Option<String>=sqlx::query_scalar(sq("SELECT o.snapshot_json FROM publication_operations o JOIN post_publication_resources r ON r.id=o.resource_id WHERE o.resource_kind='post' AND r.post_id=$1 AND o.status IN ('queued','building')")).bind(&input.post_id).fetch_optional(&mut **tx).await?;
        if pending.as_deref().map(decode).transpose()?.as_ref() != Some(input) {
            return Err(DocumentError::Conflict);
        }
        selected.insert(input.post_id.clone(), input.clone());
    }
    overlay.posts = selected.into_values().collect();
    for input in &overlay.posts {
        overlay.suppressed.insert(input.location.clone());
    }
    overlay.validate()?;
    tx.commit().await?;
    Ok(overlay)
}
pub(super) async fn promote(tx: &mut Tx<'_>, op: &Operation) -> anyhow::Result<SucceededPost> {
    let value: serde_json::Value = serde_json::from_str(&op.snapshot_json)?;
    if value.get("kind").is_some() {
        let input: PostRemovalInput = serde_json::from_value(value)?;
        return removal::promote_removal(tx, op, &input).await;
    }
    let input = decode(&op.snapshot_json)?;
    anyhow::ensure!(
        op.revision.to_string() == input.revision,
        "Post publication revision mismatch"
    );
    let generation = op
        .generation
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("Post generation is missing"))?;
    let active: Option<String> =
        sqlx::query_scalar("SELECT active_generation FROM post_export_state WHERE id=1")
            .fetch_one(&mut **tx)
            .await?;
    anyhow::ensure!(
        active.as_deref() == Some(generation),
        "Post export generation is not active"
    );
    let receipt = crate::post_exports::get_in(tx, generation)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Post export receipt is missing"))?;
    anyhow::ensure!(
        receipt.finalized && receipt.overlay.posts.iter().any(|i| i == &input),
        "Post exports are not finalized for this input"
    );
    crate::posts::index_published_in(tx, &input).await?;
    let previous: Option<(String, String, String)> = sqlx::query_as(sq(
        "SELECT space,category,slug FROM post_published_sources WHERE post_id=$1",
    ))
    .bind(&input.post_id)
    .fetch_optional(&mut **tx)
    .await?;
    let previous_location = previous
        .map(|(space, category, slug)| PostLocation {
            space,
            category,
            slug,
        })
        .filter(|location| location != &input.location);
    sqlx::query(sq("INSERT INTO post_published_sources(post_id,revision,input_json,operation_id,generation,space,category,slug) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(post_id) DO UPDATE SET revision=excluded.revision,input_json=excluded.input_json,operation_id=excluded.operation_id,generation=excluded.generation,space=excluded.space,category=excluded.category,slug=excluded.slug")).bind(&input.post_id).bind(op.revision).bind(&op.snapshot_json).bind(&op.id).bind(generation).bind(&input.location.space).bind(&input.location.category).bind(&input.location.slug).execute(&mut **tx).await?;
    let (by, note, replaces): (i64, Option<String>, Option<i64>) = sqlx::query_as(sq(
        "SELECT requested_by,note,replaces_schedule FROM post_publication_claims WHERE operation_id=$1",
    ))
    .bind(&op.id)
    .fetch_one(&mut **tx)
    .await?;
    let draft = input.envelope.metadata().draft;
    record_live_version_in(
        tx,
        &input.post_id,
        op.revision,
        &input.envelope,
        Some(by),
        note.as_deref(),
    )
    .await?;
    // The upgrade that added the column filled it for unpublishes as well.
    if let Some(version) = replaces.filter(|_| !draft) {
        sqlx::query(sq(
            "UPDATE post_document_schedules SET state='cancelled' WHERE post_id=$1 AND version=$2 AND state='waiting'",
        ))
        .bind(&input.post_id)
        .bind(version)
        .execute(&mut **tx)
        .await?;
    }
    let changed = sqlx::query(sq(
        "UPDATE post_document_heads SET published_revision=$1,file_removed=FALSE WHERE post_id=$2",
    ))
    .bind(op.revision)
    .bind(&input.post_id)
    .execute(&mut **tx)
    .await?;
    anyhow::ensure!(
        changed.rows_affected() == 1,
        "Published post no longer exists"
    );
    sqlx::query(sq("DELETE FROM post_public_retirements WHERE post_id=$1"))
        .bind(&input.post_id)
        .execute(&mut **tx)
        .await?;
    Ok(SucceededPost {
        title: input.envelope.metadata().title.clone(),
        post_id: input.post_id,
        location: input.location,
        previous_location,
        action: if draft {
            PostAction::Unpublish
        } else {
            PostAction::Publish
        },
        note,
    })
}
#[cfg(test)]
pub(crate) mod tests;

mod publication_reads;
pub use publication_reads::published_post_ids;

mod removal;
mod unpublish;
pub use removal::{
    PostRemovalInput, PostRemovalKind, enqueue_post_removal, enqueue_post_removal_audited,
    operation_for_actor, removal_input,
};
pub use unpublish::{enqueue_unpublish, enqueue_unpublish_audited};
pub(crate) use unpublish::{record_unpublished_in, unpublished_form};

mod public_reads;
pub use public_reads::read_public_inputs;
