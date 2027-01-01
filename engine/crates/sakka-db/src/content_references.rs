//! Durable identities for mutable content addresses. Lookup is not authorization.

use crate::{Db, Pool, sq};
use sakka_content::navigation::ContentKey;
use sqlx::Executor;

pub type Connection = <Db as sqlx::Database>::Connection;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ReferenceRecord {
    pub key: String,
    pub kind: String,
    pub owner_key: String,
    pub category: String,
    pub slug: String,
    pub state: i64,
}

#[derive(Debug, Clone, Copy)]
pub enum ReferenceState {
    Active = 0,
    Trashed = 1,
    Deleted = 2,
}

/// Serialize address mutations with captured-publication admission.
/// On SQLite the caller first waits its turn in the write queue of
/// [`crate::begin_write`], whose rule about a second write applies here too.
pub async fn begin_write(pool: &Pool) -> Result<crate::WriteTransaction, sqlx::Error> {
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    Ok(tx)
}

/// Hold address mutations and publication captures off while the transaction
/// reads content, without advancing the publication queue clock. For
/// transactions that change no address, such as investigation views and the
/// audit rows they write. It waits in the same write queue as [`begin_write`].
pub async fn begin_hold(pool: &Pool) -> Result<crate::WriteTransaction, sqlx::Error> {
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::hold_queue(&mut tx).await?;
    Ok(tx)
}

pub async fn find<'e>(
    executor: impl Executor<'e, Database = Db>,
    key: &str,
) -> Result<Option<ReferenceRecord>, sqlx::Error> {
    sqlx::query_as(sq("SELECT * FROM content_references WHERE key=$1"))
        .bind(key)
        .fetch_optional(executor)
        .await
}

pub async fn at_address<'e>(
    executor: impl Executor<'e, Database = Db>,
    kind: &str,
    owner: &str,
    category: &str,
    slug: &str,
) -> Result<Option<ReferenceRecord>, sqlx::Error> {
    sqlx::query_as(sq("SELECT * FROM content_references WHERE kind=$1 AND owner_key=$2 AND category=$3 AND slug=$4 AND state=0"))
        .bind(kind).bind(owner).bind(category).bind(slug).fetch_optional(executor).await
}

pub async fn list_owner(pool: &Pool, owner: &str) -> Result<Vec<ReferenceRecord>, sqlx::Error> {
    sqlx::query_as(sq(
        "SELECT * FROM content_references WHERE owner_key=$1 AND state=0 ORDER BY key",
    ))
    .bind(owner)
    .fetch_all(pool)
    .await
}

/// Caller holds the content mutation transaction; concurrent registration reloads the winner.
pub async fn ensure(
    conn: &mut Connection,
    kind: &str,
    owner: &str,
    category: &str,
    slug: &str,
) -> Result<ReferenceRecord, sqlx::Error> {
    if let Some(found) = at_address(&mut *conn, kind, owner, category, slug).await? {
        return Ok(found);
    }
    sqlx::query(sq("INSERT INTO content_references(key,kind,owner_key,category,slug) VALUES($1,$2,$3,$4,$5) ON CONFLICT(kind,owner_key,category,slug) WHERE state=0 DO NOTHING"))
        .bind(ContentKey::new().as_str()).bind(kind).bind(owner).bind(category).bind(slug).execute(&mut *conn).await?;
    at_address(conn, kind, owner, category, slug)
        .await?
        .ok_or(sqlx::Error::RowNotFound)
}

