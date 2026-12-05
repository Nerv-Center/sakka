//! The instance home Portal: one draft row (id 1) with a compare-and-swap
//! revision and a published snapshot. Saving never publishes. Startup moves
//! the legacy `home.sections` setting into the row once.

use crate::Pool;
use anyhow::Result;
use sakka_content::home_portal::{HomePortalDraft, HomePortalSnapshot, legacy_home_document};
use sakka_content::page_document::PageDocument;

#[derive(Debug, Clone)]
pub struct StoredHomePortal {
    pub draft: HomePortalDraft,
    pub revision: i64,
    pub published_revision: Option<i64>,
}

pub async fn get(pool: &Pool) -> Result<Option<StoredHomePortal>> {
    let row: Option<(String, i64, Option<i64>)> = sqlx::query_as(crate::sq(
        "SELECT draft_json,revision,published_revision FROM home_portal WHERE id=1",
    ))
    .fetch_optional(pool)
    .await?;
    row.map(|(json, revision, published_revision)| {
        Ok(StoredHomePortal {
            draft: serde_json::from_str(&json)?,
            revision,
            published_revision,
        })
    })
    .transpose()
}

/// Save the home draft in the caller's authority transaction with one conditional write. A stale revision returns None.
pub(crate) async fn save_state_in(
    tx: &mut crate::Transaction<'_>,
    draft: &HomePortalDraft,
    expected: i64,
) -> Result<Option<StoredHomePortal>> {
    draft.validate()?;
    let json = serde_json::to_string(draft)?;
    let row: Option<(i64, Option<i64>)> = if expected == 0 {
        sqlx::query_as(crate::sq(
            "INSERT INTO home_portal (id,draft_json) VALUES (1,$1) ON CONFLICT (id) DO NOTHING RETURNING revision,published_revision",
        ))
        .bind(json)
        .fetch_optional(&mut **tx)
        .await?
    } else {
        sqlx::query_as(crate::sq(
            "UPDATE home_portal SET draft_json=$1,revision=revision+1 WHERE id=1 AND revision=$2 RETURNING revision,published_revision",
        ))
        .bind(json)
        .bind(expected)
        .fetch_optional(&mut **tx)
        .await?
    };
    Ok(row.map(|(revision, published_revision)| StoredHomePortal {
        draft: draft.clone(),
        revision,
        published_revision,
    }))
}

pub async fn published(pool: &Pool) -> Result<Option<HomePortalSnapshot>> {
    let row: Option<(String, i64)> = sqlx::query_as(crate::sq(
        "SELECT published_json,published_revision FROM home_portal WHERE id=1 AND published_json IS NOT NULL AND published_revision IS NOT NULL",
    ))
    .fetch_optional(pool)
    .await?;
    row.map(|(json, revision)| {
        Ok(HomePortalSnapshot {
            draft: serde_json::from_str(&json)?,
            revision,
        })
    })
    .transpose()
}

/// The home the build renders while the row has no published version: the
/// `home.sections` setting converted in memory. Writes nothing.
pub async fn legacy_document(pool: &Pool) -> Result<PageDocument> {
    let value = crate::settings::get(pool, crate::settings::HOME_SECTIONS).await?;
    Ok(convert_setting(value)?.0)
}

fn default_sections() -> Result<Vec<serde_json::Value>> {
    Ok(serde_json::from_str(
        crate::settings::build::DEFAULT_HOME_SECTIONS,
    )?)
}

/// Convert a `home.sections` value. A missing or unparseable value converts
/// the default spaces section; every dropped value comes back as a log line.
pub fn convert_setting(value: Option<String>) -> Result<(PageDocument, Vec<String>)> {
    let mut log = Vec::new();
    let sections = match value {
        None => default_sections()?,
        Some(value) => match serde_json::from_str::<Vec<serde_json::Value>>(&value) {
            Ok(sections) => sections,
            Err(_) => {
                log.push(
                    "Home sections are not a JSON array; using the default spaces section".into(),
                );
                default_sections()?
            }
        },
    };
    let (document, converted) = legacy_home_document(&sections);
    log.extend(converted);
    Ok((document, log))
}

/// Move the legacy home.sections setting into the home Portal row as its first draft and published snapshot. Returns None when the row already exists, deleting a leftover setting once the home has a published version; otherwise the dropped values for the startup log.
pub async fn migrate_home_sections(pool: &Pool) -> Result<Option<Vec<String>>> {
    let mut tx = crate::begin_write(pool).await?;
    let published: Option<Option<i64>> = sqlx::query_scalar(crate::sq(
        "SELECT published_revision FROM home_portal WHERE id=1",
    ))
    .fetch_optional(&mut **tx)
    .await?;
    match published {
        None => {}
        Some(None) => return Ok(None),
        Some(Some(_)) => {
            sqlx::query(crate::sq("DELETE FROM settings WHERE key=$1"))
                .bind(crate::settings::HOME_SECTIONS)
                .execute(&mut **tx)
                .await?;
            tx.commit().await?;
            return Ok(None);
        }
    }

    let value: Option<String> =
        sqlx::query_scalar(crate::sq("SELECT value FROM settings WHERE key=$1"))
            .bind(crate::settings::HOME_SECTIONS)
            .fetch_optional(&mut **tx)
            .await?;
    let (document, log) = convert_setting(value)?;
    let json = serde_json::to_string(&HomePortalDraft { document })?;
    let inserted = sqlx::query(crate::sq(
        "INSERT INTO home_portal (id,draft_json,revision,published_json,published_revision) VALUES (1,$1,1,$2,1) ON CONFLICT (id) DO NOTHING",
    ))
    .bind(&json)
    .bind(&json)
    .execute(&mut **tx)
    .await?;
    if inserted.rows_affected() == 0 {
        return Ok(None);
    }
    sqlx::query(crate::sq("DELETE FROM settings WHERE key=$1"))
        .bind(crate::settings::HOME_SECTIONS)
        .execute(&mut **tx)
        .await?;
    tx.commit().await?;
    Ok(Some(log))
}

#[cfg(test)]
mod tests;
