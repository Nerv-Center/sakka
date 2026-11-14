//! Media reference lookups and authorized draft rewrites preserve older revisions.
//! Live source lookup does not check access or write files; callers own those steps.

use crate::grant_authority::{GrantActor, GrantError, WriteActor, space_grant};
use crate::post_documents::draft_actions::replace_draft_in;
use crate::post_documents::storage::{Tx, check_grant, envelope_at, lock_writable_head};
use crate::post_documents::{DocumentError, DocumentReader, HeadScope, PostLocation};
use crate::{Pool, Transaction, begin_write, sq};
use sakka_content::content::source_envelope::SourceEnvelope;
use std::collections::{HashMap, HashSet};

const SELECT: &str = "SELECT h.post_id,h.space,h.category,h.slug,h.owner_id,r.raw_post \
    FROM post_document_heads h JOIN post_document_revisions r \
    ON r.post_id=h.post_id AND r.revision=h.draft_revision WHERE h.deleted_at IS NULL";

async fn openable(
    tx: &mut Tx<'_>,
    reader: &DocumentReader,
    rows: Vec<(String, PostLocation, Option<i64>, String)>,
) -> Result<Vec<(PostLocation, String)>, DocumentError> {
    let mut grants = HashMap::new();
    let mut result = Vec::new();
    for (_, location, owner, text) in rows {
        let space = &location.space;
        if !grants.contains_key(space) {
            let grant = match space_grant(tx, reader.user_id, space).await {
                Ok(grant) => Some(grant),
                Err(GrantError::Hidden | GrantError::Denied) => None,
                Err(error) => return Err(error.into()),
            };
            grants.insert(space.clone(), grant);
        }
        if let Some(Some(grant)) = grants.get(space) {
            if check_grant(grant, reader.user_id, Some(owner)).is_ok() {
                result.push((location, text));
            }
        }
    }
    Ok(result)
}

/// Find active drafts naming this exact filename under current editor access.
pub async fn drafts_using(
    pool: &Pool,
    reader: &DocumentReader,
    filename: &str,
) -> Result<Vec<PostLocation>, DocumentError> {
    let mut tx = pool.begin().await?;
    let rows = drafts_naming(&mut tx, filename).await?;
    let result = openable(&mut tx, reader, rows).await?;
    tx.commit().await?;
    Ok(result.into_iter().map(|(location, _)| location).collect())
}

async fn drafts_naming(
    tx: &mut Tx<'_>,
    filename: &str,
) -> Result<Vec<(String, PostLocation, Option<i64>, String)>, DocumentError> {
    let escaped = filename
        .replace('!', "!!")
        .replace('%', "!%")
        .replace('_', "!_");
    let pattern = format!("%\"{escaped}\"%");
    let needle = format!("\"{filename}\"");
    let sql =
        format!("{SELECT} AND r.raw_post LIKE $1 ESCAPE '!' ORDER BY h.space,h.category,h.slug");
    let rows: Vec<(String, String, String, String, Option<i64>, String)> = sqlx::query_as(sq(&sql))
        .bind(pattern)
        .fetch_all(&mut **tx)
        .await?;
    Ok(rows
        .into_iter()
        .filter(|row| row.5.contains(&needle))
        .map(|(post_id, space, category, slug, owner, text)| {
            (
                post_id,
                PostLocation {
                    space,
                    category,
                    slug,
                },
                owner,
                text,
            )
        })
        .collect())
}

/// Read active draft texts the reader may open, optionally at one exact address.
pub async fn draft_texts(
    pool: &Pool,
    reader: &DocumentReader,
    location: Option<&PostLocation>,
) -> Result<Vec<(PostLocation, String)>, DocumentError> {
    let mut tx = pool.begin().await?;
    let rows: Vec<(String, String, String, String, Option<i64>, String)> = match location {
        Some(location) => {
            let sql = format!(
                "{SELECT} AND h.space=$1 AND h.category=$2 AND h.slug=$3 ORDER BY h.space,h.category,h.slug"
            );
            sqlx::query_as(sq(&sql))
                .bind(&location.space)
                .bind(&location.category)
                .bind(&location.slug)
                .fetch_all(&mut *tx)
                .await?
        }
        None => {
            let sql = format!("{SELECT} ORDER BY h.space,h.category,h.slug");
            sqlx::query_as(sq(&sql)).fetch_all(&mut *tx).await?
        }
    };
    let rows = rows
        .into_iter()
        .map(|(post_id, space, category, slug, owner, text)| {
            (
                post_id,
                PostLocation {
                    space,
                    category,
                    slug,
                },
                owner,
                text,
            )
        })
        .collect();
    let result = openable(&mut tx, reader, rows).await?;
    tx.commit().await?;
    Ok(result)
}

