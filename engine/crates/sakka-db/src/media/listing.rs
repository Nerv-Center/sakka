//! Apply media scope and visibility before pagination on either database.
//! Administrative listings retain pending rows so failed uploads can be removed.

use crate::{
    Pool,
    media::{MediaRow, MediaRowWithUser},
};
use anyhow::Result;

/// Scope to the escaped space prefix and apply the same read rules to both listings.
const IN_SPACE: &str = "filename LIKE $1 ESCAPE '!'
           AND substr(filename, 1, length($2)) = $3
           AND ($4 = TRUE OR is_private = FALSE)
           AND NOT EXISTS (SELECT 1 FROM media_uploads u
             WHERE u.filename = m.filename AND u.verified = FALSE)";

fn space_prefix(space: &str) -> (String, String) {
    let prefix = format!("{space}/");
    let pattern = format!(
        "{}%",
        prefix
            .replace('!', "!!")
            .replace('%', "!%")
            .replace('_', "!_")
    );
    (prefix, pattern)
}

/// List one exact space's readable media, excluding unfinished storage writes.
pub async fn list_in_space(
    pool: &Pool,
    space: &str,
    include_private: bool,
    limit: i64,
) -> Result<Vec<MediaRow>> {
    let (prefix, pattern) = space_prefix(space);
    let sql = format!(
        "SELECT * FROM media m WHERE {IN_SPACE}
         ORDER BY uploaded_at DESC, filename ASC LIMIT $5"
    );
    Ok(sqlx::query_as::<_, MediaRow>(crate::sq(&sql))
        .bind(pattern)
        .bind(&prefix)
        .bind(&prefix)
        .bind(include_private)
        .bind(limit.clamp(1, 500))
        .fetch_all(pool)
        .await?)
}

/// List a bounded set of exact filenames with the same scope, access and order as
/// [`list_in_space`]. The caller limits the set to 100 names.
pub async fn list_named_in_space(
    pool: &Pool,
    space: &str,
    include_private: bool,
    names: &[String],
) -> Result<Vec<MediaRow>> {
    if names.is_empty() {
        return Ok(Vec::new());
    }

    let (prefix, pattern) = space_prefix(space);
    let placeholders = (5..5 + names.len())
        .map(|index| format!("${index}"))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT * FROM media m WHERE {IN_SPACE} AND filename IN ({placeholders})
         ORDER BY uploaded_at DESC, filename ASC"
    );
    // Different batch sizes produce different statements.
    let mut query = sqlx::query_as::<_, MediaRow>(crate::sq(&sql))
        .persistent(false)
        .bind(pattern)
        .bind(&prefix)
        .bind(&prefix)
        .bind(include_private);
    for name in names {
        query = query.bind(name);
    }
    Ok(query.fetch_all(pool).await?)
}

/// The number of files of one space on the storages `backends`, excluding
/// unfinished storage writes.
pub async fn count_in_space_on(pool: &Pool, space: &str, backends: &[String]) -> Result<i64> {
    if backends.is_empty() {
        return Ok(0);
    }

    let (prefix, pattern) = space_prefix(space);
    let placeholders = (5..5 + backends.len())
        .map(|index| format!("${index}"))
        .collect::<Vec<_>>()
        .join(", ");
    let sql =
        format!("SELECT COUNT(*) FROM media m WHERE {IN_SPACE} AND backend IN ({placeholders})");
    // Different numbers of storages produce different statements.
    let mut query = sqlx::query_scalar::<_, i64>(crate::sq(&sql))
        .persistent(false)
        .bind(pattern)
        .bind(&prefix)
        .bind(&prefix)
        .bind(true);
    for backend in backends {
        query = query.bind(backend);
    }
    Ok(query.fetch_one(pool).await?)
}

/// The private files that the writers of one space may switch: those directly
/// in its folder. A file with any other name belongs to its uploader.
const PRIVATE_IN_SPACE: &str = "is_private = TRUE
           AND filename LIKE $1 ESCAPE '!'
           AND substr(filename, 1, length($2)) = $3
           AND filename NOT LIKE '%/%/%'
           AND replace(filename, '\\', '') = filename
           AND substr(filename, length($2) + 1, 1) <> '.'";

/// Whether the files in the folder of `space` belong to the space.
fn owns_its_folder(space: &str) -> bool {
    sakka_content::media_scope::is_scoped_path(&format!("{space}/file"))
}

