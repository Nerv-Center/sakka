//! Owner-scoped supporting page drafts and published snapshots.
use crate::{
    Db, Pool,
    content_references::{self as references, Connection, ReferenceState},
    sq,
};
use anyhow::{Result, ensure};
use sakka_content::{
    navigation::ContentKey,
    space_page::{
        SpacePageDraft, SpacePageList, SpacePageSnapshot, SpacePageStatus, SpacePageSummary,
    },
};

#[derive(Debug, Clone)]
pub struct StoredSpacePage {
    pub id: i64,
    pub key: ContentKey,
    pub space: String,
    pub draft: SpacePageDraft,
    pub revision: i64,
    pub published_revision: Option<i64>,
    pub published_slug: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    page_key: String,
    space_slug: String,
    draft_json: String,
    revision: i64,
    published_revision: Option<i64>,
    published_slug: Option<String>,
}
impl Row {
    fn decode(self) -> Result<StoredSpacePage> {
        Ok(StoredSpacePage {
            id: self.id,
            key: ContentKey::try_from(self.page_key)?,
            space: self.space_slug,
            draft: serde_json::from_str(&self.draft_json)?,
            revision: self.revision,
            published_revision: self.published_revision,
            published_slug: self.published_slug,
        })
    }
}

pub async fn get(pool: &Pool, space: &str, key: &str) -> Result<Option<StoredSpacePage>> {
    let row:Option<Row>=sqlx::query_as(sq("SELECT id,page_key,space_slug,draft_json,revision,published_revision,published_slug FROM space_pages WHERE space_slug=$1 AND page_key=$2"))
        .bind(space).bind(key).fetch_optional(pool).await?;
    row.map(Row::decode).transpose()
}

pub(crate) async fn require_blog(conn: &mut Connection, space: &str) -> Result<()> {
    let kind: Option<String> =
        sqlx::query_scalar(sq("SELECT space_type FROM spaces WHERE slug=$1"))
            .bind(space)
            .fetch_optional(conn)
            .await?;
    ensure!(
        kind.as_deref() == Some("blog"),
        "Pages and navigation require an existing blog space"
    );
    Ok(())
}

pub async fn create(pool: &Pool, space: &str, draft: &SpacePageDraft) -> Result<StoredSpacePage> {
    draft.validate(space)?;
    let mut tx = references::begin_write(pool).await?;
    let page = create_in(&mut tx, space, draft).await?;
    tx.commit().await?;
    Ok(page)
}

/// Create a Page, its identity, and routes in the caller's authority transaction.
pub(crate) async fn create_in(
    tx: &mut crate::Transaction<'_>,
    space: &str,
    draft: &SpacePageDraft,
) -> Result<StoredSpacePage> {
    draft.validate(space)?;
    let mut draft = draft.clone();
    draft.document.space = None;
    require_blog(&mut **tx, space).await?;
    check_category_route(&mut **tx, space, &draft.slug).await?;
    let owner = references::ensure(&mut **tx, "space", "", "", space).await?;
    let key = references::ensure(&mut **tx, "page", &owner.key, "", &draft.slug)
        .await?
        .key;
    let json = serde_json::to_string(&draft)?;
    let id:i64=sqlx::query_scalar(sq("INSERT INTO space_pages(page_key,space_slug,draft_slug,draft_title,draft_json) VALUES($1,$2,$3,$4,$5) RETURNING id"))
        .bind(&key).bind(space).bind(&draft.slug).bind(&draft.title).bind(json).fetch_one(&mut **tx).await?;
    reserve(&mut **tx, id).await?;
    Ok(StoredSpacePage {
        id,
        key: ContentKey::try_from(key)?,
        space: space.into(),
        draft,
        revision: 1,
        published_revision: None,
        published_slug: None,
    })
}

pub async fn save_state(
    pool: &Pool,
    space: &str,
    key: &str,
    draft: &SpacePageDraft,
    expected: i64,
) -> Result<Option<StoredSpacePage>> {
    draft.validate(space)?;
    let mut tx = references::begin_write(pool).await?;
    let saved = save_state_in(&mut tx, space, key, draft, expected).await?;
    if saved.is_some() {
        tx.commit().await?;
    }
    Ok(saved)
}

