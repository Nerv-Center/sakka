//! Capture exact, bounded snapshots. Media storage reads retain a filename
//! claim, while the grant and durable view share the content transaction lock.
use crate::api::{ApiError, investigations::model::InvestigationPostContent};
use crate::serve::AppState;
use sakka_db::content_references::Connection;
use sakka_db::investigations::{ContentReference, revision_in};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::sync::Arc;
use tokio::sync::OwnedSemaphorePermit;

const MAX_POST_BYTES: usize = 2 * 1024 * 1024;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Identity {
    subject_revision: i64,
    space_revision: i64,
    pub digest: String,
    pub media_revision: Option<String>,
    pub backend: Option<String>,
    pub content_type: Option<String>,
    pub size: Option<i64>,
}

pub(super) struct PostSnapshot {
    pub identity: Identity,
    pub owner_key: Option<String>,
    pub prefix: String,
    pub post: InvestigationPostContent,
    pub permit: OwnedSemaphorePermit,
}

pub(super) struct MediaSnapshot {
    pub identity: Identity,
    pub owner_key: Option<String>,
    pub row: sakka_db::media::MediaRow,
}

pub(super) fn missing() -> ApiError {
    ApiError::not_found("Private content not found")
}

async fn space_info(
    conn: &mut Connection,
    space: &str,
) -> Result<(String, String, String), ApiError> {
    let row: Option<(String, String)> = sqlx::query_as(sakka_db::sq(
        "SELECT visibility,space_type FROM spaces WHERE slug=$1",
    ))
    .bind(space)
    .fetch_optional(&mut *conn)
    .await?;
    let (visibility, kind) = row.ok_or_else(missing)?;
    let owner = sakka_db::content_references::at_address(&mut *conn, "space", "", "", space)
        .await?
        .ok_or_else(missing)?;
    Ok((visibility, kind, owner.key))
}

pub(super) fn admit(state: &AppState) -> Result<OwnedSemaphorePermit, ApiError> {
    state
        .investigation_semaphore
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError::service_unavailable("Content delivery is busy. Try again."))
}

pub(super) async fn post_snapshot(
    state: &Arc<AppState>,
    conn: &mut Connection,
    reference: &ContentReference,
    permit: OwnedSemaphorePermit,
) -> Result<PostSnapshot, ApiError> {
    let ContentReference::Post {
        space,
        category,
        slug,
    } = reference
    else {
        return Err(missing());
    };
    let (space_visibility, kind, owner) = space_info(conn, space).await?;
    let row: Option<(String, bool, Option<String>)> = sqlx::query_as(sakka_db::sq(
        "SELECT visibility,draft,publish_at FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_optional(&mut *conn)
    .await?;
    let (visibility, draft, publish_at) = row.ok_or_else(missing)?;
    let path = state
        .project_dir
        .join("content")
        .join(space)
        .join(category)
        .join(format!("{slug}.typ"));
    let (digest, fm, body, permit) = tokio::task::spawn_blocking(move || {
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .map_err(|_| missing())?
            .take((MAX_POST_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(ApiError::internal)?;
        if bytes.len() > MAX_POST_BYTES {
            return Err(ApiError::payload_too_large("Post source exceeds 2 MB"));
        }
        let digest = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let raw = String::from_utf8(bytes).map_err(ApiError::internal)?;
        let (fm, body) = sakka_content::content::frontmatter::parse_frontmatter(&raw)
            .map_err(ApiError::internal)?;
        Ok::<_, ApiError>((digest, fm, body, permit))
    })
    .await
    .map_err(ApiError::internal)??;
    let private = !matches!(space_visibility.as_str(), "public" | "unlisted")
        || !matches!(visibility.as_str(), "public" | "unlisted")
        || draft
        || crate::api::posts::is_future_publish_at(publish_at.as_deref())
        || fm.draft
        || !fm.visibility.is_readable_without_grant()
        || sakka_content::content::graph::is_future_publish_at(&fm);
    if !private {
        return Err(missing());
    }
    let identity = Identity {
        subject_revision: revision_in(conn, &reference.subject_key()).await?,
        space_revision: revision_in(conn, &format!("space:{space}")).await?,
        digest,
        media_revision: None,
        backend: None,
        content_type: None,
        size: None,
    };
    Ok(PostSnapshot {
        identity,
        owner_key: Some(owner),
        prefix: sakka_content::content::graph::type_prefix(&kind).to_owned(),
        post: InvestigationPostContent {
            title: fm.title,
            date: fm.date,
            body,
            reference: reference.clone(),
        },
        permit,
    })
}

pub(super) async fn media_snapshot(
    conn: &mut Connection,
    reference: &ContentReference,
) -> Result<MediaSnapshot, ApiError> {
    let ContentReference::Media { filename } = reference else {
        return Err(missing());
    };
    let row: sakka_db::media::MediaRow =
        sqlx::query_as(sakka_db::sq("SELECT * FROM media WHERE filename=$1"))
            .bind(filename)
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(missing)?;
    let mut private = row.is_private;
    let (space_revision, owner_key) = if let Some(space) = reference.space() {
        let (visibility, _, key) = space_info(conn, space).await?;
        private |= !matches!(visibility.as_str(), "public" | "unlisted");
        (
            revision_in(conn, &format!("space:{space}")).await?,
            Some(key),
        )
    } else {
        (0, None)
    };
    if !private {
        return Err(missing());
    }
    if row.size < 0 || row.size > crate::api::media::MAX_FILE_SIZE as i64 {
        return Err(ApiError::payload_too_large("Original file exceeds 50 MB"));
    }
    let version: String = sqlx::query_scalar(sakka_db::sq(
        "SELECT version FROM media_versions WHERE filename=$1",
    ))
    .bind(filename)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(missing)?;
    Ok(MediaSnapshot {
        identity: Identity {
            subject_revision: revision_in(conn, &reference.subject_key()).await?,
            space_revision,
            digest: row.sha256.clone(),
            media_revision: Some(version),
            backend: Some(row.backend.clone()),
            content_type: Some(row.content_type.clone()),
            size: Some(row.size),
        },
        owner_key,
        row,
    })
}

/// Holds a read's admission until the last response-byte clone is dropped.
pub(super) struct AdmittedBytes {
    pub bytes: Vec<u8>,
    #[expect(
        dead_code,
        reason = "Released through Drop only after response bytes are released"
    )]
    pub permit: OwnedSemaphorePermit,
}
impl AsRef<[u8]> for AdmittedBytes {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

pub(super) async fn hash_media(
    bytes: Vec<u8>,
    permit: OwnedSemaphorePermit,
) -> Result<(Vec<u8>, String, OwnedSemaphorePermit), ApiError> {
    tokio::task::spawn_blocking(move || {
        let digest = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        (bytes, digest, permit)
    })
    .await
    .map_err(ApiError::internal)
}