/// The number of private files that the writers of one space may switch, with
/// those whose first upload is still running. A file whose upload failed or
/// ended with the server is not counted.
pub async fn count_private_in_space(
    executor: impl sqlx::Executor<'_, Database = crate::Db>,
    space: &str,
) -> Result<i64> {
    if !owns_its_folder(space) {
        return Ok(0);
    }
    let (prefix, pattern) = space_prefix(space);
    let sql = format!(
        "SELECT unfinished, COUNT(*) FROM (
           SELECT (SELECT u.token FROM media_uploads u
             WHERE u.filename = m.filename AND u.verified = FALSE) AS unfinished
           FROM media m WHERE {PRIVATE_IN_SPACE}) files
         GROUP BY unfinished"
    );
    let files: Vec<(Option<String>, i64)> = sqlx::query_as(crate::sq(&sql))
        .bind(pattern)
        .bind(&prefix)
        .bind(&prefix)
        .fetch_all(executor)
        .await?;
    let shown =
        |upload: &Option<String>| upload.as_deref().is_none_or(super::uploads::locally_active);
    Ok(files
        .iter()
        .filter(|(upload, _)| shown(upload))
        .map(|(_, count)| count)
        .sum())
}

/// Make the private files of one space public and return how many changed. The
/// caller holds the lock on the space, so no upload and no change by a person
/// starts on one of its files meanwhile.
///
/// The files that the switch of a single file refuses stay private: those that
/// an operation is working on, those whose upload failed, and those whose name
/// may still get files from an earlier use.
pub(crate) async fn make_public_in_space(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    space: &str,
) -> Result<u64> {
    if !owns_its_folder(space) {
        return Ok(0);
    }
    let (prefix, pattern) = space_prefix(space);
    let sql = format!(
        "UPDATE media AS m SET is_private = FALSE WHERE {PRIVATE_IN_SPACE}
           AND NOT EXISTS (SELECT 1 FROM media_uploads u WHERE u.filename = m.filename
             AND (u.pending = TRUE OR u.verified = FALSE OR u.own_versions_only = FALSE))"
    );
    Ok(sqlx::query(crate::sq(&sql))
        .bind(pattern)
        .bind(&prefix)
        .bind(&prefix)
        .execute(&mut **tx)
        .await?
        .rows_affected())
}

/// The space folder of the `media` row aliased `m`, `NULL` for a file outside
/// any space and in the `_meta/` folder.
#[cfg(feature = "sqlite")]
const SPACE_OF_FILE: &str = "(CASE WHEN m.filename NOT LIKE '%/%' OR substr(m.filename, 1, 1) = '_' \
     THEN NULL ELSE substr(m.filename, 1, instr(m.filename, '/') - 1) END)";
#[cfg(feature = "postgres")]
const SPACE_OF_FILE: &str = "(CASE WHEN m.filename NOT LIKE '%/%' OR substr(m.filename, 1, 1) = '_' \
     THEN NULL ELSE split_part(m.filename, '/', 1) END)";

/// The newest `limit` files on the storage `backend` that `user` may see,
/// excluding unfinished storage writes.
pub async fn list_visible_on(
    pool: &Pool,
    user: i64,
    backend: &str,
    limit: i64,
) -> Result<Vec<MediaRow>> {
    let sql = format!(
        "SELECT m.* FROM media m WHERE m.backend = $1 AND {visible}
           AND NOT EXISTS (SELECT 1 FROM media_uploads u
             WHERE u.filename = m.filename AND u.verified = FALSE)
         ORDER BY m.uploaded_at DESC, m.filename ASC LIMIT $3",
        visible = crate::reach::media("$2", "m", SPACE_OF_FILE),
    );
    Ok(sqlx::query_as::<_, MediaRow>(crate::sq(&sql))
        .bind(backend)
        .bind(user)
        .bind(limit)
        .fetch_all(pool)
        .await?)
}

/// Apply all administrative filters before selecting a stable page.
pub async fn list_filtered(
    pool: &Pool,
    uploader: Option<i64>,
    space: Option<&str>,
    backend: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Vec<MediaRowWithUser>> {
    let prefix = space.map(|space| format!("{space}/")).unwrap_or_default();
    Ok(sqlx::query_as::<_, MediaRowWithUser>(crate::sq(
        "SELECT m.*, COALESCE(u.display_name, u.username) AS uploaded_by_name
         FROM media m LEFT JOIN users u ON u.id = m.uploaded_by
         WHERE ($1 = TRUE OR m.uploaded_by = $2)
           AND ($3 = TRUE OR m.backend = $4)
           AND ($5 = TRUE OR ($6 = TRUE AND m.filename NOT LIKE '%/%')
             OR ($7 = TRUE AND substr(m.filename, 1, length($8)) = $9))
         ORDER BY m.uploaded_at DESC, m.filename ASC LIMIT $10 OFFSET $11",
    ))
    .bind(uploader.is_none())
    .bind(uploader.unwrap_or_default())
    .bind(backend.is_none())
    .bind(backend.unwrap_or_default())
    .bind(space.is_none())
    .bind(space == Some("shared"))
    .bind(space.is_some_and(|space| space != "shared"))
    .bind(&prefix)
    .bind(&prefix)
    .bind(limit.clamp(1, 500))
    .bind(offset.max(0))
    .fetch_all(pool)
    .await?)
}

#[cfg(test)]
mod tests;