/// Save a Page and its routes in the caller's authority transaction.
pub(crate) async fn save_state_in(
    tx: &mut crate::Transaction<'_>,
    space: &str,
    key: &str,
    draft: &SpacePageDraft,
    expected: i64,
) -> Result<Option<StoredSpacePage>> {
    draft.validate(space)?;
    let mut draft = draft.clone();
    draft.document.space = None;
    require_blog(&mut **tx, space).await?;
    // Check the revision before reserving or changing a route.
    let current:Option<Row>=sqlx::query_as(sq("SELECT id,page_key,space_slug,draft_json,revision,published_revision,published_slug FROM space_pages WHERE space_slug=$1 AND page_key=$2 AND revision=$3"))
        .bind(space).bind(key).bind(expected).fetch_optional(&mut **tx).await?;
    let Some(current) = current else {
        return Ok(None);
    };
    check_category_route(&mut **tx, space, &draft.slug).await?;
    sqlx::query(sq("UPDATE space_pages SET draft_slug=$1,draft_title=$2,draft_json=$3,revision=revision+1 WHERE id=$4"))
        .bind(&draft.slug).bind(&draft.title).bind(serde_json::to_string(&draft)?).bind(current.id).execute(&mut **tx).await?;
    reserve(&mut **tx, current.id).await?;
    let owner = references::ensure(&mut **tx, "space", "", "", space).await?;
    references::rekey(
        &mut **tx,
        key,
        &owner.key,
        "",
        current.published_slug.as_deref().unwrap_or(&draft.slug),
    )
    .await?;
    Ok(Some(StoredSpacePage {
        id: current.id,
        key: ContentKey::try_from(key.to_owned())?,
        space: space.into(),
        draft,
        revision: expected + 1,
        published_revision: current.published_revision,
        published_slug: current.published_slug,
    }))
}

async fn check_category_route(conn: &mut Connection, space: &str, slug: &str) -> Result<()> {
    let used: Option<String> = sqlx::query_scalar(sq(
        "SELECT slug FROM categories WHERE space=$1 AND LOWER(slug)=LOWER($2) LIMIT 1",
    ))
    .bind(space)
    .bind(slug)
    .fetch_optional(conn)
    .await?;
    ensure!(used.is_none(), "This URL is already used by a category");
    Ok(())
}

