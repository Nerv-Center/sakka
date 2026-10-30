//! Section-page snapshots. Compare-and-swap revisions prevent stale drafts
//! overwriting edits; public builds consume published snapshots in one batch.

use crate::{Db, Pool};
use anyhow::Result;
use sakka_content::page_document::{PageDraft, PageEditorState};

pub mod context;

#[derive(sqlx::FromRow)]
struct DraftRow {
    slug: String,
    draft_json: String,
    revision: i64,
    published_revision: Option<i64>,
}

pub async fn get(pool: &Pool, slug: &str) -> Result<Option<PageEditorState>> {
    let row = sqlx::query_as::<_, DraftRow>(crate::sq(
        "SELECT p.slug, d.draft_json, d.revision, d.published_revision FROM page_drafts d JOIN pages p ON p.id = d.page_id WHERE p.slug = $1 AND p.mode = 'sections'"))
        .bind(slug).fetch_optional(pool).await?;
    let mut state = row
        .map(|r| -> Result<_> {
            Ok(PageEditorState {
                slug: r.slug,
                draft: serde_json::from_str(&r.draft_json)?,
                revision: r.revision,
                published_revision: r.published_revision,
                publication: None,
            })
        })
        .transpose()?;
    if let Some(state) = &mut state {
        state.publication = crate::publications::latest_page(pool, slug)
            .await?
            .map(|op| op.response())
            .transpose()?;
    }
    Ok(state)
}

/// Create the page and its initial unpublished draft atomically.
pub async fn create(pool: &Pool, slug: &str, draft: &PageDraft, template: &str) -> Result<i64> {
    let mut tx = crate::begin_write(pool).await?;
    let id = create_in(&mut tx, slug, draft, template).await?;
    tx.commit().await?;
    Ok(id)
}

/// Insert both page and draft rows inside a caller-owned write transaction.
pub(crate) async fn create_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    slug: &str,
    draft: &PageDraft,
    template: &str,
) -> Result<i64> {
    let json = serde_json::to_string(draft)?;
    let now = chrono::Utc::now().timestamp();
    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO pages (slug,title,mode,body,layout,in_nav,nav_order,template,created_at,updated_at) VALUES ($1,$2,'sections','{}','default',$3,$4,$5,$6,$7) RETURNING id"))
        .bind(slug).bind(&draft.title).bind(draft.in_nav).bind(draft.nav_order).bind(template).bind(now).bind(now)
        .fetch_one(&mut **tx).await?;
    sqlx::query(crate::sq(
        "INSERT INTO page_drafts (page_id,draft_json) VALUES ($1,$2)",
    ))
    .bind(id)
    .bind(json)
    .execute(&mut **tx)
    .await?;
    Ok(id)
}

/// Save only the draft. Does not enqueue a build or mutate the public snapshot.
pub async fn save(pool: &Pool, slug: &str, draft: &PageDraft, expected: i64) -> Result<bool> {
    Ok(save_state(pool, slug, draft, expected).await?.is_some())
}

/// Return this write's submitted draft and atomically captured counters. A later
/// writer cannot change the save response into a different tab's draft.
pub async fn save_state(
    pool: &Pool,
    slug: &str,
    draft: &PageDraft,
    expected: i64,
) -> Result<Option<PageEditorState>> {
    let mut tx = pool.begin().await?;
    let saved = save_state_in(&mut tx, slug, draft, expected).await?;
    tx.commit().await?;
    Ok(saved)
}

/// Save draft and admin-list metadata in a caller-owned transaction.
pub(crate) async fn save_state_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    slug: &str,
    draft: &PageDraft,
    expected: i64,
) -> Result<Option<PageEditorState>> {
    let json = serde_json::to_string(draft)?;
    let row: Option<(i64,Option<i64>)> = sqlx::query_as(crate::sq(
        "UPDATE page_drafts SET draft_json=$1, revision=revision+1 WHERE revision=$2 AND page_id=(SELECT id FROM pages WHERE slug=$3 AND mode='sections') RETURNING revision,published_revision"))
        .bind(json).bind(expected).bind(slug).fetch_optional(&mut **tx).await?;
    if row.is_some() {
        // The admin list shows the draft; public builds replace these fields
        // with the published snapshot in list_full.
        sqlx::query(crate::sq("UPDATE pages SET title=$1,in_nav=$2,nav_order=$3,updated_at=$4 WHERE slug=$5 AND mode='sections'"))
            .bind(&draft.title).bind(draft.in_nav).bind(draft.nav_order)
            .bind(chrono::Utc::now().timestamp()).bind(slug).execute(&mut **tx).await?;
    }
    Ok(row.map(|(revision, published_revision)| PageEditorState {
        slug: slug.into(),
        draft: draft.clone(),
        revision,
        published_revision,
        publication: None,
    }))
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PublishedSnapshot {
    pub published_json: Option<String>,
    pub published_revision: Option<i64>,
}

/// Promote exactly the requested draft revision, returning a rollback snapshot.
/// The caller serializes promotions until its atomic build succeeds or rolls back.
pub async fn promote(pool: &Pool, slug: &str, expected: i64) -> Result<Option<PublishedSnapshot>> {
    let mut tx = pool.begin().await?;
    let previous = sqlx::query_as::<_, PublishedSnapshot>(crate::sq(
        "SELECT published_json,published_revision FROM page_drafts WHERE revision=$1 AND page_id=(SELECT id FROM pages WHERE slug=$2 AND mode='sections')"))
        .bind(expected).bind(slug).fetch_optional(&mut *tx).await?;
    let Some(previous) = previous else {
        return Ok(None);
    };
    let result = sqlx::query(crate::sq(
        "UPDATE page_drafts SET published_json=draft_json, published_revision=revision WHERE revision=$1 AND page_id=(SELECT id FROM pages WHERE slug=$2 AND mode='sections')"))
        .bind(expected).bind(slug).execute(&mut *tx).await?;
    if result.rows_affected() != 1 {
        return Ok(None);
    }
    tx.commit().await?;
    Ok(Some(previous))
}

/// A failed build restores only its own promotion, preserving subsequent edits.
pub async fn restore_published(
    pool: &Pool,
    slug: &str,
    promoted: i64,
    previous: &PublishedSnapshot,
) -> Result<bool> {
    let result = sqlx::query(crate::sq(
        "UPDATE page_drafts SET published_json=$1,published_revision=$2 WHERE published_revision=$3 AND page_id=(SELECT id FROM pages WHERE slug=$4)"))
        .bind(&previous.published_json).bind(previous.published_revision).bind(promoted).bind(slug)
        .execute(pool).await?;
    Ok(result.rows_affected() == 1)
}

#[derive(Debug, Clone)]
pub struct PublishedPage {
    pub slug: String,
    pub draft: PageDraft,
    pub revision: i64,
}

pub async fn list_published(pool: &Pool) -> Result<Vec<PublishedPage>> {
    let rows: Vec<(String,String,i64)> = sqlx::query_as(crate::sq(
        "SELECT p.slug,d.published_json,d.published_revision FROM page_drafts d JOIN pages p ON p.id=d.page_id WHERE p.mode='sections' AND d.published_json IS NOT NULL ORDER BY p.slug"))
        .fetch_all(pool).await?;
    rows.into_iter()
        .map(|(slug, json, revision)| {
            Ok(PublishedPage {
                slug,
                draft: serde_json::from_str(&json)?,
                revision,
            })
        })
        .collect()
}

#[cfg(all(test, feature = "sqlite"))]
mod tests;
