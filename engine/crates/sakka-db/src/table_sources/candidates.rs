//! Actor-scoped, expiring fetch proofs and transient authoring-session ownership.
//! Network fetching belongs to the engine; issue rechecks authority after I/O.
use crate::{Db, Pool, begin_write, post_documents::DocumentActor, sq};
use sakka_content::content::table_sources::{
    BindingResolution, CanonicalTable, TableBindingV1, TableSnapshotV1,
};
use serde::{Deserialize, Serialize};
type Tx = sqlx::Transaction<'static, Db>;
const TTL: i64 = 24 * 60 * 60;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum SourceTarget {
    Post {
        #[serde(rename = "postId")]
        post_id: String,
    },
    Draft {
        #[serde(rename = "draftSessionId")]
        draft_session_id: String,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartingSnapshot {
    pub id: String,
    pub sha256: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotRequest {
    pub target: SourceTarget,
    pub binding_id: String,
    pub expected_connection_revision: String,
    pub starting_snapshot: Option<StartingSnapshot>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotCandidate {
    pub target: SourceTarget,
    pub binding_id: String,
    pub connection_id: String,
    pub connection_revision: String,
    pub starting_snapshot: Option<StartingSnapshot>,
    pub snapshot: TableSnapshotV1,
    pub expires_at: String,
}
#[derive(Debug)]
pub enum CandidateError {
    CredentialRevoked,
    Denied,
    Missing,
    Conflict,
    Expired,
    SourceChanged,
    Invalid(&'static str),
    Limit,
    Storage(anyhow::Error),
}
impl std::fmt::Display for CandidateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::CredentialRevoked => "Credential is no longer valid",
            Self::Denied => "Source access denied",
            Self::Missing => "Source not found",
            Self::Conflict => "Source changed",
            Self::Expired => "Source snapshot expired",
            Self::SourceChanged => "Source configuration changed",
            Self::Invalid(s) => s,
            Self::Limit => "Source staging limit exceeded",
            Self::Storage(_) => "Source storage failed",
        })
    }
}
impl std::error::Error for CandidateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Storage(e) => Some(e.as_ref()),
            _ => None,
        }
    }
}
impl From<sqlx::Error> for CandidateError {
    fn from(e: sqlx::Error) -> Self {
        Self::Storage(e.into())
    }
}
/// Trusted preparation; transport cannot manufacture fetch authority.
#[derive(Debug)]
pub struct PreparedSnapshot {
    actor: i64,
    space: String,
    config: super::ConnectionConfig,
    request: SnapshotRequest,
}
impl PreparedSnapshot {
    pub fn config(&self) -> &super::ConnectionConfig {
        &self.config
    }
    pub fn request(&self) -> &SnapshotRequest {
        &self.request
    }
}
fn valid_id(id: &str) -> Result<(), CandidateError> {
    if uuid::Uuid::parse_str(id)
        .ok()
        .is_none_or(|id2| id2.to_string() != id)
    {
        return Err(CandidateError::Invalid("Invalid source identity"));
    }
    Ok(())
}
fn rev(s: &str) -> Result<i64, CandidateError> {
    let n = s
        .parse::<i64>()
        .map_err(|_| CandidateError::Invalid("Invalid source revision"))?;
    if n <= 0 || n.to_string() != s {
        return Err(CandidateError::Invalid("Invalid source revision"));
    }
    Ok(n)
}
fn valid_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn source_error(e: sakka_content::source_error::SourceError) -> CandidateError {
    match e {
        sakka_content::source_error::SourceError::Limit => CandidateError::Limit,
        _ => CandidateError::Invalid("Invalid captured source"),
    }
}
fn timestamp(now: i64) -> Result<String, CandidateError> {
    Ok(chrono::DateTime::from_timestamp(now, 0)
        .ok_or(CandidateError::Invalid("Invalid timestamp"))?
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}
async fn lock(tx: &mut Tx, key: &str) -> Result<(), CandidateError> {
    #[cfg(feature = "postgres")]
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(key)
        .execute(&mut **tx)
        .await?;
    #[cfg(feature = "sqlite")]
    let _ = (tx, key);
    Ok(())
}
async fn hold(tx: &mut Tx, actor: &DocumentActor) -> Result<(), CandidateError> {
    if actor
        .holds_credential(tx)
        .await
        .map_err(CandidateError::Storage)?
    {
        Ok(())
    } else {
        Err(CandidateError::CredentialRevoked)
    }
}
async fn membership(tx: &mut Tx, actor: i64, space: &str) -> Result<String, CandidateError> {
    if space.is_empty() || space.len() > 255 || space.chars().any(char::is_control) {
        return Err(CandidateError::Invalid("Invalid source space"));
    }
    #[cfg(feature = "postgres")]
    let sql = "SELECT u.role,p.role,s.space_type FROM users u JOIN space_permissions p ON p.user_id=u.id JOIN spaces s ON s.slug=p.space_slug WHERE u.id=$1 AND p.space_slug=$2 FOR SHARE OF u,p,s";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT u.role,p.role,s.space_type FROM users u JOIN space_permissions p ON p.user_id=u.id JOIN spaces s ON s.slug=p.space_slug WHERE u.id=$1 AND p.space_slug=$2";
    let row: Option<(String, String, String)> = sqlx::query_as(sq(sql))
        .bind(actor)
        .bind(space)
        .fetch_optional(&mut **tx)
        .await?;
    let Some((global, role, kind)) = row else {
        return Err(
            if crate::grant_authority::hidden_without_grant(tx, space).await? {
                CandidateError::Missing
            } else {
                CandidateError::Denied
            },
        );
    };
    if !crate::permissions::is_write_role(&role) || kind != "blog" {
        return Err(CandidateError::Denied);
    }
    Ok(global)
}
async fn claim(
    tx: &mut Tx,
    actor: i64,
    space: &str,
    session: &str,
    now: i64,
) -> Result<(), CandidateError> {
    valid_id(session)?;
    lock(tx, &format!("authoring-session:{session}")).await?;
    let row:Option<(i64,String,Option<String>)>=sqlx::query_as(sq("SELECT owner_id,space_slug,adopted_post_id FROM authoring_sessions WHERE draft_session_id=$1")).bind(session).fetch_optional(&mut **tx).await?;
    if let Some((owner, stored_space, adopted)) = row {
        if owner != actor || stored_space != space {
            return Err(CandidateError::Denied);
        }
        if adopted.is_some() {
            return Err(CandidateError::Conflict);
        }
    }
    sqlx::query(sq("INSERT INTO authoring_sessions(owner_id,space_slug,draft_session_id,expires_at) VALUES($1,$2,$3,$4) ON CONFLICT(owner_id,space_slug,draft_session_id) DO UPDATE SET expires_at=excluded.expires_at")).bind(actor).bind(space).bind(session).bind(now.checked_add(TTL).ok_or(CandidateError::Limit)?).execute(&mut **tx).await?;
    Ok(())
}
async fn target(
    tx: &mut Tx,
    actor: i64,
    space: &str,
    t: &SourceTarget,
    now: i64,
) -> Result<Vec<TableBindingV1>, CandidateError> {
    let global = membership(tx, actor, space).await?;
    match t {
        SourceTarget::Draft { draft_session_id } => {
            claim(tx, actor, space, draft_session_id, now).await?;
            Ok(vec![])
        }
        SourceTarget::Post { post_id } => {
            valid_id(post_id)?;
            #[cfg(feature = "postgres")]
            let sql = "SELECT owner_id,draft_revision FROM post_document_heads WHERE post_id=$1 AND space=$2 AND deleted_at IS NULL FOR UPDATE";
            #[cfg(feature = "sqlite")]
            let sql = "SELECT owner_id,draft_revision FROM post_document_heads WHERE post_id=$1 AND space=$2 AND deleted_at IS NULL";
            let row: Option<(Option<i64>, i64)> = sqlx::query_as(sq(sql))
                .bind(post_id)
                .bind(space)
                .fetch_optional(&mut **tx)
                .await?;
            let (owner, revision) = row.ok_or(CandidateError::Missing)?;
            if owner != Some(actor) && global != "admin" {
                return Err(CandidateError::Denied);
            }
            let raw: String = sqlx::query_scalar(sq(
                "SELECT raw_post FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
            ))
            .bind(post_id)
            .bind(revision)
            .fetch_one(&mut **tx)
            .await?;
            Ok(
                sakka_content::content::source_envelope::SourceEnvelope::parse(raw)
                    .map_err(|e| CandidateError::Storage(e.into()))?
                    .draft()
                    .table_sources,
            )
        }
    }
}
async fn config(
    tx: &mut Tx,
    space: &str,
    id: &str,
    expected: &str,
) -> Result<super::ConnectionConfig, CandidateError> {
    valid_id(id)?;
    let expected = rev(expected)?;
    #[cfg(feature = "postgres")]
    let sql = "SELECT c.label,c.current_revision,c.disabled,r.endpoint,r.mapping_json,r.created_at FROM table_source_connections c JOIN table_source_connection_revisions r ON r.connection_id=c.id AND r.revision=c.current_revision WHERE c.id=$1 AND c.space_slug=$2 FOR SHARE OF c";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT c.label,c.current_revision,c.disabled,r.endpoint,r.mapping_json,r.created_at FROM table_source_connections c JOIN table_source_connection_revisions r ON r.connection_id=c.id AND r.revision=c.current_revision WHERE c.id=$1 AND c.space_slug=$2";
    let row: Option<(String, i64, bool, String, String, i64)> = sqlx::query_as(sq(sql))
        .bind(id)
        .bind(space)
        .fetch_optional(&mut **tx)
        .await?;
    let (label, revision, disabled, endpoint, json, created_at) =
        row.ok_or(CandidateError::Missing)?;
    if disabled || revision != expected {
        return Err(CandidateError::SourceChanged);
    }
    let mapping = serde_json::from_str(&json).map_err(|e| CandidateError::Storage(e.into()))?;
    Ok(super::ConnectionConfig {
        connection: super::ConnectionSummary {
            id: id.into(),
            space_slug: space.into(),
            label,
            current_revision: revision,
            disabled,
        },
        revision,
        endpoint,
        mapping,
        created_at,
    })
}
fn validate_request(r: &SnapshotRequest) -> Result<(), CandidateError> {
    valid_id(&r.binding_id)?;
    rev(&r.expected_connection_revision)?;
    if let Some(s) = &r.starting_snapshot {
        valid_id(&s.id)?;
        if !valid_hash(&s.sha256) {
            return Err(CandidateError::Invalid("Invalid starting snapshot"));
        }
    }
    Ok(())
}
async fn starting(
    tx: &mut Tx,
    actor: i64,
    space: &str,
    connection: &str,
    r: &SnapshotRequest,
    current: &[TableBindingV1],
    now: i64,
) -> Result<(), CandidateError> {
    if let SourceTarget::Draft { draft_session_id } = &r.target {
        if let Some(s) = &r.starting_snapshot {
            let found:Option<String>=sqlx::query_scalar(sq("SELECT id FROM table_source_candidates WHERE owner_id=$1 AND space_slug=$2 AND draft_session_id=$3 AND binding_id=$4 AND connection_id=$5 AND connection_revision=$6 AND id=$7 AND sha256=$8 AND expires_at>$9")).bind(actor).bind(space).bind(draft_session_id).bind(&r.binding_id).bind(connection).bind(rev(&r.expected_connection_revision)?).bind(&s.id).bind(&s.sha256).bind(now).fetch_optional(&mut **tx).await?;
            if found.is_none() {
                return Err(CandidateError::Conflict);
            }
        }
        return Ok(());
    }
    let old = current.iter().find(|b| b.id == r.binding_id);
    let refresh = old.filter(|b| {
        b.connection_id == connection
            && b.connection_revision == r.expected_connection_revision
            && b.resolution == BindingResolution::Linked
    });
    match (refresh, &r.starting_snapshot) {
        (Some(b), Some(s)) if b.snapshot.id == s.id && b.snapshot.sha256 == s.sha256 => Ok(()),
        (None, None) => Ok(()),
        _ => Err(CandidateError::Conflict),
    }
}
/// Claim target access and capture the enabled exact configuration before fetching.
pub async fn prepare_snapshot(
    pool: &Pool,
    actor: &DocumentActor,
    space: &str,
    connection: &str,
    request: SnapshotRequest,
    now: i64,
) -> Result<PreparedSnapshot, CandidateError> {
    validate_request(&request)?;
    timestamp(now)?;
    let mut tx = begin_write(pool).await?;
    hold(&mut tx, actor).await?;
    let current = target(&mut tx, actor.user_id, space, &request.target, now).await?;
    let config = config(
        &mut tx,
        space,
        connection,
        &request.expected_connection_revision,
    )
    .await?;
    starting(
        &mut tx,
        actor.user_id,
        space,
        connection,
        &request,
        &current,
        now,
    )
    .await?;
    tx.commit().await?;
    Ok(PreparedSnapshot {
        actor: actor.user_id,
        space: space.into(),
        config,
        request,
    })
}
/// Store only canonical captured data after rechecking the preparation's authority.
pub async fn issue_snapshot(
    pool: &Pool,
    actor: &DocumentActor,
    space: &str,
    prepared: PreparedSnapshot,
    table: &CanonicalTable,
    now: i64,
) -> Result<SnapshotCandidate, CandidateError> {
    let actor_id = actor.user_id;
    if prepared.actor != actor_id || prepared.space != space {
        return Err(CandidateError::Denied);
    }
    let canonical = sakka_content::content::table_sources::parse_canonical_csv(&table.csv_utf8)
        .map_err(source_error)?;
    if canonical.sha256 != table.sha256 {
        return Err(CandidateError::Invalid("Snapshot hash mismatch"));
    }
    let fetched_at = timestamp(now)?;
    let expiry = now.checked_add(TTL).ok_or(CandidateError::Limit)?;
    let r = &prepared.request;
    let connection = &prepared.config.connection.id;
    let mut tx = begin_write(pool).await?;
    hold(&mut tx, actor).await?;
    let current = target(&mut tx, actor_id, space, &r.target, now).await?;
    config(&mut tx, space, connection, &r.expected_connection_revision).await?;
    starting(&mut tx, actor_id, space, connection, r, &current, now).await?;
    lock(&mut tx, &format!("source-quota:{actor_id}")).await?;
    sqlx::query(sq(
        "DELETE FROM table_source_candidates WHERE owner_id=$1 AND expires_at<=$2",
    ))
    .bind(actor_id)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    sqlx::query(sq("DELETE FROM authoring_sessions WHERE owner_id=$1 AND expires_at<=$2 AND adopted_post_id IS NULL AND NOT EXISTS (SELECT 1 FROM table_source_candidates c WHERE c.owner_id=authoring_sessions.owner_id AND c.space_slug=authoring_sessions.space_slug AND c.draft_session_id=authoring_sessions.draft_session_id)"))
        .bind(actor_id).bind(now).execute(&mut **tx).await?;
    let(count,bytes):(i64,i64)=sqlx::query_as(sq("SELECT COUNT(*),COALESCE(SUM(OCTET_LENGTH(csv_utf8)),0) FROM table_source_candidates WHERE owner_id=$1")).bind(actor_id).fetch_one(&mut **tx).await?;
    if count >= 16
        || bytes
            .checked_add(table.csv_utf8.len() as i64)
            .is_none_or(|n| n > 16 * 1024 * 1024)
    {
        return Err(CandidateError::Limit);
    }
    let snapshot = TableSnapshotV1 {
        id: uuid::Uuid::new_v4().to_string(),
        csv_utf8: table.csv_utf8.clone(),
        sha256: table.sha256.clone(),
        fetched_at,
    };
    let (post, draft) = match &r.target {
        SourceTarget::Post { post_id } => (Some(post_id.as_str()), None),
        SourceTarget::Draft { draft_session_id } => (None, Some(draft_session_id.as_str())),
    };
    sqlx::query(sq("INSERT INTO table_source_candidates(id,owner_id,space_slug,post_id,draft_session_id,binding_id,connection_id,connection_revision,starting_id,starting_hash,csv_utf8,sha256,fetched_at,expires_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)")).bind(&snapshot.id).bind(actor_id).bind(space).bind(post).bind(draft).bind(&r.binding_id).bind(connection).bind(rev(&r.expected_connection_revision)?).bind(r.starting_snapshot.as_ref().map(|s|s.id.as_str())).bind(r.starting_snapshot.as_ref().map(|s|s.sha256.as_str())).bind(&snapshot.csv_utf8).bind(&snapshot.sha256).bind(&snapshot.fetched_at).bind(expiry).execute(&mut **tx).await?;
    let result = SnapshotCandidate {
        target: r.target.clone(),
        binding_id: r.binding_id.clone(),
        connection_id: connection.clone(),
        connection_revision: r.expected_connection_revision.clone(),
        starting_snapshot: r.starting_snapshot.clone(),
        snapshot,
        expires_at: timestamp(expiry)?,
    };
    tx.commit().await?;
    Ok(result)
}
#[derive(sqlx::FromRow)]
struct CandidateRow {
    owner_id: i64,
    space_slug: String,
    post_id: Option<String>,
    draft_session_id: Option<String>,
    binding_id: String,
    connection_id: String,
    connection_revision: i64,
    starting_id: Option<String>,
    starting_hash: Option<String>,
    csv_utf8: String,
    sha256: String,
    fetched_at: String,
    expires_at: i64,
}
#[derive(Default)]
struct RetainedSources {
    revisions: std::collections::HashMap<(String, i64), Vec<TableBindingV1>>,
    #[cfg(test)]
    source_reads: usize,
}
async fn retained(
    tx: &mut Tx,
    post: &str,
    b: &TableBindingV1,
    sources: &mut RetainedSources,
) -> Result<bool, CandidateError> {
    if post.is_empty() {
        return Ok(false);
    }
    // Check the complete indexed tuple for every binding; cached source never
    // grants a different binding or snapshot permission by itself.
    let revision: Option<i64> =
        sqlx::query_scalar(sq("SELECT revision FROM post_document_binding_proofs
         WHERE post_id=$1 AND binding_id=$2 AND connection_id=$3
           AND connection_revision=$4 AND snapshot_id=$5
           AND snapshot_hash=$6 AND fetched_at=$7 ORDER BY revision LIMIT 1"))
        .bind(post)
        .bind(&b.id)
        .bind(&b.connection_id)
        .bind(&b.connection_revision)
        .bind(&b.snapshot.id)
        .bind(&b.snapshot.sha256)
        .bind(&b.snapshot.fetched_at)
        .fetch_optional(&mut **tx)
        .await?;
    let Some(revision) = revision else {
        return Ok(false);
    };
    let key = (post.to_owned(), revision);
    if !sources.revisions.contains_key(&key) {
        #[cfg(test)]
        {
            sources.source_reads += 1;
        }
        let raw: String = sqlx::query_scalar(sq(
            "SELECT raw_post FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
        ))
        .bind(post)
        .bind(revision)
        .fetch_one(&mut **tx)
        .await?;
        let envelope = sakka_content::content::source_envelope::SourceEnvelope::parse(raw)
            .map_err(|e| CandidateError::Storage(e.into()))?;
        sources
            .revisions
            .insert(key.clone(), envelope.draft().table_sources);
    }
    // Compare the actual cached CSV bytes and every other binding field.
    Ok(sources.revisions[&key].iter().any(|old| old == b))
}
async fn check_bindings(
    tx: &mut Tx,
    actor: i64,
    space: &str,
    target: &SourceTarget,
    bindings: &[TableBindingV1],
    current: &[TableBindingV1],
    now: i64,
) -> Result<RetainedSources, CandidateError> {
    sakka_content::content::table_sources::validate_table_sources(bindings)
        .map_err(source_error)?;
    let mut sources = RetainedSources::default();
    for b in bindings {
        rev(&b.connection_revision)?;
        if b.resolution == BindingResolution::Unresolved {
            continue;
        }
        if let SourceTarget::Post { post_id } = target {
            if retained(tx, post_id, b, &mut sources).await? {
                continue;
            }
        }
        let row:Option<CandidateRow>=sqlx::query_as(sq("SELECT owner_id,space_slug,post_id,draft_session_id,binding_id,connection_id,connection_revision,starting_id,starting_hash,csv_utf8,sha256,fetched_at,expires_at FROM table_source_candidates WHERE id=$1 AND owner_id=$2 AND space_slug=$3")).bind(&b.snapshot.id).bind(actor).bind(space).fetch_optional(&mut **tx).await?;
        let row = row.ok_or(CandidateError::Denied)?;
        let target_matches = match target {
            SourceTarget::Post { post_id } => {
                row.post_id.as_ref() == Some(post_id) && row.draft_session_id.is_none()
            }
            SourceTarget::Draft { draft_session_id } => {
                row.draft_session_id.as_ref() == Some(draft_session_id) && row.post_id.is_none()
            }
        };
        if row.owner_id != actor
            || row.space_slug != space
            || !target_matches
            || row.binding_id != b.id
            || row.connection_id != b.connection_id
            || row.connection_revision.to_string() != b.connection_revision
            || row.csv_utf8 != b.snapshot.csv_utf8
            || row.sha256 != b.snapshot.sha256
            || row.fetched_at != b.snapshot.fetched_at
        {
            return Err(CandidateError::Denied);
        }
        if row.expires_at <= now {
            return Err(CandidateError::Expired);
        }
        config(tx, space, &b.connection_id, &b.connection_revision).await?;
        let start = match (row.starting_id, row.starting_hash) {
            (Some(id), Some(sha256)) => Some(StartingSnapshot { id, sha256 }),
            (None, None) => None,
            _ => {
                return Err(CandidateError::Storage(anyhow::anyhow!(
                    "Invalid stored starting snapshot"
                )));
            }
        };
        let r = SnapshotRequest {
            target: target.clone(),
            binding_id: b.id.clone(),
            expected_connection_revision: b.connection_revision.clone(),
            starting_snapshot: start,
        };
        starting(tx, actor, space, &b.connection_id, &r, current, now).await?;
    }
    Ok(sources)
}
/// Claim transient ownership and validate preview input under the same transaction.
pub async fn validate_preview(
    pool: &Pool,
    actor: &DocumentActor,
    space: &str,
    target_id: &SourceTarget,
    bindings: &[TableBindingV1],
    now: i64,
) -> Result<(), CandidateError> {
    let mut tx = begin_write(pool).await?;
    hold(&mut tx, actor).await?;
    let current = target(&mut tx, actor.user_id, space, target_id, now).await?;
    check_bindings(
        &mut tx,
        actor.user_id,
        space,
        target_id,
        bindings,
        &current,
        now,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
/// Source writes call this directly so validation and draft-session adoption roll back together.
pub(crate) async fn validate_bindings(
    tx: &mut Tx,
    actor: i64,
    space: &str,
    post: &str,
    draft_session: Option<&str>,
    bindings: &[TableBindingV1],
    now: i64,
) -> Result<(), CandidateError> {
    let target_id = match draft_session {
        Some(id) => SourceTarget::Draft {
            draft_session_id: id.into(),
        },
        None => SourceTarget::Post {
            post_id: post.into(),
        },
    };
    let current = target(tx, actor, space, &target_id, now).await?;
    check_bindings(tx, actor, space, &target_id, bindings, &current, now).await?;
    if let Some(session) = draft_session {
        sqlx::query(sq("UPDATE authoring_sessions SET adopted_post_id=$1 WHERE owner_id=$2 AND space_slug=$3 AND draft_session_id=$4 AND adopted_post_id IS NULL")).bind(post).bind(actor).bind(space).bind(session).execute(&mut **tx).await?;
        sqlx::query(sq("UPDATE table_source_candidates SET post_id=$1,draft_session_id=NULL WHERE owner_id=$2 AND space_slug=$3 AND draft_session_id=$4")).bind(post).bind(actor).bind(space).bind(session).execute(&mut **tx).await?;
    }
    Ok(())
}

#[cfg(test)]
pub(super) async fn retained_source_read_count(
    pool: &Pool,
    actor: i64,
    space: &str,
    target_id: &SourceTarget,
    bindings: &[TableBindingV1],
    now: i64,
) -> Result<usize, CandidateError> {
    let mut tx = begin_write(pool).await?;
    let current = target(&mut tx, actor, space, target_id, now).await?;
    let sources = check_bindings(&mut tx, actor, space, target_id, bindings, &current, now).await?;
    tx.commit().await?;
    Ok(sources.source_reads)
}