/// Keep both the private and live paths unavailable to other pages.
pub(crate) async fn reserve(conn: &mut Connection, id: i64) -> Result<()> {
    let (space, draft, published): (String, String, Option<String>) = sqlx::query_as(sq(
        "SELECT space_slug,draft_slug,published_slug FROM space_pages WHERE id=$1",
    ))
    .bind(id)
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query(sq("DELETE FROM space_page_routes WHERE page_id=$1"))
        .bind(id)
        .execute(&mut *conn)
        .await?;
    let pending:Vec<String>=sqlx::query_scalar(sq("SELECT snapshot_json FROM publication_operations WHERE resource_kind='space_page' AND resource_id=$1 AND status IN ('queued','building')")).bind(id).fetch_all(&mut *conn).await?;
    let mut slugs: std::collections::BTreeSet<String> = std::iter::once(draft)
        .chain(published)
        .map(|s| s.to_ascii_lowercase())
        .collect();
    for json in pending {
        slugs.insert(
            serde_json::from_str::<SpacePageDraft>(&json)?
                .slug
                .to_ascii_lowercase(),
        );
    }
    for slug in slugs {
        sqlx::query(sq(
            "INSERT INTO space_page_routes(space_slug,slug,page_id) VALUES($1,$2,$3)",
        ))
        .bind(&space)
        .bind(slug)
        .bind(id)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

pub async fn delete(pool: &Pool, space: &str, key: &str) -> Result<bool> {
    let mut tx = references::begin_write(pool).await?;
    let deleted = delete_in(&mut tx, space, key).await?;
    if deleted {
        tx.commit().await?;
    }
    Ok(deleted)
}

/// Delete a supporting Page while the caller holds the publication queue and
/// any required space authority locks in this transaction.
pub(crate) async fn delete_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    space: &str,
    key: &str,
) -> Result<bool> {
    let row: Option<(i64, Option<i64>)> = sqlx::query_as(sq(
        "SELECT id,published_revision FROM space_pages WHERE space_slug=$1 AND page_key=$2",
    ))
    .bind(space)
    .bind(key)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((id, published_revision)) = row else {
        return Ok(false);
    };
    let pending:i64=sqlx::query_scalar(sq("SELECT COUNT(*) FROM publication_operations WHERE resource_kind='space_page' AND resource_id=$1 AND status IN ('queued','building')")).bind(id).fetch_one(&mut **tx).await?;
    ensure!(pending == 0, "Wait for page publication before deleting it");
    crate::content_dependencies::clear(tx, "space_page", id, "published").await?;
    sqlx::query(sq("DELETE FROM space_pages WHERE id=$1"))
        .bind(id)
        .execute(&mut **tx)
        .await?;
    references::set_state(tx, key, ReferenceState::Deleted).await?;
    if published_revision.is_some() {
        crate::build_revision::mark_privacy_change_in(tx).await?;
    }
    Ok(true)
}

#[derive(sqlx::FromRow)]
struct SummaryRow {
    page_key: String,
    draft_title: String,
    draft_slug: String,
    published_slug: Option<String>,
    revision: i64,
    published_revision: Option<i64>,
}

pub async fn list(
    pool: &Pool,
    space: &str,
    search: &str,
    status: Option<SpacePageStatus>,
    limit: i64,
    offset: i64,
) -> Result<SpacePageList> {
    let status = match status {
        None => "",
        Some(SpacePageStatus::Draft) => "draft",
        Some(SpacePageStatus::Published) => "published",
        Some(SpacePageStatus::Changes) => "changes",
    };
    let search = format!(
        "%{}%",
        search
            .replace('!', "!!")
            .replace('%', "!%")
            .replace('_', "!_")
    );
    let total:i64=sqlx::query_scalar(sq("SELECT COUNT(*) FROM space_pages WHERE space_slug=$1 AND (LOWER(draft_title) LIKE LOWER($2) ESCAPE '!' OR LOWER(draft_slug) LIKE LOWER($3) ESCAPE '!') AND ($4='' OR ($5='draft' AND published_revision IS NULL) OR ($6='published' AND published_revision=revision) OR ($7='changes' AND published_revision<revision))"))
        .bind(space).bind(&search).bind(&search).bind(status).bind(status).bind(status).bind(status).fetch_one(pool).await?;
    let rows:Vec<SummaryRow>=sqlx::query_as(sq("SELECT page_key,draft_title,draft_slug,published_slug,revision,published_revision FROM space_pages WHERE space_slug=$1 AND (LOWER(draft_title) LIKE LOWER($2) ESCAPE '!' OR LOWER(draft_slug) LIKE LOWER($3) ESCAPE '!') AND ($4='' OR ($5='draft' AND published_revision IS NULL) OR ($6='published' AND published_revision=revision) OR ($7='changes' AND published_revision<revision)) ORDER BY id LIMIT $8 OFFSET $9"))
        .bind(space).bind(&search).bind(&search).bind(status).bind(status).bind(status).bind(status).bind(limit.clamp(1,100)).bind(offset.max(0)).fetch_all(pool).await?;
    let items = rows
        .into_iter()
        .map(|r| {
            Ok(SpacePageSummary {
                key: ContentKey::try_from(r.page_key)?,
                title: r.draft_title,
                slug: r.draft_slug,
                published_slug: r.published_slug,
                revision: r.revision,
                published_revision: r.published_revision,
                status: match r.published_revision {
                    None => SpacePageStatus::Draft,
                    Some(v) if v == r.revision => SpacePageStatus::Published,
                    _ => SpacePageStatus::Changes,
                },
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(SpacePageList { items, total })
}

pub async fn list_published(pool: &Pool) -> Result<Vec<SpacePageSnapshot>> {
    let rows:Vec<(String,String,String,i64)>=sqlx::query_as("SELECT page_key,space_slug,published_json,published_revision FROM space_pages WHERE published_json IS NOT NULL ORDER BY space_slug,id").fetch_all(pool).await?;
    rows.into_iter()
        .map(|(key, space, json, revision)| {
            Ok(SpacePageSnapshot {
                key: ContentKey::try_from(key)?,
                space,
                draft: serde_json::from_str(&json)?,
                revision,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
