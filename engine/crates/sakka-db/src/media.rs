use std::collections::HashMap;
use std::path::Path;

use super::{Pool, q};
use anyhow::Result;

mod listing;
pub mod metadata;
mod read_facts;
pub mod rename;
pub mod upload_limits;
pub mod uploads;
pub mod versions;
pub(crate) use listing::make_public_in_space;
pub use listing::{
    count_in_space_on, count_private_in_space, list_filtered, list_in_space, list_named_in_space,
    list_visible_on,
};
pub use read_facts::{ReadFacts, read_facts_many};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MediaRow {
    pub filename: String,
    pub content_type: String,
    pub size: i64,
    pub sha256: String,
    pub uploaded_at: i64,
    pub uploaded_by: Option<i64>,
    pub backend: String,
    pub is_private: bool,
    pub probe_json: Option<String>,
}

/// Executor-generic so callers can pass either `&Pool` (the common case) or a
/// `&mut Transaction` to batch several writes into one commit (see `bulk_move`).
pub async fn upsert(
    executor: impl sqlx::Executor<'_, Database = crate::Db>,
    row: &MediaRow,
) -> Result<()> {
    sqlx::query(
        crate::sq("INSERT INTO media (filename, content_type, size, sha256, uploaded_at, uploaded_by, backend, is_private)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT(filename) DO UPDATE SET
             content_type = excluded.content_type,
             size         = excluded.size,
             sha256       = excluded.sha256,
             uploaded_at  = excluded.uploaded_at,
             uploaded_by  = excluded.uploaded_by,
             backend      = excluded.backend"),
    )
    .bind(&row.filename)
    .bind(&row.content_type)
    .bind(row.size)
    .bind(&row.sha256)
    .bind(row.uploaded_at)
    .bind(row.uploaded_by)
    .bind(&row.backend)
    .bind(row.is_private)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn find<'e>(
    executor: impl sqlx::Executor<'e, Database = crate::Db>,
    filename: &str,
) -> Result<Option<MediaRow>> {
    let row = sqlx::query_as::<_, MediaRow>(crate::sq("SELECT * FROM media WHERE filename = $1"))
        .bind(filename)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// Batch sibling of [`find`].  Returns a map from filename to its row for every
/// requested filename that exists; missing filenames are simply absent.
/// Replaces an N-query loop (`find` per filename) with one query per chunk —
/// used by the bulk media operations (delete / download-zip / move / migrate).
pub async fn find_many(pool: &Pool, filenames: &[String]) -> Result<HashMap<String, MediaRow>> {
    if filenames.is_empty() {
        return Ok(HashMap::new());
    }
    let mut connection = pool.acquire().await?;
    find_many_in(&mut connection, filenames).await
}

pub(crate) async fn find_many_in(
    connection: &mut <crate::Db as sqlx::Database>::Connection,
    filenames: &[String],
) -> Result<HashMap<String, MediaRow>> {
    let mut out = HashMap::new();
    // `filename` is the primary key — one bind per name.  Chunk well under
    // SQLite's default 999-variable statement ceiling.
    for chunk in filenames.chunks(500) {
        let placeholders: Vec<String> = (1..=chunk.len()).map(|i| format!("${i}")).collect();
        let raw = format!(
            "SELECT * FROM media WHERE filename IN ({})",
            placeholders.join(", "),
        );
        let sql = q(&raw);
        let mut query = sqlx::query_as::<_, MediaRow>(sqlx::AssertSqlSafe(sql));
        for name in chunk {
            query = query.bind(name);
        }
        for row in query.fetch_all(&mut *connection).await? {
            out.insert(row.filename.clone(), row);
        }
    }
    Ok(out)
}

/// Toggle the `is_private` flag for a media file by canonical filename.
/// Affects zero rows if the file doesn't exist (no error).
pub async fn set_visibility(
    executor: impl sqlx::Executor<'_, Database = crate::Db>,
    filename: &str,
    is_private: bool,
) -> Result<()> {
    sqlx::query(crate::sq(
        "UPDATE media SET is_private = $1 WHERE filename = $2",
    ))
    .bind(is_private)
    .bind(filename)
    .execute(executor)
    .await?;
    Ok(())
}

/// Set the `probe_json` column for a media file identified by canonical filename.
/// Affects zero rows if the file does not exist (no error).
pub async fn set_probe_json(
    executor: impl sqlx::Executor<'_, Database = crate::Db>,
    filename: &str,
    probe_json: &str,
) -> Result<()> {
    sqlx::query(crate::sq(
        "UPDATE media SET probe_json = $1 WHERE filename = $2",
    ))
    .bind(probe_json)
    .bind(filename)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn list(pool: &Pool, limit: i64, offset: i64) -> Result<Vec<MediaRow>> {
    let rows = sqlx::query_as::<_, MediaRow>(crate::sq(
        "SELECT * FROM media ORDER BY uploaded_at DESC LIMIT $1 OFFSET $2",
    ))
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn list_by_uploader(
    pool: &Pool,
    user_id: i64,
    limit: i64,
    offset: i64,
) -> Result<Vec<MediaRow>> {
    let rows = sqlx::query_as::<_, MediaRow>(crate::sq(
        "SELECT * FROM media WHERE uploaded_by = $1 ORDER BY uploaded_at DESC LIMIT $2 OFFSET $3",
    ))
    .bind(user_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Media row enriched with the uploader's display name (LEFT JOIN on users).
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MediaRowWithUser {
    #[sqlx(flatten)]
    pub row: MediaRow,
    pub uploaded_by_name: Option<String>,
}

pub async fn list_with_usernames(
    pool: &Pool,
    limit: i64,
    offset: i64,
) -> Result<Vec<MediaRowWithUser>> {
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            i64,
            String,
            i64,
            Option<i64>,
            String,
            bool,
            Option<String>,
        ),
    >(crate::sq(
        "SELECT m.filename, m.content_type, m.size, m.sha256, m.uploaded_at, m.uploaded_by,
                m.backend, m.is_private, COALESCE(u.display_name, u.username) AS uploader_name
         FROM media m
         LEFT JOIN users u ON u.id = m.uploaded_by
         ORDER BY m.uploaded_at DESC
         LIMIT $1 OFFSET $2",
    ))
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(
            |(
                filename,
                content_type,
                size,
                sha256,
                uploaded_at,
                uploaded_by,
                backend,
                is_private,
                uploader_name,
            )| {
                MediaRowWithUser {
                    row: MediaRow {
                        filename,
                        content_type,
                        size,
                        sha256,
                        uploaded_at,
                        uploaded_by,
                        backend,
                        is_private,
                        probe_json: None,
                    },
                    uploaded_by_name: uploader_name,
                }
            },
        )
        .collect())
}

/// Fetch every row marked `is_private = true`.
///
/// Used by the auth-gated media list endpoint to filter out items the
/// caller is not allowed to see in a single bulk query (rather than one
/// per filesystem entry).
pub async fn list_private(pool: &Pool) -> Result<Vec<MediaRow>> {
    let rows =
        sqlx::query_as::<_, MediaRow>(crate::sq("SELECT * FROM media WHERE is_private = TRUE"))
            .fetch_all(pool)
            .await?;
    Ok(rows)
}

pub async fn list_by_backend(pool: &Pool, backend: &str) -> Result<Vec<MediaRow>> {
    let rows = sqlx::query_as::<_, MediaRow>(crate::sq(
        "SELECT * FROM media WHERE backend = $1 ORDER BY filename",
    ))
    .bind(backend)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Executor-generic so callers can pass either `&Pool` or a `&mut Transaction`
/// (see [`rename::rename_row`], which runs it inside a move's transaction).
pub async fn delete(
    executor: impl sqlx::Executor<'_, Database = crate::Db>,
    filename: &str,
) -> Result<()> {
    sqlx::query(crate::sq("DELETE FROM media WHERE filename = $1"))
        .bind(filename)
        .execute(executor)
        .await?;
    Ok(())
}

/// Atomically migrate a batch of media rows for a bulk move.
///
/// For each `(old_filename, new_row)` pair, [`rename::rename_row`] writes the new
/// row, moves the file's metadata and tags to it and deletes the old row, all inside **one transaction**.
/// (The executor-generic [`delete`]/[`upsert`] above are what let
/// `rename_row` reuse them against the transaction handle.)
///
/// The batch is all-or-nothing: on the first failing statement the `?` returns,
/// dropping the transaction and rolling back every prior migration, and the
/// returned error carries the stage and filename that failed (via `anyhow`
/// context) so the caller can log something actionable. An empty input is a
/// no-op and opens no transaction.
pub async fn move_rows(pool: &Pool, moves: &[(String, MediaRow)]) -> Result<()> {
    use anyhow::Context;

    if moves.is_empty() {
        return Ok(());
    }
    let mut tx = pool
        .begin()
        .await
        .context("opening transaction for media bulk-move")?;

    for (old_filename, new_row) in moves {
        rename::rename_row(&mut tx, old_filename, new_row)
            .await
            .with_context(|| {
                format!(
                    "moving media row '{old_filename}' to '{}'",
                    new_row.filename
                )
            })?;
    }

    tx.commit().await.context("committing media bulk-move")?;
    Ok(())
}

/// Migrate the legacy LocalBackend `.manifest.json` into the media table.
///
/// The manifest format is `{"files": {"filename": "sha256hex"}}`.
/// Imported rows get `uploaded_by = NULL` (uploader unknown for legacy files).
/// Content-type is guessed from the file extension via `mime_guess`.
/// File size is read from the filesystem.
///
/// This function is idempotent: it exits early if the `media` table already
/// contains rows, preventing double-import across server restarts.
pub async fn sync_from_manifest(pool: &Pool, manifest_path: &Path) -> Result<()> {
    // Skip if we already have rows — idempotent on restart.
    let count: i64 = sqlx::query_scalar(crate::sq("SELECT COUNT(*) FROM media"))
        .fetch_one(pool)
        .await?;
    if count > 0 {
        return Ok(());
    }

    // The manifest and the sizes of the files it lists are read off the
    // runtime. Nothing to import without a well-formed manifest.
    let manifest = manifest_path.to_path_buf();
    let Some(files) = tokio::task::spawn_blocking(move || read_manifest(&manifest)).await?? else {
        return Ok(());
    };
    let now = sakka_content::dates::now_seconds();

    for (filename, sha256, size) in &files {
        let content_type = mime_guess::from_path(filename)
            .first_or_octet_stream()
            .to_string();

        let row = MediaRow {
            filename: filename.clone(),
            content_type,
            size: *size,
            sha256: sha256.clone(),
            uploaded_at: now,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        };

        upsert(pool, &row).await?;
    }

    Ok(())
}

/// The legacy manifest's `(filename, sha256, size)` entries whose files
/// exist, or `None` when the manifest is missing or malformed.
fn read_manifest(manifest_path: &Path) -> Result<Option<Vec<(String, String, i64)>>> {
    if !manifest_path.exists() {
        return Ok(None);
    }
    let contents = std::fs::read_to_string(manifest_path)?;

    #[derive(serde::Deserialize)]
    struct Manifest {
        files: HashMap<String, String>,
    }

    let manifest: Manifest = match serde_json::from_str(&contents) {
        Ok(m) => m,
        Err(_) => return Ok(None), // malformed manifest — skip silently
    };

    let media_dir = manifest_path.parent().unwrap_or(Path::new("."));
    let files = manifest
        .files
        .into_iter()
        // A file listed in the manifest but missing is skipped.
        .filter_map(|(filename, sha256)| {
            let size = std::fs::metadata(media_dir.join(&filename)).ok()?.len() as i64;
            Some((filename, sha256, size))
        })
        .collect();
    Ok(Some(files))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;
    use tempfile::TempDir;

    async fn make_user(pool: &Pool, username: &str) -> i64 {
        crate::users::create(pool, username, "$2b$hash", crate::users::Role::User)
            .await
            .unwrap()
    }

    fn make_row(filename: &str) -> MediaRow {
        MediaRow {
            filename: filename.to_string(),
            content_type: "image/png".to_string(),
            size: 1024,
            sha256: "abcdef1234567890".to_string(),
            uploaded_at: sakka_content::dates::now_seconds(),
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        }
    }

    #[tokio::test]
    async fn test_upsert_and_find() {
        let pool = test_database().await;
        let row = make_row("photo.png");
        upsert(&pool, &row).await.unwrap();
        let found = find(&pool, "photo.png").await.unwrap().expect("must find");
        assert_eq!(found.filename, "photo.png");
        assert_eq!(found.content_type, "image/png");
        assert_eq!(found.size, 1024);
    }

    #[tokio::test]
    async fn test_upsert_is_idempotent() {
        let pool = test_database().await;
        let row = make_row("img.png");
        upsert(&pool, &row).await.unwrap();
        upsert(&pool, &row).await.unwrap();
        let all = list(&pool, 1000, 0).await.unwrap();
        assert_eq!(all.len(), 1);
    }

    /// The batched lookup must agree with N individual `find` calls: every
    /// existing filename maps to its row, missing filenames are omitted.  Locks
    /// the contract that lets the bulk media handlers collapse a per-file N+1.
    #[tokio::test]
    async fn test_find_many_matches_per_file_find() {
        let pool = test_database().await;
        for name in ["a.png", "b.png", "c.png"] {
            upsert(&pool, &make_row(name)).await.unwrap();
        }

        let requested = vec![
            "a.png".to_string(),
            "b.png".to_string(),
            "missing.png".to_string(),
        ];
        let map = find_many(&pool, &requested).await.unwrap();

        assert_eq!(map.len(), 2, "only existing files present");
        for name in &requested {
            let single = find(&pool, name).await.unwrap();
            assert_eq!(
                map.get(name).map(|r| r.filename.clone()),
                single.map(|r| r.filename)
            );
        }
        assert_eq!(map.get("a.png").unwrap().backend, "local");
        assert!(!map.contains_key("missing.png"));
    }

    /// Empty input returns an empty map without issuing a query.
    #[tokio::test]
    async fn test_find_many_empty_input() {
        let pool = test_database().await;
        let map = find_many(&pool, &[]).await.unwrap();
        assert!(map.is_empty());
    }

    /// `upsert`/`delete` accept a `&mut Transaction`, so a batch of row
    /// migrations commits atomically in one transaction — the path `bulk_move`
    /// uses to collapse 2N auto-commits into one.  Verifies both commit (the
    /// changes land) and rollback-on-drop (no partial state leaks).
    #[tokio::test]
    async fn test_upsert_delete_via_transaction_commit_and_rollback() {
        let pool = test_database().await;
        upsert(&pool, &make_row("old.png")).await.unwrap();

        // Commit path: migrate old.png → new.png inside one transaction.
        let mut tx = pool.begin().await.unwrap();
        delete(&mut *tx, "old.png").await.unwrap();
        upsert(&mut *tx, &make_row("new.png")).await.unwrap();
        tx.commit().await.unwrap();
        assert!(
            find(&pool, "old.png").await.unwrap().is_none(),
            "old removed after commit"
        );
        assert!(
            find(&pool, "new.png").await.unwrap().is_some(),
            "new present after commit"
        );

        // Rollback path: a dropped (uncommitted) transaction leaves no trace.
        let mut tx = pool.begin().await.unwrap();
        delete(&mut *tx, "new.png").await.unwrap();
        upsert(&mut *tx, &make_row("ghost.png")).await.unwrap();
        drop(tx); // no commit → rollback
        assert!(
            find(&pool, "new.png").await.unwrap().is_some(),
            "delete rolled back"
        );
        assert!(
            find(&pool, "ghost.png").await.unwrap().is_none(),
            "insert rolled back"
        );
    }

    /// `move_rows` migrates every pair atomically: old rows gone, new rows
    /// present, after a single commit (the write half of `bulk_move`).
    #[tokio::test]
    async fn test_move_rows_migrates_batch_atomically() {
        let pool = test_database().await;
        upsert(&pool, &make_row("a.png")).await.unwrap();
        upsert(&pool, &make_row("b.png")).await.unwrap();

        let moves = vec![
            ("a.png".to_string(), make_row("space/a.png")),
            ("b.png".to_string(), make_row("space/b.png")),
        ];
        move_rows(&pool, &moves).await.unwrap();

        assert!(
            find(&pool, "a.png").await.unwrap().is_none(),
            "old a removed"
        );
        assert!(
            find(&pool, "b.png").await.unwrap().is_none(),
            "old b removed"
        );
        assert!(
            find(&pool, "space/a.png").await.unwrap().is_some(),
            "new a present"
        );
        assert!(
            find(&pool, "space/b.png").await.unwrap().is_some(),
            "new b present"
        );
    }

    /// Empty input is a no-op and opens no transaction.
    #[tokio::test]
    async fn test_move_rows_empty_is_noop() {
        let pool = test_database().await;
        move_rows(&pool, &[]).await.unwrap();
    }

    #[tokio::test]
    async fn test_upsert_updates_on_conflict() {
        let pool = test_database().await;
        let row = make_row("doc.pdf");
        upsert(&pool, &row).await.unwrap();

        let updated = MediaRow {
            filename: "doc.pdf".to_string(),
            content_type: "application/pdf".to_string(),
            size: 2048,
            sha256: "newsha256".to_string(),
            uploaded_at: row.uploaded_at + 1,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        };
        upsert(&pool, &updated).await.unwrap();

        let found = find(&pool, "doc.pdf").await.unwrap().unwrap();
        assert_eq!(found.content_type, "application/pdf");
        assert_eq!(found.size, 2048);
        assert_eq!(found.sha256, "newsha256");
    }

    #[tokio::test]
    async fn test_delete_removes_row() {
        let pool = test_database().await;
        let row = make_row("rm.png");
        upsert(&pool, &row).await.unwrap();
        delete(&pool, "rm.png").await.unwrap();
        assert!(find(&pool, "rm.png").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_delete_nonexistent_is_noop() {
        let pool = test_database().await;
        delete(&pool, "ghost.png").await.unwrap();
    }

    #[tokio::test]
    async fn test_list_ordered_by_uploaded_at_desc() {
        let pool = test_database().await;
        let now = sakka_content::dates::now_seconds();
        for i in 0..3_u32 {
            let row = MediaRow {
                filename: format!("img{i}.png"),
                content_type: "image/png".to_string(),
                size: 100,
                sha256: format!("sha{i}"),
                uploaded_at: now + i64::from(i),
                uploaded_by: None,
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            };
            upsert(&pool, &row).await.unwrap();
        }
        let rows = list(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows.len(), 3);
        assert!(rows[0].uploaded_at >= rows[1].uploaded_at);
        assert!(rows[1].uploaded_at >= rows[2].uploaded_at);
    }

    #[tokio::test]
    async fn test_list_by_uploader() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        let mut r1 = make_row("a.png");
        r1.uploaded_by = Some(uid);
        let r2 = make_row("b.png"); // uploaded_by = None
        upsert(&pool, &r1).await.unwrap();
        upsert(&pool, &r2).await.unwrap();

        let alice_files = list_by_uploader(&pool, uid, 1000, 0).await.unwrap();
        assert_eq!(alice_files.len(), 1);
        assert_eq!(alice_files[0].filename, "a.png");
    }

    #[tokio::test]
    async fn test_null_uploaded_by_for_anonymous() {
        let pool = test_database().await;
        let row = make_row("anon.jpg");
        upsert(&pool, &row).await.unwrap();
        let found = find(&pool, "anon.jpg").await.unwrap().unwrap();
        assert!(found.uploaded_by.is_none());
    }

    #[tokio::test]
    async fn test_sync_from_manifest_imports_entries() {
        let pool = test_database().await;
        let tmp = TempDir::new().unwrap();
        let media_dir = tmp.path();

        // Create a real file so fs::metadata succeeds.
        std::fs::write(media_dir.join("photo.jpg"), b"fake jpeg content").unwrap();

        let manifest = serde_json::json!({
            "files": { "photo.jpg": "abcdef0123456789" }
        });
        let manifest_path = media_dir.join(".manifest.json");
        std::fs::write(&manifest_path, manifest.to_string()).unwrap();

        sync_from_manifest(&pool, &manifest_path).await.unwrap();

        let all = list(&pool, 1000, 0).await.unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].filename, "photo.jpg");
        assert_eq!(all[0].sha256, "abcdef0123456789");
        assert!(all[0].uploaded_by.is_none());
        assert_eq!(all[0].size, 17); // "fake jpeg content" = 17 bytes
    }

    #[tokio::test]
    async fn test_sync_from_manifest_is_noop_when_table_nonempty() {
        let pool = test_database().await;
        let tmp = TempDir::new().unwrap();

        // Pre-populate the table.
        let existing = make_row("existing.png");
        upsert(&pool, &existing).await.unwrap();

        // Write a manifest with a different file.
        std::fs::write(tmp.path().join("other.jpg"), b"data").unwrap();
        let manifest = serde_json::json!({"files": {"other.jpg": "sha"}});
        let manifest_path = tmp.path().join(".manifest.json");
        std::fs::write(&manifest_path, manifest.to_string()).unwrap();

        sync_from_manifest(&pool, &manifest_path).await.unwrap();

        // Only the pre-existing row must remain.
        let all = list(&pool, 1000, 0).await.unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].filename, "existing.png");
    }

    #[tokio::test]
    async fn test_sync_from_manifest_no_manifest_is_noop() {
        let pool = test_database().await;
        let tmp = TempDir::new().unwrap();
        let manifest_path = tmp.path().join(".manifest.json");
        // Manifest doesn't exist — must not error.
        sync_from_manifest(&pool, &manifest_path).await.unwrap();
        assert!(list(&pool, 1000, 0).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn test_sync_skips_missing_files() {
        let pool = test_database().await;
        let tmp = TempDir::new().unwrap();
        // File listed in manifest but doesn't exist on disk.
        let manifest = serde_json::json!({"files": {"ghost.png": "sha"}});
        let manifest_path = tmp.path().join(".manifest.json");
        std::fs::write(&manifest_path, manifest.to_string()).unwrap();

        sync_from_manifest(&pool, &manifest_path).await.unwrap();
        assert!(list(&pool, 1000, 0).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn test_sql_injection_in_filename() {
        let pool = test_database().await;
        let injection = "'; DROP TABLE media; --";
        let row = MediaRow {
            filename: injection.to_string(),
            content_type: "image/png".to_string(),
            size: 1,
            sha256: "sha".to_string(),
            uploaded_at: 0,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        };
        upsert(&pool, &row).await.unwrap();
        let found = find(&pool, injection).await.unwrap().expect("must survive");
        assert_eq!(found.filename, injection);
        assert!(find(&pool, "legit.png").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_unicode_in_filename() {
        let pool = test_database().await;
        let filename = "照片-🦀-صورة.jpg";
        let row = MediaRow {
            filename: filename.to_string(),
            content_type: "image/jpeg".to_string(),
            size: 512,
            sha256: "unisha".to_string(),
            uploaded_at: 0,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        };
        upsert(&pool, &row).await.unwrap();
        let found = find(&pool, filename).await.unwrap().unwrap();
        assert_eq!(found.filename, filename);
    }

    /// Pagination: limit and offset must work correctly.
    #[tokio::test]
    async fn test_list_pagination() {
        let pool = test_database().await;
        let now = sakka_content::dates::now_seconds();
        for i in 0..5_u32 {
            let row = MediaRow {
                filename: format!("page{i}.png"),
                content_type: "image/png".to_string(),
                size: 100,
                sha256: format!("sha{i}"),
                uploaded_at: now + i64::from(i),
                uploaded_by: None,
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            };
            upsert(&pool, &row).await.unwrap();
        }

        let page1 = list(&pool, 2, 0).await.unwrap();
        assert_eq!(page1.len(), 2);

        let page2 = list(&pool, 2, 2).await.unwrap();
        assert_eq!(page2.len(), 2);

        let page3 = list(&pool, 2, 4).await.unwrap();
        assert_eq!(page3.len(), 1);

        let beyond = list(&pool, 10, 100).await.unwrap();
        assert!(beyond.is_empty());
    }

    /// Deleting a user must SET NULL on uploaded_by (ON DELETE SET NULL).
    #[tokio::test]
    async fn test_user_delete_sets_null_on_media() {
        let pool = test_database().await;
        let uid = make_user(&pool, "uploader").await;
        let mut row = make_row("owned.png");
        row.uploaded_by = Some(uid);
        upsert(&pool, &row).await.unwrap();

        crate::users::delete(&pool, uid).await.unwrap();

        let found = find(&pool, "owned.png").await.unwrap().unwrap();
        assert!(
            found.uploaded_by.is_none(),
            "uploaded_by must be SET NULL after user deletion"
        );
    }

    #[tokio::test]
    async fn test_list_with_usernames_joins_display_name() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;

        // Set a display name on the user.
        sqlx::query(crate::sq(
            "UPDATE users SET display_name = $1 WHERE id = $2",
        ))
        .bind("Alice W.")
        .bind(uid)
        .execute(&pool)
        .await
        .unwrap();

        let mut row = make_row("photo.png");
        row.uploaded_by = Some(uid);
        upsert(&pool, &row).await.unwrap();

        // Also insert a file with no uploader.
        let anon = make_row("anon.png");
        upsert(&pool, &anon).await.unwrap();

        let results = list_with_usernames(&pool, 100, 0).await.unwrap();
        assert_eq!(results.len(), 2);

        // Find the one with an uploader.
        let with_user = results
            .iter()
            .find(|r| r.row.filename == "photo.png")
            .unwrap();
        assert_eq!(with_user.uploaded_by_name.as_deref(), Some("Alice W."));

        // The anonymous one should have None.
        let without_user = results
            .iter()
            .find(|r| r.row.filename == "anon.png")
            .unwrap();
        assert!(without_user.uploaded_by_name.is_none());
    }

    #[tokio::test]
    async fn test_list_with_usernames_falls_back_to_username() {
        let pool = test_database().await;
        let uid = make_user(&pool, "bob").await;
        // display_name is NULL by default from make_user.

        let mut row = make_row("bob-photo.png");
        row.uploaded_by = Some(uid);
        upsert(&pool, &row).await.unwrap();

        let results = list_with_usernames(&pool, 100, 0).await.unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].uploaded_by_name.as_deref(), Some("bob"));
    }

    fn make_row_with_privacy(filename: &str, is_private: bool) -> MediaRow {
        MediaRow {
            filename: filename.to_string(),
            content_type: "image/png".to_string(),
            size: 100,
            sha256: "deadbeef".to_string(),
            uploaded_at: 1000,
            uploaded_by: None,
            backend: "local".to_string(),
            is_private,
            probe_json: None,
        }
    }

    #[tokio::test]
    async fn upsert_persists_is_private() {
        let pool = test_database().await;
        upsert(&pool, &make_row_with_privacy("test/private.png", true))
            .await
            .unwrap();
        let row = find(&pool, "test/private.png").await.unwrap().unwrap();
        assert!(row.is_private);
    }

    #[tokio::test]
    async fn upsert_persists_public_default() {
        let pool = test_database().await;
        upsert(&pool, &make_row_with_privacy("test/public.png", false))
            .await
            .unwrap();
        let row = find(&pool, "test/public.png").await.unwrap().unwrap();
        assert!(!row.is_private);
    }

    #[tokio::test]
    async fn set_visibility_flips_the_column() {
        let pool = test_database().await;
        upsert(&pool, &make_row_with_privacy("test/file.png", false))
            .await
            .unwrap();

        set_visibility(&pool, "test/file.png", true).await.unwrap();
        let row1 = find(&pool, "test/file.png").await.unwrap().unwrap();
        assert!(row1.is_private);

        set_visibility(&pool, "test/file.png", false).await.unwrap();
        let row2 = find(&pool, "test/file.png").await.unwrap().unwrap();
        assert!(!row2.is_private);
    }

    #[tokio::test]
    async fn list_private_includes_only_private_media() {
        let pool = test_database().await;
        upsert(&pool, &make_row_with_privacy("test/private.png", true))
            .await
            .unwrap();
        upsert(&pool, &make_row_with_privacy("test/public.png", false))
            .await
            .unwrap();

        let rows = list_private(&pool).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].filename, "test/private.png");
    }

    #[tokio::test]
    async fn set_visibility_on_missing_file_is_noop() {
        let pool = test_database().await;
        // Should not error, just affect zero rows.
        set_visibility(&pool, "nonexistent.png", true)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn upsert_preserves_is_private_on_conflict() {
        let pool = test_database().await;
        upsert(&pool, &make_row_with_privacy("doc.pdf", true))
            .await
            .unwrap();
        // Simulates a re-upload: same filename, but caller mistakenly passes
        // is_private=false. The ON CONFLICT clause must preserve the original.
        upsert(&pool, &make_row_with_privacy("doc.pdf", false))
            .await
            .unwrap();
        let found = find(&pool, "doc.pdf").await.unwrap().unwrap();
        assert!(found.is_private, "ON CONFLICT must NOT clobber is_private");
    }

    #[tokio::test]
    async fn set_probe_json_round_trips() {
        let pool = test_database().await;
        upsert(&pool, &make_row("video.mp4")).await.unwrap();
        let probe =
            r#"{"codec":"h264","width":1920,"height":1080,"fps":29.97,"duration_secs":60.0}"#;
        set_probe_json(&pool, "video.mp4", probe).await.unwrap();
        let found = find(&pool, "video.mp4").await.unwrap().unwrap();
        assert_eq!(found.probe_json.as_deref(), Some(probe));
    }

    #[tokio::test]
    async fn set_probe_json_on_missing_file_is_noop() {
        let pool = test_database().await;
        // Must not error even if the file does not exist.
        set_probe_json(&pool, "ghost.mp4", "{}").await.unwrap();
    }
}
