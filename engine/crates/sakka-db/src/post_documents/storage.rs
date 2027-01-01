//! Transaction-local identity, authorization and immutable source helpers.
//! Revision allocation survives pruning; publication transforms do not write files.
use super::*;
use crate::content_references::Connection;
use crate::grant_authority::{GrantError, SpaceGrant};
use sha2::{Digest, Sha256};
pub(super) type Tx<'a> = sqlx::Transaction<'a, Db>;
pub(super) const HEAD_COLUMNS: &str = "post_id,space,category,slug,owner_id,draft_revision,revision_counter,published_revision,legacy_baseline_revision,live_version,base_version,address_follows_title,draft_publish_hash,file_removed,deleted_at";
pub(super) const JOINED_HEAD_COLUMNS: &str = "h.post_id,h.space,h.category,h.slug,h.owner_id,h.draft_revision,h.revision_counter,h.published_revision,h.legacy_baseline_revision,h.live_version,h.base_version,h.address_follows_title,h.draft_publish_hash,h.file_removed,h.deleted_at";
#[derive(sqlx::FromRow)]
pub(crate) struct Head {
    pub post_id: String,
    pub space: String,
    pub category: String,
    pub slug: String,
    pub owner_id: Option<i64>,
    pub draft_revision: i64,
    pub revision_counter: i64,
    pub published_revision: Option<i64>,
    pub legacy_baseline_revision: Option<i64>,
    pub live_version: Option<i64>,
    pub base_version: Option<i64>,
    pub address_follows_title: bool,
    pub draft_publish_hash: Option<String>,
    pub file_removed: bool,
    pub deleted_at: Option<i64>,
}
impl Head {
    pub(crate) fn never_published(&self) -> bool {
        self.live_version.is_none() && self.legacy_baseline_revision.is_none()
    }

    pub fn location(&self) -> PostLocation {
        PostLocation {
            space: self.space.clone(),
            category: self.category.clone(),
            slug: self.slug.clone(),
        }
    }
}
#[derive(sqlx::FromRow)]
pub(super) struct StoredRevision {
    pub revision: i64,
    pub space: String,
    pub category: String,
    pub slug: String,
    pub raw_post: String,
    pub source_hash: String,
    pub created_by: i64,
    pub created_at: i64,
}
impl StoredRevision {
    pub fn into_record(self) -> RevisionRecord {
        RevisionRecord {
            revision: self.revision.to_string(),
            location: PostLocation {
                space: self.space,
                category: self.category,
                slug: self.slug,
            },
            raw_post: self.raw_post,
            source_hash: self.source_hash,
            created_by: self.created_by,
            created_at: self.created_at,
        }
    }
}
pub(super) fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub(crate) fn publish_form(envelope: &SourceEnvelope) -> Result<SourceEnvelope, DocumentError> {
    envelope
        .without_root_keys(&["draft", "publish_at"])
        .map_err(Into::into)
}
pub(crate) fn publish_hash(envelope: &SourceEnvelope) -> Result<String, DocumentError> {
    Ok(hash(publish_form(envelope)?.raw().as_bytes()))
}
pub(super) async fn record_publish_hash_in(
    tx: &mut Tx<'_>,
    head: &mut Head,
    envelope: &SourceEnvelope,
) -> Result<(), DocumentError> {
    let hash = publish_hash(envelope)?;
    if head.draft_publish_hash.as_ref() != Some(&hash) {
        sqlx::query(sq(
            "UPDATE post_document_heads SET draft_publish_hash=$1 WHERE post_id=$2",
        ))
        .bind(&hash)
        .bind(&head.post_id)
        .execute(&mut **tx)
        .await?;
        head.draft_publish_hash = Some(hash);
    }
    Ok(())
}
/// Allocate inside the caller's write transaction, independently of retained rows.
pub(crate) async fn allocate_revision_in(
    tx: &mut Tx<'_>,
    post: &str,
) -> Result<i64, DocumentError> {
    allocate_revision_on(tx, post).await
}

