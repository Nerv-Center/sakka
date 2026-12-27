//! Authorized media renames rewrite current drafts as automatic saves and scheduled
//! revisions as kept saves. Schedules never move to automatic saves.
//! Live source lookup does not check access or write files; callers own those steps.

use crate::grant_authority::{GrantActor, GrantError, WriteActor, unlocked_space_grant};
use crate::post_documents::draft_actions::replace_draft_in;
use crate::post_documents::slots::{add_server_slot_in, follow_schedule_in, waiting_schedule_in};
use crate::post_documents::storage::{
    Tx, allocate_revision_in, check_grant, envelope_at, insert_revision_at, lock_writable_head,
};
use crate::post_documents::{DocumentError, DocumentReader, HeadScope, PostLocation};
use crate::{Pool, Transaction, begin_write, sq};
use sakka_content::content::source_envelope::SourceEnvelope;
use std::collections::{HashMap, HashSet};

mod being_published;
pub use being_published::names_being_published;
pub(crate) use being_published::refuse_during_rename_in;

const SELECT: &str = "SELECT h.post_id,h.space,h.category,h.slug,h.owner_id,r.raw_post \
    FROM post_document_heads h JOIN post_document_revisions r \
    ON r.post_id=h.post_id AND r.revision=h.draft_revision WHERE h.deleted_at IS NULL";

const SCHEDULED_SELECT: &str = "SELECT h.post_id,h.space,h.category,h.slug,h.owner_id,r.raw_post FROM post_document_heads h JOIN post_document_schedules sc ON sc.post_id=h.post_id AND sc.state='waiting' JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=sc.saved_revision WHERE h.deleted_at IS NULL";

fn quoted_like(name: &str) -> (String, String) {
    let escaped = name
        .replace('!', "!!")
        .replace('%', "!%")
        .replace('_', "!_");
    (format!("%\"{escaped}\"%"), format!("\"{name}\""))
}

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
            let grant = match unlocked_space_grant(tx, reader.user_id, space).await {
                Ok(grant) => Some(grant),
                Err(GrantError::Hidden | GrantError::Denied) => None,
                Err(error) => return Err(error.into()),
            };
            grants.insert(space.clone(), grant);
        }
        if let Some(Some(grant)) = grants.get(space)
            && check_grant(grant, reader.user_id, Some(owner)).is_ok()
        {
            result.push((location, text));
        }
    }
    Ok(result)
}

/// Find active drafts and waiting scheduled revisions naming this exact
/// filename under current editor access, one location per post.
pub async fn drafts_using(
    pool: &Pool,
    reader: &DocumentReader,
    filename: &str,
) -> Result<Vec<PostLocation>, DocumentError> {
    let mut tx = pool.begin().await?;
    let names = [filename.to_string()];
    let rows = drafts_and_schedules_naming(&mut tx, &names).await?;
    let result = openable(&mut tx, reader, rows).await?;
    tx.commit().await?;
    Ok(result.into_iter().map(|(location, _)| location).collect())
}

async fn drafts_naming(
    tx: &mut Tx<'_>,
    names: &[String],
) -> Result<Vec<(String, PostLocation, Option<i64>, String)>, DocumentError> {
    texts_naming(tx, SELECT, names).await
}

/// Drafts naming any of `names`, then waiting scheduled revisions that do,
/// keeping the first row per post.
async fn drafts_and_schedules_naming(
    tx: &mut Tx<'_>,
    names: &[String],
) -> Result<Vec<(String, PostLocation, Option<i64>, String)>, DocumentError> {
    let mut rows = drafts_naming(tx, names).await?;
    rows.extend(texts_naming(tx, SCHEDULED_SELECT, names).await?);
    let mut seen = HashSet::new();
    rows.retain(|(post_id, _, _, _)| seen.insert(post_id.clone()));
    Ok(rows)
}

