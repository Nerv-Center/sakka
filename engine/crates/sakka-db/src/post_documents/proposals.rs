//! Bounded private observations of external edits; acceptance uses fresh access and CAS.
use super::*;
use crate::content_references::Connection;
use crate::grant_authority::BackgroundWork;
use serde::Serialize;
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExternalProposalSummary {
    pub source_hash: String,
    pub location: PostLocation,
    pub observed_at: i64,
}
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExternalProposal {
    pub source_hash: String,
    pub location: PostLocation,
    pub observed_at: i64,
    pub raw_post: String,
}
/// The watcher holds the legacy writer, so file observations cannot race adoption.
pub(crate) async fn observe_in(
    conn: &mut Connection,
    post: &str,
    location: &PostLocation,
    raw: &str,
) -> Result<(), DocumentError> {
    observe_source_in(conn, post, location, raw, false).await
}
async fn observe_source_in(
    conn: &mut Connection,
    post: &str,
    location: &PostLocation,
    raw: &str,
    renamed: bool,
) -> Result<(), DocumentError> {
    if raw.len() > 8 * 1024 * 1024 {
        return Err(DocumentError::Limit);
    }
    let source_hash = hash(raw.as_bytes());
    let existing:i64=sqlx::query_scalar(sq("SELECT COUNT(*) FROM (SELECT source_hash FROM post_document_revisions WHERE post_id=$1 AND source_hash=$2 UNION SELECT source_hash FROM post_document_external_proposals WHERE post_id=$3 AND source_hash=$4) known")).bind(post).bind(&source_hash).bind(post).bind(&source_hash).fetch_one(&mut *conn).await?;
    if existing != 0 && !renamed {
        return Ok(());
    }
    if renamed {
        let known:i64=sqlx::query_scalar(sq("SELECT COUNT(*) FROM post_document_external_proposals WHERE post_id=$1 AND source_hash=$2")).bind(post).bind(&source_hash).fetch_one(&mut *conn).await?;
        if known != 0 {
            return Ok(());
        }
    }
    let published: Option<String> = sqlx::query_scalar(sq(
        "SELECT input_json FROM post_published_sources WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_optional(&mut *conn)
    .await?;
    if !renamed && let Some(json) = published {
        let input: sakka_content::content::published_inputs::PublishedPostInput =
            serde_json::from_str(&json).map_err(|e| DocumentError::Storage(e.into()))?;
        input.validate()?;
        if input.envelope.raw() == raw {
            return Ok(());
        }
    }
    if !renamed
        && crate::post_exports::contains_source_in(conn, post, raw)
            .await
            .map_err(DocumentError::Storage)?
    {
        return Ok(());
    }
    #[cfg(feature = "sqlite")]
    let sql = "SELECT COUNT(*),COALESCE(SUM(length(CAST(raw_post AS BLOB))),0) FROM post_document_external_proposals WHERE post_id=$1";
    #[cfg(feature = "postgres")]
    let sql = "SELECT COUNT(*),COALESCE(SUM(octet_length(raw_post)),0)::bigint FROM post_document_external_proposals WHERE post_id=$1";
    let (count, bytes): (i64, i64) = sqlx::query_as(sq(sql))
        .bind(post)
        .fetch_one(&mut *conn)
        .await?;
    #[cfg(feature = "sqlite")]
    let sql = "SELECT COUNT(*),COALESCE(SUM(length(CAST(raw_post AS BLOB))),0) FROM post_document_external_proposals";
    #[cfg(feature = "postgres")]
    let sql = "SELECT COUNT(*),COALESCE(SUM(octet_length(raw_post)),0)::bigint FROM post_document_external_proposals";
    let (total, total_bytes): (i64, i64) = sqlx::query_as(sql).fetch_one(&mut *conn).await?;
    if count >= 8
        || bytes + raw.len() as i64 > 32 * 1024 * 1024
        || total >= 32
        || total_bytes + raw.len() as i64 > 128 * 1024 * 1024
    {
        return Err(DocumentError::Limit);
    }
    sqlx::query(sq("INSERT INTO post_document_external_proposals(post_id,source_hash,raw_post,space,category,slug,observed_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(post_id,source_hash) DO NOTHING")).bind(post).bind(source_hash).bind(raw).bind(&location.space).bind(&location.category).bind(&location.slug).bind(chrono::Utc::now().timestamp()).execute(&mut *conn).await?;
    Ok(())
}
fn valid_hash(value: &str) -> Result<(), DocumentError> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(DocumentError::Invalid("Invalid source hash".into()));
    }
    Ok(())
}
pub async fn list_external_proposals(
    pool: &Pool,
    actor: &DocumentReader,
    post: &str,
) -> Result<Vec<ExternalProposalSummary>, DocumentError> {
    valid_id(post)?;
    let mut tx = pool.begin().await?;
    let h = load_head(&mut tx, post, false).await?;
    authorize(&mut tx, actor.user_id, &h.location(), Some(h.owner_id)).await?;
    let rows:Vec<(String,String,String,String,i64)>=sqlx::query_as(sq("SELECT source_hash,space,category,slug,observed_at FROM post_document_external_proposals WHERE post_id=$1 ORDER BY observed_at,source_hash LIMIT 8")).bind(post).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(rows
        .into_iter()
        .map(
            |(source_hash, space, category, slug, observed_at)| ExternalProposalSummary {
                source_hash,
                location: PostLocation {
                    space,
                    category,
                    slug,
                },
                observed_at,
            },
        )
        .collect())
}
async fn read_in(
    tx: &mut storage::Tx,
    post: &str,
    source_hash: &str,
) -> Result<ExternalProposal, DocumentError> {
    valid_hash(source_hash)?;
    let row:Option<(String,String,String,String,i64)>=sqlx::query_as(sq("SELECT raw_post,space,category,slug,observed_at FROM post_document_external_proposals WHERE post_id=$1 AND source_hash=$2")).bind(post).bind(source_hash).fetch_optional(&mut **tx).await?;
    let (raw_post, space, category, slug, observed_at) = row.ok_or(DocumentError::Missing)?;
    if hash(raw_post.as_bytes()) != source_hash {
        return Err(DocumentError::Storage(anyhow::anyhow!(
            "External source hash mismatch"
        )));
    }
    Ok(ExternalProposal {
        source_hash: source_hash.into(),
        location: PostLocation {
            space,
            category,
            slug,
        },
        observed_at,
        raw_post,
    })
}
pub async fn get_external_proposal(
    pool: &Pool,
    actor: &DocumentReader,
    post: &str,
    source_hash: &str,
) -> Result<ExternalProposal, DocumentError> {
    valid_id(post)?;
    let mut tx = pool.begin().await?;
    let h = load_head(&mut tx, post, false).await?;
    authorize(&mut tx, actor.user_id, &h.location(), Some(h.owner_id)).await?;
    let proposal = read_in(&mut tx, post, source_hash).await?;
    tx.commit().await?;
    Ok(proposal)
}
/// Accept external bytes as a new private revision; imported IDs confer no live proof.
pub async fn accept_external_proposal(
    pool: &Pool,
    actor: GrantActor<'_>,
    post: &str,
    source_hash: &str,
    expected: &str,
) -> Result<PostDocumentState, DocumentError> {
    valid_id(post)?;
    let expected = revision(expected)?;
    let mut tx = begin_write(pool).await?;
    let actor = WriteActor::hold(&mut tx, actor).await?;
    let mut h = load_head(&mut tx, post, true).await?;
    authorize(&mut tx, actor.user_id(), &h.location(), Some(h.owner_id)).await?;
    if h.draft_revision != expected {
        return Err(DocumentError::Conflict);
    }
    let proposal = read_in(&mut tx, post, source_hash).await?;
    let source = SourceEnvelope::parse(proposal.raw_post)?;
    let mut draft = source.draft();
    for binding in &mut draft.table_sources {
        binding.resolution = sakka_content::content::table_sources::BindingResolution::Unresolved;
    }
    let next = source.apply(&draft)?;
    let current = envelope_at(&mut tx, post, expected).await?;
    if current.raw() != next.raw() {
        mutations::advance(&mut tx, &mut h, expected, &next, &actor).await?;
    }
    let result = state_at(&mut tx, &h, h.draft_revision).await?;
    tx.commit().await?;
    Ok(result)
}

