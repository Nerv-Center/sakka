//! Append-only published text and attribution within the caller's transaction.
//! Recording advances the live pointer; draft-slot retention never deletes versions.
use crate::post_documents::storage::hash;
use crate::post_documents::{DocumentError, publish_hash};
use crate::{Db, sq};
use sakka_content::content::source_envelope::SourceEnvelope;

type Tx<'a> = sqlx::Transaction<'a, Db>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VersionOrigin {
    Editor,
    File,
    Unpublish,
    Legacy,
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
