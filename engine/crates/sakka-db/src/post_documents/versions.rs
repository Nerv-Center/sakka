//! Published versions: recording within the caller's transaction, and authorized reads of versions, draft slots and the draft-against-live comparison.
//! Versions are never deleted while the post exists; the reads never write.
use crate::post_documents::storage::{authorize, envelope_at, hash, load_head, valid_id};
use crate::post_documents::{DocumentError, DocumentReader, Person, publish_hash};
use crate::{Db, Pool, sq};
use sakka_content::content::source_envelope::SourceEnvelope;

type Tx<'a> = sqlx::Transaction<'a, Db>;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum VersionOrigin {
    Editor,
    File,
    Unpublish,
    Legacy,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishedVersion {
    pub version: i64,
    pub revision: String,
    pub origin: VersionOrigin,
    pub draft: bool,
    pub published_at: i64,
    pub published_by: Option<Person>,
    pub note: Option<String>,
    pub live: bool,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DraftSlotEntry {
    pub slot: i64,
    pub revision: String,
    pub kept: bool,
    pub saved_at: i64,
    pub saved_by: Option<Person>,
    pub current: bool,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VersionList {
    pub published: Vec<PublishedVersion>,
    pub published_total: i64,
    pub drafts: Vec<DraftSlotEntry>,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VersionSource {
    pub source: String,
    pub previous_source: Option<String>,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LiveComparison {
    pub draft_source: String,
    pub live_source: Option<String>,
    pub base_source: Option<String>,
    pub live_version: Option<i64>,
    pub base_version: Option<i64>,
    pub live_changed: bool,
}

#[derive(sqlx::FromRow)]
struct StoredVersion {
    version: i64,
    revision: i64,
    origin: String,
    draft: bool,
    published_at: i64,
    person_id: Option<i64>,
    person_name: Option<String>,
    note: Option<String>,
}

#[derive(sqlx::FromRow)]
struct StoredSlot {
    slot: i64,
    revision: i64,
    kept: bool,
    saved_at: i64,
    person_id: Option<i64>,
    person_name: Option<String>,
}

pub async fn list_versions(
    pool: &Pool,
    reader: &DocumentReader,
    post: &str,
    before: Option<i64>,
    limit: i64,
) -> Result<VersionList, DocumentError> {
    valid_id(post)?;
    if !(1..=200).contains(&limit) {
        return Err(DocumentError::Invalid("Invalid versions page size".into()));
    }
    if before.is_some_and(|n| n < 1) {
        return Err(DocumentError::Invalid("Invalid version".into()));
    }
    let mut tx = pool.begin().await?;
    let head = load_head(&mut tx, post).await?;
    authorize(
        &mut tx,
        reader.user_id,
        &head.location(),
        Some(head.owner_id),
    )
    .await?;
    let rows: Vec<StoredVersion> = sqlx::query_as(sq("SELECT v.version,v.revision,v.origin,v.draft,v.published_at,u.id AS person_id,COALESCE(u.display_name,u.username) AS person_name,v.note FROM post_document_versions v LEFT JOIN users u ON u.id=v.published_by WHERE v.post_id=$1 AND (v.version<$2 OR $2 IS NULL) ORDER BY v.version DESC LIMIT $3"))
        .bind(post).bind(before).bind(limit).fetch_all(&mut *tx).await?;
    let published = rows
        .into_iter()
        .map(|row| {
            let origin = match row.origin.as_str() {
                "editor" => VersionOrigin::Editor,
                "file" => VersionOrigin::File,
                "unpublish" => VersionOrigin::Unpublish,
                "legacy" => VersionOrigin::Legacy,
                _ => {
                    return Err(DocumentError::Storage(anyhow::anyhow!(
                        "Unknown version origin: {}",
                        row.origin
                    )));
                }
            };
            Ok(PublishedVersion {
                version: row.version,
                revision: row.revision.to_string(),
                origin,
                draft: row.draft,
                published_at: row.published_at,
                published_by: row
                    .person_id
                    .zip(row.person_name)
                    .map(|(id, name)| Person { id, name }),
                note: row.note,
                live: Some(row.version) == head.live_version,
            })
        })
        .collect::<Result<Vec<_>, DocumentError>>()?;
    let published_total = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM post_document_versions WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(&mut *tx)
    .await?;
    let rows: Vec<StoredSlot> = sqlx::query_as(sq("SELECT s.slot,s.revision,s.kept,s.saved_at,u.id AS person_id,COALESCE(u.display_name,u.username) AS person_name FROM post_document_draft_slots s LEFT JOIN users u ON u.id=s.saved_by WHERE s.post_id=$1 ORDER BY s.slot DESC"))
        .bind(post).fetch_all(&mut *tx).await?;
    let current_slot = rows
        .iter()
        .find(|row| row.revision == head.draft_revision)
        .map(|row| row.slot);
    let drafts = rows
        .into_iter()
        .map(|row| DraftSlotEntry {
            slot: row.slot,
            revision: row.revision.to_string(),
            kept: row.kept,
            saved_at: row.saved_at,
            saved_by: row
                .person_id
                .zip(row.person_name)
                .map(|(id, name)| Person { id, name }),
            current: Some(row.slot) == current_slot,
        })
        .collect();
    tx.commit().await?;
    Ok(VersionList {
        published,
        published_total,
        drafts,
    })
}

pub async fn published_source(
    pool: &Pool,
    reader: &DocumentReader,
    post: &str,
    version: i64,
) -> Result<VersionSource, DocumentError> {
    valid_id(post)?;
    if version < 1 {
        return Err(DocumentError::Invalid("Invalid version".into()));
    }
    let mut tx = pool.begin().await?;
    let head = load_head(&mut tx, post).await?;
    authorize(
        &mut tx,
        reader.user_id,
        &head.location(),
        Some(head.owner_id),
    )
    .await?;
    let source = sqlx::query_scalar(sq(
        "SELECT raw_post FROM post_document_versions WHERE post_id=$1 AND version=$2",
    ))
    .bind(post)
    .bind(version)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(DocumentError::Missing)?;
    let previous_source = sqlx::query_scalar(sq("SELECT raw_post FROM post_document_versions WHERE post_id=$1 AND version<$2 ORDER BY version DESC LIMIT 1"))
        .bind(post).bind(version).fetch_optional(&mut *tx).await?;
    tx.commit().await?;
    Ok(VersionSource {
        source,
        previous_source,
    })
}

pub async fn slot_source(
    pool: &Pool,
    reader: &DocumentReader,
    post: &str,
    slot: i64,
) -> Result<VersionSource, DocumentError> {
    valid_id(post)?;
    if slot < 1 {
        return Err(DocumentError::Invalid("Invalid draft slot".into()));
    }
    let mut tx = pool.begin().await?;
    let head = load_head(&mut tx, post).await?;
    authorize(
        &mut tx,
        reader.user_id,
        &head.location(),
        Some(head.owner_id),
    )
    .await?;
    let source = sqlx::query_scalar(sq("SELECT r.raw_post FROM post_document_draft_slots s JOIN post_document_revisions r ON r.post_id=s.post_id AND r.revision=s.revision WHERE s.post_id=$1 AND s.slot=$2"))
        .bind(post).bind(slot).fetch_optional(&mut *tx).await?.ok_or(DocumentError::Missing)?;
    let previous_source = sqlx::query_scalar(sq("SELECT r.raw_post FROM post_document_draft_slots s JOIN post_document_revisions r ON r.post_id=s.post_id AND r.revision=s.revision WHERE s.post_id=$1 AND s.slot<$2 ORDER BY s.slot DESC LIMIT 1"))
        .bind(post).bind(slot).fetch_optional(&mut *tx).await?;
    let previous_source = match previous_source {
        Some(source) => Some(source),
        None => {
            sqlx::query_scalar(sq(
                "SELECT raw_post FROM post_document_versions WHERE post_id=$1 AND version=$2",
            ))
            .bind(post)
            .bind(head.base_version)
            .fetch_optional(&mut *tx)
            .await?
        }
    };
    tx.commit().await?;
    Ok(VersionSource {
        source,
        previous_source,
    })
}

pub async fn live_comparison(
    pool: &Pool,
    reader: &DocumentReader,
    post: &str,
) -> Result<LiveComparison, DocumentError> {
    valid_id(post)?;
    let mut tx = pool.begin().await?;
    let head = load_head(&mut tx, post).await?;
    authorize(
        &mut tx,
        reader.user_id,
        &head.location(),
        Some(head.owner_id),
    )
    .await?;
    let draft_source = envelope_at(&mut tx, post, head.draft_revision)
        .await?
        .raw()
        .to_owned();
    let live_source = sqlx::query_scalar(sq(
        "SELECT raw_post FROM post_document_versions WHERE post_id=$1 AND version=$2",
    ))
    .bind(post)
    .bind(head.live_version)
    .fetch_optional(&mut *tx)
    .await?;
    let base_source = sqlx::query_scalar(sq(
        "SELECT raw_post FROM post_document_versions WHERE post_id=$1 AND version=$2",
    ))
    .bind(post)
    .bind(head.base_version)
    .fetch_optional(&mut *tx)
    .await?;
    let live_changed = crate::post_documents::status::status_for(
        &mut tx,
        &head,
        head.draft_revision,
        None,
        sakka_content::dates::now_seconds(),
    )
    .await?
    .live_changed;
    tx.commit().await?;
    Ok(LiveComparison {
        draft_source,
        live_source,
        base_source,
        live_version: head.live_version,
        base_version: head.base_version,
        live_changed,
    })
}

impl VersionOrigin {
    fn as_str(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::File => "file",
            Self::Unpublish => "unpublish",
            Self::Legacy => "legacy",
        }
    }
}

pub struct NewVersion<'a> {
    pub post: &'a str,
    pub revision: i64,
    pub raw: &'a str,
    pub origin: VersionOrigin,
    pub draft: bool,
    pub note: Option<&'a str>,
    pub by: Option<i64>,
    pub now: i64,
    pub moves_base: bool,
}

pub(crate) async fn record_version_in(
    tx: &mut Tx<'_>,
    version: NewVersion<'_>,
) -> Result<i64, DocumentError> {
    let envelope = SourceEnvelope::parse(version.raw.to_owned())?;
    let published_hash = publish_hash(&envelope)?;
    let newest: Option<i64> = sqlx::query_scalar(sq(
        "SELECT MAX(version) FROM post_document_versions WHERE post_id=$1",
    ))
    .bind(version.post)
    .fetch_one(&mut **tx)
    .await?;
    let next = newest
        .unwrap_or(0)
        .checked_add(1)
        .ok_or(DocumentError::Limit)?;
    sqlx::query(sq("INSERT INTO post_document_versions(post_id,version,revision,raw_post,source_hash,publish_hash,origin,draft,note,published_at,published_by) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)"))
        .bind(version.post).bind(next).bind(version.revision).bind(version.raw)
        .bind(hash(version.raw.as_bytes())).bind(published_hash).bind(version.origin.as_str())
        .bind(version.draft).bind(version.note).bind(version.now).bind(version.by)
        .execute(&mut **tx).await?;
    sqlx::query(sq("UPDATE post_document_heads SET live_version=$1,base_version=CASE WHEN $2 THEN $3 ELSE base_version END,address_follows_title=FALSE WHERE post_id=$4"))
        .bind(next).bind(version.moves_base).bind(next).bind(version.post)
        .execute(&mut **tx).await?;
    Ok(next)
}