pub(crate) async fn allocate_revision_on(
    conn: &mut Connection,
    post: &str,
) -> Result<i64, DocumentError> {
    let next = sqlx::query_scalar(sq(
        "UPDATE post_document_heads SET revision_counter=revision_counter+1 WHERE post_id=$1 AND revision_counter<$2 RETURNING revision_counter",
    ))
    .bind(post)
    .bind(i64::MAX)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(next) = next {
        return Ok(next);
    }
    read_head(conn, post, false).await?;
    Err(DocumentError::Limit)
}
pub(super) fn valid_id(id: &str) -> Result<(), DocumentError> {
    let uuid = uuid::Uuid::parse_str(id)
        .map_err(|_| DocumentError::Invalid("Invalid document ID".into()))?;
    if uuid.to_string() != id {
        return Err(DocumentError::Invalid("Invalid document ID".into()));
    }
    Ok(())
}
fn positive_number(value: &str) -> Option<i64> {
    let number = value.parse::<i64>().ok()?;
    (number > 0 && number.to_string() == value).then_some(number)
}
pub(crate) fn revision(value: &str) -> Result<i64, DocumentError> {
    positive_number(value).ok_or_else(|| DocumentError::Invalid("Invalid saved revision".into()))
}
pub(crate) fn schedule_version(value: &str) -> Result<i64, DocumentError> {
    positive_number(value).ok_or_else(|| DocumentError::Invalid("Invalid schedule version".into()))
}
/// The location every write must pass. A stored row can predate this check.
pub(super) fn valid_location(l: &PostLocation) -> Result<(), DocumentError> {
    valid_stored_location(l)?;
    l.route_key()
        .map_err(|_| DocumentError::Invalid("Invalid document location".into()))?;
    Ok(())
}
/// A location a write sets or changes. Its space, category and slug must also
/// pass the rules the site build applies to every address it loads; writes that
/// keep an existing address use [`valid_location`], so older rows stay
/// editable. Those rules come before the route check, so an error names the
/// rule.
pub(super) fn valid_new_location(l: &PostLocation) -> Result<(), DocumentError> {
    valid_stored_location(l)?;
    sakka_content::identifier::check_address(&l.space, &l.category, &l.slug)
        .map_err(|error| DocumentError::Invalid(error.to_string()))?;
    valid_location(l)
}
/// The shape reads ask for, so a stored row the renderer rejects stays reachable.
pub(super) fn valid_stored_location(l: &PostLocation) -> Result<(), DocumentError> {
    for part in [&l.space, &l.category, &l.slug] {
        if part.len() > 255 {
            return Err(DocumentError::Limit);
        }
        if part.is_empty()
            || part == "."
            || part == ".."
            || part
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        {
            return Err(DocumentError::Invalid("Invalid document location".into()));
        }
    }
    Ok(())
}
pub(super) fn write_error(e: sqlx::Error) -> DocumentError {
    if e.as_database_error()
        .is_some_and(|e| e.is_unique_violation())
    {
        DocumentError::Conflict
    } else {
        DocumentError::from(e)
    }
}
pub(super) async fn authorize(
    tx: &mut Tx<'_>,
    user_id: i64,
    location: &PostLocation,
    owner: Option<Option<i64>>,
) -> Result<(), DocumentError> {
    let grant = crate::grant_authority::space_grant(tx, user_id, &location.space).await?;
    check_grant(&grant, user_id, owner)
}
pub(super) fn check_grant(
    grant: &SpaceGrant,
    user_id: i64,
    owner: Option<Option<i64>>,
) -> Result<(), DocumentError> {
    if !grant.can_write() || owner.is_some_and(|id| !grant.owns_or_admin(user_id, id)) {
        return Err(DocumentError::Denied);
    }
    if !grant.is_blog() {
        return Err(DocumentError::Invalid(
            "Managed documents require a blog space".into(),
        ));
    }
    Ok(())
}
/// Which heads a write may lock.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum HeadScope {
    /// A tombstoned head answers as missing, before any grant check.
    Active,
    /// A tombstoned head answers like a live one.
    Retained,
}
impl HeadScope {
    fn check(self, head: &Head) -> Result<(), DocumentError> {
        if self == Self::Active && head.deleted_at.is_some() {
            return Err(DocumentError::Missing);
        }
        Ok(())
    }
}
/// Take the writer's grant in the post's space, then lock the post's head until the
/// transaction ends. Lock order is publication queue, user, space, post, so the
/// caller has already taken the first two.
///
/// Only the head names the space, so the first read of it takes no lock, and every
/// decision uses the locked read. A head whose space changed between the two reads
/// answers a conflict: this transaction holds the old space's grant, and taking the
/// new space's after the head would break the order.
async fn lock_head(
    tx: &mut sqlx::Transaction<'_, Db>,
    actor: &WriteActor,
    post: &str,
    scope: HeadScope,
) -> Result<(Head, SpaceGrant), DocumentError> {
    let unlocked = read_head(tx, post, false).await?;
    scope.check(&unlocked)?;
    let grant = crate::grant_authority::space_grant(tx, actor.user_id(), &unlocked.space)
        .await
        .map_err(|error| without_grant(&unlocked, actor.user_id(), error))?;
    let head = read_head(tx, post, true).await?;
    if head.space != unlocked.space {
        return Err(DocumentError::Conflict);
    }
    scope.check(&head)?;
    Ok((head, grant))
}
/// Lock the head of `post` for a write by `actor`, with the grant it took. A
/// post the actor may not see answers [`DocumentError::Missing`], as one that
/// does not exist; the caller checks what the grant allows.
pub(crate) async fn lock_visible_head(
    tx: &mut sqlx::Transaction<'_, Db>,
    actor: &WriteActor,
    post: &str,
    scope: HeadScope,
) -> Result<(Head, SpaceGrant), DocumentError> {
    let (head, grant) = lock_head(tx, actor, post, scope).await?;
    require_visible(&head, actor.user_id(), &grant)?;
    Ok((head, grant))
}
/// [`lock_visible_head`] with the document store's answers for the grant it took.
pub(super) async fn lock_writable_head(
    tx: &mut Tx<'_>,
    actor: &WriteActor,
    post: &str,
    scope: HeadScope,
) -> Result<Head, DocumentError> {
    let (head, grant) = lock_visible_head(tx, actor, post, scope).await?;
    check_grant(&grant, actor.user_id(), Some(head.owner_id))?;
    Ok(head)
}
/// The head of `post` when `user_id` may read it, checked against the current
/// owner and space grant inside the caller's transaction.
///
/// The owner and a site admin holding a write role may learn the document
/// exists. Anyone else gets `Missing`, the same answer as for an id that never
/// existed: no grant in a missing or private space, no grant in a readable
/// space, or a grant without ownership. Only the owner hears `Denied`, when
/// the owner's write role is gone.
pub(super) async fn readable_head(
    tx: &mut Tx<'_>,
    user_id: i64,
    post: &str,
    scope: HeadScope,
) -> Result<Head, DocumentError> {
    let head = read_head(tx, post, false).await?;
    scope.check(&head)?;
    let grant = crate::grant_authority::space_grant(tx, user_id, &head.space)
        .await
        .map_err(|error| without_grant(&head, user_id, error))?;
    require_visible(&head, user_id, &grant)?;
    check_grant(&grant, user_id, Some(head.owner_id))?;
    Ok(head)
}
/// The answer for a caller with no grant in the head's space.
fn without_grant(head: &Head, user_id: i64, error: GrantError) -> DocumentError {
    match error {
        GrantError::Denied if head.owner_id == Some(user_id) => DocumentError::Denied,
        GrantError::Denied | GrantError::Hidden => DocumentError::Missing,
        other => other.into(),
    }
}
/// A grant that does not let `user_id` see the head answers as missing.
fn require_visible(head: &Head, user_id: i64, grant: &SpaceGrant) -> Result<(), DocumentError> {
    if head.owner_id == Some(user_id) || (grant.can_write() && grant.is_site_admin()) {
        Ok(())
    } else {
        Err(DocumentError::Missing)
    }
}
/// Where a head points and whether it is a tombstone, without its content or
/// an authority check: for routing a location to the identity that owns it.
pub(super) async fn head_address(
    tx: &mut Tx<'_>,
    post: &str,
) -> Result<(PostLocation, bool), DocumentError> {
    let head = read_head(tx, post, false).await?;
    Ok((head.location(), head.deleted_at.is_some()))
}
/// Lock the head for maintenance that acts for no user, such as upgrading a
/// stored record. Request paths read heads through [`readable_head`] or
/// [`lock_writable_head`].
pub(super) async fn maintenance_head(tx: &mut Tx<'_>, post: &str) -> Result<Head, DocumentError> {
    read_head(tx, post, true).await
}
async fn read_head(conn: &mut Connection, post: &str, lock: bool) -> Result<Head, DocumentError> {
    let sql = format!("SELECT {HEAD_COLUMNS} FROM post_document_heads WHERE post_id=$1");
    #[cfg(feature = "postgres")]
    let sql = if lock {
        format!("{sql} FOR UPDATE")
    } else {
        sql
    };
    #[cfg(feature = "sqlite")]
    let _ = lock;
    let head: Head = sqlx::query_as(sq(&sql))
        .bind(post)
        .fetch_optional(conn)
        .await?
        .ok_or(DocumentError::Missing)?;
    Ok(head)
}
pub(super) async fn find_id(
    tx: &mut Tx<'_>,
    l: &PostLocation,
) -> Result<Option<String>, DocumentError> {
    Ok(sqlx::query_scalar(sq("SELECT post_id FROM post_document_heads WHERE space=$1 AND category=$2 AND slug=$3 AND deleted_at IS NULL")).bind(&l.space).bind(&l.category).bind(&l.slug).fetch_optional(&mut **tx).await?)
}
pub(super) async fn envelope_at(
    tx: &mut Tx<'_>,
    post: &str,
    revision: i64,
) -> Result<SourceEnvelope, DocumentError> {
    let row: Option<(String, String)> = sqlx::query_as(sq(
        "SELECT raw_post,source_hash FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
    ))
    .bind(post)
    .bind(revision)
    .fetch_optional(&mut **tx)
    .await?;
    let (raw, stored_hash) = row.ok_or(DocumentError::Missing)?;
    if hash(raw.as_bytes()) != stored_hash {
        return Err(DocumentError::Storage(anyhow::anyhow!(
            "Stored source hash mismatch"
        )));
    }
    SourceEnvelope::parse(raw).map_err(Into::into)
}
pub(super) async fn schedule_at(
    conn: &mut Connection,
    post: &str,
) -> Result<Option<PostSchedule>, DocumentError> {
    let row:Option<(i64,i64,String,String,Option<String>)>=sqlx::query_as(sq("SELECT version,saved_revision,due_at,state,operation_id FROM post_document_schedules WHERE post_id=$1")).bind(post).fetch_optional(&mut *conn).await?;
    row.map(|(version, saved_revision, due_at, state, operation_id)| {
        Ok::<PostSchedule, DocumentError>(PostSchedule {
            version: version.to_string(),
            saved_revision: saved_revision.to_string(),
            due_at,
            state: PostScheduleState::try_from(state.as_str())?,
            operation_id,
        })
    })
    .transpose()
}
pub(super) async fn state_at(
    tx: &mut Tx<'_>,
    h: &Head,
    rev: i64,
) -> Result<PostDocumentState, DocumentError> {
    let document = envelope_at(tx, &h.post_id, rev).await?.draft();
    let schedule = schedule_at(tx, &h.post_id).await?;
    let status = crate::post_documents::status::status_for(
        tx,
        h,
        rev,
        schedule.as_ref(),
        sakka_content::dates::now_seconds(),
    )
    .await?;
    Ok(PostDocumentState {
        post_id: h.post_id.clone(),
        location: h.location(),
        draft_revision: rev.to_string(),
        published_revision: h.published_revision.map(|n| n.to_string()),
        document,
        schedule,
        status,
        live_version: h.live_version,
        address_follows_title: h.address_follows_title,
    })
}
/// Insert a revision that becomes the head's draft revision and point the catalog at it.
pub(super) async fn insert_revision(
    tx: &mut Tx<'_>,
    h: &Head,
    rev: i64,
    envelope: &SourceEnvelope,
    actor: &WriteActor,
    now: i64,
) -> Result<(), DocumentError> {
    insert_revision_at(
        tx,
        &h.post_id,
        &h.location(),
        rev,
        envelope,
        actor.user_id(),
        now,
    )
    .await?;
    capture_draft_in(tx, &h.post_id, rev, envelope, now).await
}
/// Point the catalog at a revision that has just become the head's draft revision.
pub(super) async fn capture_draft_in(
    tx: &mut Tx<'_>,
    post: &str,
    rev: i64,
    envelope: &SourceEnvelope,
    now: i64,
) -> Result<(), DocumentError> {
    catalog::capture_in(
        tx,
        post,
        rev,
        &hash(envelope.raw().as_bytes()),
        envelope.metadata(),
        envelope.content_type(),
        now,
    )
    .await
}
/// Insert an immutable revision and its binding proofs; the head and its catalog row are unchanged.
pub(crate) async fn insert_revision_at(
    tx: &mut Tx<'_>,
    post: &str,
    location: &PostLocation,
    rev: i64,
    envelope: &SourceEnvelope,
    created_by: i64,
    now: i64,
) -> Result<(), DocumentError> {
    valid_location(location)?;
    let source_hash = hash(envelope.raw().as_bytes());
    sqlx::query(sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)")).bind(post).bind(rev).bind(&location.space).bind(&location.category).bind(&location.slug).bind(envelope.raw()).bind(&source_hash).bind(created_by).bind(now).execute(&mut **tx).await.map_err(write_error)?;
    for binding in &envelope.draft().table_sources {
        if binding.resolution == sakka_content::content::table_sources::BindingResolution::Linked {
            sqlx::query(sq("INSERT INTO post_document_binding_proofs(post_id,revision,binding_id,connection_id,connection_revision,snapshot_id,snapshot_hash,fetched_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")).bind(post).bind(rev).bind(&binding.id).bind(&binding.connection_id).bind(&binding.connection_revision).bind(&binding.snapshot.id).bind(&binding.snapshot.sha256).bind(&binding.snapshot.fetched_at).execute(&mut **tx).await?;
        }
    }
    Ok(())
}
pub(super) fn create_envelope(d: &DocumentDraft) -> Result<SourceEnvelope, DocumentError> {
    SourceEnvelope::from_draft(d).map_err(Into::into)
}