pub async fn rekey(
    conn: &mut Connection,
    key: &str,
    owner: &str,
    category: &str,
    slug: &str,
) -> Result<(), sqlx::Error> {
    if let Some(record) = find(&mut *conn, key).await?
        && record.kind != "space"
        && record.owner_key != owner
    {
        crate::content_dependencies::guard_move(&mut *conn, key, owner).await?;
    }
    let result = sqlx::query(sq(
        "UPDATE content_references SET owner_key=$1, category=$2, slug=$3 WHERE key=$4 AND state=0",
    ))
    .bind(owner)
    .bind(category)
    .bind(slug)
    .bind(key)
    .execute(conn)
    .await?;
    if result.rows_affected() != 1 {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(())
}

pub async fn set_state(
    conn: &mut Connection,
    key: &str,
    state: ReferenceState,
) -> Result<(), sqlx::Error> {
    if !matches!(state, ReferenceState::Active) {
        crate::content_dependencies::guard_delete(&mut *conn, key).await?;
    }
    let result = sqlx::query(sq("UPDATE content_references SET state=$1 WHERE key=$2"))
        .bind(state as i64)
        .bind(key)
        .execute(conn)
        .await?;
    if result.rows_affected() != 1 {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(())
}

/// Content indexing may precede space ingestion. Such orphan rows cannot resolve publicly.
pub async fn ensure_owned(
    conn: &mut Connection,
    kind: &str,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<(), sqlx::Error> {
    let exists: Option<String> = sqlx::query_scalar(sq("SELECT slug FROM spaces WHERE slug=$1"))
        .bind(space)
        .fetch_optional(&mut *conn)
        .await?;
    if exists.is_none() {
        return Ok(());
    }
    let owner = ensure(&mut *conn, "space", "", "", space).await?;
    ensure(conn, kind, &owner.key, category, slug).await?;
    Ok(())
}

pub async fn owned<'e>(
    executor: impl Executor<'e, Database = Db>,
    kind: &str,
    space: &str,
    category: &str,
    slug: &str,
    state: ReferenceState,
) -> Result<Option<ReferenceRecord>, sqlx::Error> {
    sqlx::query_as(sq("SELECT r.* FROM content_references r JOIN content_references owner ON r.owner_key=owner.key WHERE owner.kind='space' AND owner.slug=$1 AND owner.state=0 AND r.kind=$2 AND r.category=$3 AND r.slug=$4 AND r.state=$5"))
        .bind(space).bind(kind).bind(category).bind(slug).bind(state as i64).fetch_optional(executor).await
}

/// Fill missing identities in bounded batches; existing keys are never regenerated.
pub async fn backfill(pool: &Pool) -> Result<(), sqlx::Error> {
    for (kind, query) in [
        (
            "space",
            "SELECT '' AS owner_key, '' AS category, s.slug FROM spaces s LEFT JOIN content_references r ON r.kind='space' AND r.owner_key='' AND r.category='' AND r.slug=s.slug AND r.state=0 WHERE r.key IS NULL ORDER BY s.slug LIMIT 500",
        ),
        (
            "category",
            "SELECT o.key AS owner_key, '' AS category, c.slug FROM categories c JOIN content_references o ON o.kind='space' AND o.slug=c.space AND o.state=0 LEFT JOIN content_references r ON r.kind='category' AND r.owner_key=o.key AND r.category='' AND r.slug=c.slug AND r.state=0 WHERE r.key IS NULL ORDER BY c.space,c.slug LIMIT 500",
        ),
        (
            "post",
            "SELECT o.key AS owner_key, p.category, p.slug FROM posts p JOIN content_references o ON o.kind='space' AND o.slug=p.space AND o.state=0 LEFT JOIN content_references r ON r.kind='post' AND r.owner_key=o.key AND r.category=p.category AND r.slug=p.slug AND r.state=0 WHERE r.key IS NULL ORDER BY p.space,p.category,p.slug LIMIT 500",
        ),
    ] {
        loop {
            let mut tx = pool.begin().await?;
            crate::sidebars::lock_queue(&mut tx).await?;
            let rows: Vec<(String, String, String)> =
                sqlx::query_as(query).fetch_all(&mut *tx).await?;
            for (owner, category, slug) in &rows {
                ensure(&mut tx, kind, owner, category, slug).await?;
            }
            tx.commit().await?;
            if rows.len() < 500 {
                break;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