async fn texts_naming(
    tx: &mut Tx<'_>,
    select: &str,
    names: &[String],
) -> Result<Vec<(String, PostLocation, Option<i64>, String)>, DocumentError> {
    let mut distinct = HashSet::new();
    let quoted: Vec<_> = names
        .iter()
        .filter(|name| distinct.insert(name.as_str()))
        .map(|name| quoted_like(name))
        .collect();
    if quoted.is_empty() {
        return Ok(Vec::new());
    }
    let predicates = (1..=quoted.len())
        .map(|i| format!("r.raw_post LIKE ${i} ESCAPE '!'"))
        .collect::<Vec<_>>()
        .join(" OR ");
    let sql = format!("{select} AND ({predicates}) ORDER BY h.space,h.category,h.slug");
    let mut query = sqlx::query_as(sq(&sql));
    for (pattern, _) in &quoted {
        query = query.bind(pattern);
    }
    let rows: Vec<(String, String, String, String, Option<i64>, String)> =
        query.fetch_all(&mut **tx).await?;
    Ok(rows
        .into_iter()
        .filter(|row| quoted.iter().any(|(_, needle)| row.5.contains(needle)))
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

/// Read active draft texts and waiting scheduled revisions the reader may
/// open, optionally at one exact address. A post has two entries when its
/// schedule points at a revision other than its draft.
pub async fn draft_texts(
    pool: &Pool,
    reader: &DocumentReader,
    location: Option<&PostLocation>,
) -> Result<Vec<(PostLocation, String)>, DocumentError> {
    let mut tx = pool.begin().await?;
    let mut rows: Vec<(String, String, String, String, Option<i64>, String)> = Vec::new();
    let other_scheduled = format!("{SCHEDULED_SELECT} AND sc.saved_revision<>h.draft_revision");
    for select in [SELECT, other_scheduled.as_str()] {
        let part: Vec<_> = match location {
            Some(location) => {
                let sql = format!(
                    "{select} AND h.space=$1 AND h.category=$2 AND h.slug=$3 ORDER BY h.space,h.category,h.slug"
                );
                sqlx::query_as(sq(&sql))
                    .bind(&location.space)
                    .bind(&location.category)
                    .bind(&location.slug)
                    .fetch_all(&mut *tx)
                    .await?
            }
            None => {
                let sql = format!("{select} ORDER BY h.space,h.category,h.slug");
                sqlx::query_as(sq(&sql)).fetch_all(&mut *tx).await?
            }
        };
        rows.extend(part);
    }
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
    let mut distinct = HashSet::new();
    let quoted: Vec<_> = names
        .iter()
        .filter(|name| distinct.insert(name.as_str()))
        .map(|name| quoted_like(name))
        .collect();
    if quoted.is_empty() {
        return Ok(Vec::new());
    }
    let predicates = (1..=quoted.len())
        .map(|i| format!("v.raw_post LIKE ${i} ESCAPE '!'"))
        .collect::<Vec<_>>()
        .join(" OR ");
    let sql = format!(
        "SELECT h.post_id,s.space,s.category,s.slug,v.raw_post FROM post_document_heads h \
         JOIN post_published_sources s ON s.post_id=h.post_id \
         JOIN post_document_versions v ON v.post_id=h.post_id AND v.version=h.live_version \
         WHERE h.deleted_at IS NULL AND h.live_version IS NOT NULL AND h.file_removed=FALSE \
         AND ({predicates}) ORDER BY s.space,s.category,s.slug"
    );
    let mut query = sqlx::query_as(sq(&sql));
    for (pattern, _) in &quoted {
        query = query.bind(pattern);
    }
    let rows: Vec<(String, String, String, String, String)> = query.fetch_all(&mut **tx).await?;
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for (post_id, space, category, slug, raw) in rows {
        if quoted.iter().any(|(_, needle)| raw.contains(needle)) && seen.insert(post_id) {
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

/// Rewrite the current draft as an automatic save and the scheduled revision as a kept
/// save under current write authority. Schedules never move to automatic saves.
pub async fn rewrite_draft_media(
    pool: &Pool,
    actor: GrantActor<'_>,
    renames: &[(String, String)],
) -> Result<DraftMediaRewrite, DocumentError> {
    let mut tx = pool.begin().await?;
    let mut distinct = HashSet::new();
    let mut names = Vec::new();
    for (from, _) in renames {
        if distinct.insert(from) {
            names.push(from.clone());
        }
    }
    let candidates = drafts_and_schedules_naming(&mut tx, &names).await?;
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
            let rename = |raw: &str| -> String {
                let mut updated = raw.to_owned();
                for (from, to) in renames.iter().filter(|(from, to)| from != to) {
                    updated = updated.replace(&format!("\"{from}\""), &format!("\"{to}\""));
                }
                updated
            };
            let scheduled = waiting_schedule_in(&mut tx, &head.post_id).await?;
            let expected = head.draft_revision;
            let now = sakka_content::dates::now_seconds();
            let mut changed = false;
            if let Some(schedule) = scheduled.filter(|s| s.saved_revision != expected) {
                let current = envelope_at(&mut tx, &head.post_id, schedule.saved_revision).await?;
                let updated = rename(current.raw());
                if updated != current.raw() {
                    let revision = allocate_revision_in(&mut tx, &head.post_id).await?;
                    insert_revision_at(
                        &mut tx,
                        &head.post_id,
                        &head.location(),
                        revision,
                        &SourceEnvelope::parse(updated)?,
                        actor.user_id(),
                        now,
                    )
                    .await?;
                    add_server_slot_in(
                        &mut tx,
                        &head.post_id,
                        revision,
                        true,
                        Some(actor.user_id()),
                        now,
                    )
                    .await?;
                    follow_schedule_in(&mut tx, &head.post_id, schedule.version, revision).await?;
                    changed = true;
                }
            }
            let current = envelope_at(&mut tx, &head.post_id, expected).await?;
            let updated = rename(current.raw());
            if updated != current.raw() {
                let envelope = SourceEnvelope::parse(updated)?;
                let on_draft = scheduled.filter(|s| s.saved_revision == expected);
                replace_draft_in(
                    &mut tx,
                    &actor,
                    &mut head,
                    expected,
                    &envelope,
                    now,
                    on_draft.is_some(),
                    on_draft.map(|schedule| schedule.version),
                )
                .await?;
                changed = true;
            }
            if !changed {
                drop(tx);
                return Ok(None);
            }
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