/// Record a verified filesystem rename without changing the durable authoring location.
/// This reserves a route and stores a proposal for whichever post `from` names, with
/// no credential or grant check, so only the file watcher may call it.
pub async fn observe_external_rename(
    pool: &Pool,
    _work: BackgroundWork,
    from: &PostLocation,
    to: &PostLocation,
    raw: &str,
) -> Result<(), DocumentError> {
    from.validate()?;
    to.validate()?;
    let mut tx = begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let Some(post) =
        crate::posts::managed_at_in(&mut tx, &from.space, &from.category, &from.slug).await?
    else {
        tx.commit().await?;
        return Ok(());
    };
    let n: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM post_document_external_aliases WHERE post_id=$1",
    ))
    .bind(&post)
    .fetch_one(&mut **tx)
    .await?;
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_external_aliases")
        .fetch_one(&mut **tx)
        .await?;
    let exists:i64=sqlx::query_scalar(sq("SELECT COUNT(*) FROM post_document_external_aliases WHERE post_id=$1 AND space=$2 AND category=$3 AND slug=$4")).bind(&post).bind(&to.space).bind(&to.category).bind(&to.slug).fetch_one(&mut **tx).await?;
    if exists == 0 && (n >= 8 || total >= 32) {
        return Err(DocumentError::Limit);
    }
    crate::publications::posts::reserve_route(&mut tx, &post, to).await?;
    observe_source_in(&mut tx, &post, to, raw, true).await?;
    sqlx::query(sq("INSERT INTO post_document_external_aliases(space,category,slug,post_id,source_hash) VALUES($1,$2,$3,$4,$5) ON CONFLICT(space,category,slug) DO NOTHING")).bind(&to.space).bind(&to.category).bind(&to.slug).bind(&post).bind(hash(raw.as_bytes())).execute(&mut **tx).await?;
    tx.commit().await?;
    Ok(())
}
