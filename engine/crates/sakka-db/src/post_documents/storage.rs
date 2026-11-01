//! Transaction-local identity, authorization and immutable source helpers.
use super::*;
use sha2::{Digest, Sha256};
pub(super) type Tx = sqlx::Transaction<'static, Db>;
#[derive(sqlx::FromRow)]
pub(super) struct Head {
    pub post_id: String,
    pub space: String,
    pub category: String,
    pub slug: String,
    pub owner_id: Option<i64>,
    pub draft_revision: i64,
    pub published_revision: Option<i64>,
    pub deleted_at: Option<i64>,
}
impl Head {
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
pub(super) fn valid_id(id: &str) -> Result<(), DocumentError> {
    let uuid = uuid::Uuid::parse_str(id)
        .map_err(|_| DocumentError::Invalid("Invalid document ID".into()))?;
    if uuid.to_string() != id {
        return Err(DocumentError::Invalid("Invalid document ID".into()));
    }
    Ok(())
}
pub(super) fn revision(value: &str) -> Result<i64, DocumentError> {
    let n = value
        .parse::<i64>()
        .map_err(|_| DocumentError::Invalid("Invalid saved revision".into()))?;
    if n <= 0 || n.to_string() != value {
        return Err(DocumentError::Invalid("Invalid saved revision".into()));
    }
    Ok(n)
}
/// The location every write must pass. A stored row can predate this check.
pub(super) fn valid_location(l: &PostLocation) -> Result<(), DocumentError> {
    valid_stored_location(l)?;
    l.route_key()
        .map_err(|_| DocumentError::Invalid("Invalid document location".into()))?;
    Ok(())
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
pub(crate) async fn hold_credential(
    tx: &mut sqlx::Transaction<'_, Db>,
    actor: &DocumentActor,
) -> Result<(), DocumentError> {
    if actor
        .holds_credential(tx)
        .await
        .map_err(DocumentError::Storage)?
    {
        Ok(())
    } else {
        Err(DocumentError::CredentialRevoked)
    }
}
/// The answer for a caller with no grant row in `space`.
pub(crate) async fn no_grant(
    tx: &mut sqlx::Transaction<'_, Db>,
    space: &str,
) -> Result<DocumentError, DocumentError> {
    Ok(
        if crate::grant_authority::hidden_without_grant(tx, space).await? {
            DocumentError::Missing
        } else {
            DocumentError::Denied
        },
    )
}
pub(super) async fn authorize(
    tx: &mut Tx,
    actor: &DocumentActor,
    location: &PostLocation,
    owner: Option<Option<i64>>,
) -> Result<(), DocumentError> {
    #[cfg(feature = "postgres")]
    let sql = "SELECT u.role,p.role,s.space_type FROM users u JOIN space_permissions p ON p.user_id=u.id JOIN spaces s ON s.slug=p.space_slug WHERE u.id=$1 AND p.space_slug=$2 FOR SHARE OF u,p,s";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT u.role,p.role,s.space_type FROM users u JOIN space_permissions p ON p.user_id=u.id JOIN spaces s ON s.slug=p.space_slug WHERE u.id=$1 AND p.space_slug=$2";
    let row: Option<(String, String, String)> = sqlx::query_as(sq(sql))
        .bind(actor.user_id)
        .bind(&location.space)
        .fetch_optional(&mut **tx)
        .await?;
    let Some((global, role, kind)) = row else {
        return Err(no_grant(tx, &location.space).await?);
    };
    if !crate::permissions::is_write_role(&role)
        || owner.is_some_and(|id| id != Some(actor.user_id) && global != "admin")
    {
        return Err(DocumentError::Denied);
    }
    if kind != "blog" {
        return Err(DocumentError::Invalid(
            "Managed documents require a blog space".into(),
        ));
    }
    Ok(())
}
pub(super) async fn load_head(tx: &mut Tx, post: &str, lock: bool) -> Result<Head, DocumentError> {
    let head = load_retained_head(tx, post, lock).await?;
    if head.deleted_at.is_some() {
        return Err(DocumentError::Missing);
    }
    Ok(head)
}
/// Retained source reads still authorize against the current owner and space.
pub(super) async fn load_retained_head(
    tx: &mut Tx,
    post: &str,
    lock: bool,
) -> Result<Head, DocumentError> {
    let sql = "SELECT post_id,space,category,slug,owner_id,draft_revision,published_revision,deleted_at FROM post_document_heads WHERE post_id=$1";
    #[cfg(feature = "postgres")]
    let sql = if lock {
        format!("{sql} FOR UPDATE")
    } else {
        sql.into()
    };
    #[cfg(feature = "sqlite")]
    let _ = lock;
    let head: Head = sqlx::query_as(sq(&sql))
        .bind(post)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(DocumentError::Missing)?;
    Ok(head)
}
pub(super) async fn find_id(
    tx: &mut Tx,
    l: &PostLocation,
) -> Result<Option<String>, DocumentError> {
    Ok(sqlx::query_scalar(sq("SELECT post_id FROM post_document_heads WHERE space=$1 AND category=$2 AND slug=$3 AND deleted_at IS NULL")).bind(&l.space).bind(&l.category).bind(&l.slug).fetch_optional(&mut **tx).await?)
}
pub(super) async fn envelope_at(
    tx: &mut Tx,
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
pub(super) async fn state_at(
    tx: &mut Tx,
    h: &Head,
    rev: i64,
) -> Result<PostDocumentState, DocumentError> {
    let document = envelope_at(tx, &h.post_id, rev).await?.draft();
    let row:Option<(i64,i64,String,String,Option<String>)>=sqlx::query_as(sq("SELECT version,saved_revision,due_at,state,operation_id FROM post_document_schedules WHERE post_id=$1")).bind(&h.post_id).fetch_optional(&mut **tx).await?;
    let schedule = row
        .map(|(version, saved_revision, due_at, state, operation_id)| {
            Ok::<PostSchedule, DocumentError>(PostSchedule {
                version: version.to_string(),
                saved_revision: saved_revision.to_string(),
                due_at,
                state: PostScheduleState::try_from(state.as_str())?,
                operation_id,
            })
        })
        .transpose()?;
    Ok(PostDocumentState {
        post_id: h.post_id.clone(),
        location: h.location(),
        draft_revision: rev.to_string(),
        published_revision: h.published_revision.map(|n| n.to_string()),
        document,
        schedule,
    })
}
pub(super) async fn insert_revision(
    tx: &mut Tx,
    h: &Head,
    rev: i64,
    envelope: &SourceEnvelope,
    actor: &DocumentActor,
    now: i64,
) -> Result<(), DocumentError> {
    valid_location(&h.location())?;
    let source_hash = hash(envelope.raw().as_bytes());
    sqlx::query(sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)")).bind(&h.post_id).bind(rev).bind(&h.space).bind(&h.category).bind(&h.slug).bind(envelope.raw()).bind(&source_hash).bind(actor.user_id).bind(now).execute(&mut **tx).await.map_err(write_error)?;
    catalog::capture_in(
        tx,
        &h.post_id,
        rev,
        &source_hash,
        envelope.metadata(),
        envelope.content_type(),
        now,
    )
    .await?;
    for binding in &envelope.draft().table_sources {
        if binding.resolution == sakka_content::content::table_sources::BindingResolution::Linked {
            sqlx::query(sq("INSERT INTO post_document_binding_proofs(post_id,revision,binding_id,connection_id,connection_revision,snapshot_id,snapshot_hash,fetched_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")).bind(&h.post_id).bind(rev).bind(&binding.id).bind(&binding.connection_id).bind(&binding.connection_revision).bind(&binding.snapshot.id).bind(&binding.snapshot.sha256).bind(&binding.snapshot.fetched_at).execute(&mut **tx).await?;
        }
    }
    Ok(())
}
pub(super) fn create_envelope(d: &DocumentDraft) -> Result<SourceEnvelope, DocumentError> {
    SourceEnvelope::from_draft(d).map_err(Into::into)
}