/// Find each active, present live source naming a quoted filename, without access checks.
pub async fn live_sources_naming_in(
    tx: &mut Transaction<'_>,
    names: &[String],
) -> Result<Vec<(PostLocation, String)>, DocumentError> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for name in names {
        let escaped = name
            .replace('!', "!!")
            .replace('%', "!%")
            .replace('_', "!_");
        let pattern = format!("%\"{escaped}\"%");
        let needle = format!("\"{name}\"");
        let rows: Vec<(String, String, String, String, String)> = sqlx::query_as(sq(
            "SELECT h.post_id,s.space,s.category,s.slug,v.raw_post FROM post_document_heads h \
             JOIN post_published_sources s ON s.post_id=h.post_id \
             JOIN post_document_versions v ON v.post_id=h.post_id AND v.version=h.live_version \
             WHERE h.deleted_at IS NULL AND h.live_version IS NOT NULL AND h.file_removed=FALSE \
             AND v.raw_post LIKE $1 ESCAPE '!' ORDER BY s.space,s.category,s.slug",
        ))
        .bind(pattern)
        .fetch_all(&mut **tx)
        .await?;
        for (post_id, space, category, slug, raw) in rows {
            if raw.contains(&needle) && seen.insert(post_id) {
                result.push((
                    PostLocation {
                        space,
                        category,
                        slug,
                    },
                    raw,
                ));
            }
        }
    }
    result.sort_by(|(a, _), (b, _)| {
        (&a.space, &a.category, &a.slug).cmp(&(&b.space, &b.category, &b.slug))
    });
    Ok(result)
}

/// Successful draft rewrites and post-specific failures that did not stop the batch.
pub struct DraftMediaRewrite {
    pub rewritten: Vec<PostLocation>,
    pub failed: Vec<(PostLocation, DocumentError)>,
}

/// Save renamed media references as new, non-kept slots under current write authority.
pub async fn rewrite_draft_media(
    pool: &Pool,
    actor: GrantActor<'_>,
    renames: &[(String, String)],
) -> Result<DraftMediaRewrite, DocumentError> {
    let mut tx = pool.begin().await?;
    let mut names = HashSet::new();
    let mut posts = HashSet::new();
    let mut candidates = Vec::new();
    for (from, _) in renames {
        if names.insert(from) {
            for entry in drafts_naming(&mut tx, from).await? {
                if posts.insert(entry.0.clone()) {
                    candidates.push(entry);
                }
            }
        }
    }
    tx.commit().await?;
    let mut result = DraftMediaRewrite {
        rewritten: Vec::new(),
        failed: Vec::new(),
    };
    for (post_id, location, _, _) in candidates {
        let rewrite: Result<Option<PostLocation>, DocumentError> = async {
            let mut tx = begin_write(pool).await?;
            crate::sidebars::lock_queue(&mut tx).await?;
            let actor = WriteActor::hold(&mut tx, actor).await?;
            let mut head = lock_writable_head(&mut tx, &actor, &post_id, HeadScope::Active).await?;
            let current = envelope_at(&mut tx, &head.post_id, head.draft_revision).await?;
            let mut updated = current.raw().to_owned();
            for (from, to) in renames.iter().filter(|(from, to)| from != to) {
                updated = updated.replace(&format!("\"{from}\""), &format!("\"{to}\""));
            }
            if updated == current.raw() {
                drop(tx);
                return Ok(None);
            }
            let envelope = SourceEnvelope::parse(updated)?;
            let expected = head.draft_revision;
            let now = chrono::Utc::now().timestamp();
            replace_draft_in(&mut tx, &actor, &mut head, expected, &envelope, now, false).await?;
            tx.commit().await?;
            Ok(Some(head.location()))
        }
        .await;
        match rewrite {
            Ok(Some(location)) => result.rewritten.push(location),
            Ok(None) | Err(DocumentError::Denied | DocumentError::Missing) => {}
            Err(error)
                if matches!(error, DocumentError::CredentialRevoked)
                    || error.is_database_failure() =>
            {
                return Err(error);
            }
            Err(error) => result.failed.push((location, error)),
        }
    }
    Ok(result)
}
