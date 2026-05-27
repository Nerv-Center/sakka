use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use super::{Pool, q};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MediaRow {
    pub filename:     String,
    pub content_type: String,
    pub size:         i64,
    pub sha256:       String,
    pub uploaded_at:  i64,
    pub uploaded_by:  Option<i64>,
    pub backend:      String,
    pub is_private:   bool,
}

pub async fn upsert(pool: &Pool, row: &MediaRow) -> Result<()> {
    sqlx::query(
        &q("INSERT INTO media (filename, content_type, size, sha256, uploaded_at, uploaded_by, backend, is_private)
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
    .bind(row.is_private as i64)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn find(pool: &Pool, filename: &str) -> Result<Option<MediaRow>> {
    let row = sqlx::query_as::<_, MediaRow>(&q("SELECT * FROM media WHERE filename = $1"))
        .bind(filename)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

/// Toggle the `is_private` flag for a media file by canonical filename.
/// Affects zero rows if the file doesn't exist (no error).
pub async fn set_visibility(pool: &Pool, filename: &str, is_private: bool) -> Result<()> {
    sqlx::query(&q("UPDATE media SET is_private = $1 WHERE filename = $2"))
        .bind(is_private as i64)
        .bind(filename)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list(pool: &Pool, limit: i64, offset: i64) -> Result<Vec<MediaRow>> {
    let rows = sqlx::query_as::<_, MediaRow>(
        &q("SELECT * FROM media ORDER BY uploaded_at DESC LIMIT $1 OFFSET $2"),
    )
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
    let rows = sqlx::query_as::<_, MediaRow>(
        &q("SELECT * FROM media WHERE uploaded_by = $1 ORDER BY uploaded_at DESC LIMIT $2 OFFSET $3"),
    )
    .bind(user_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Media row enriched with the uploader's display name (LEFT JOIN on users).
#[derive(Debug, Clone)]
pub struct MediaRowWithUser {
    pub row:              MediaRow,
    pub uploaded_by_name: Option<String>,
}

pub async fn list_with_usernames(
    pool: &Pool,
    limit: i64,
    offset: i64,
) -> Result<Vec<MediaRowWithUser>> {
    let rows = sqlx::query_as::<_, (String, String, i64, String, i64, Option<i64>, String, bool, Option<String>)>(
        &q("SELECT m.filename, m.content_type, m.size, m.sha256, m.uploaded_at, m.uploaded_by,
                m.backend, m.is_private, COALESCE(u.display_name, u.username) AS uploader_name
         FROM media m
         LEFT JOIN users u ON u.id = m.uploaded_by
         ORDER BY m.uploaded_at DESC
         LIMIT $1 OFFSET $2"),
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|(filename, content_type, size, sha256, uploaded_at, uploaded_by, backend, is_private, uploader_name)| {
            MediaRowWithUser {
                row: MediaRow { filename, content_type, size, sha256, uploaded_at, uploaded_by, backend, is_private },
                uploaded_by_name: uploader_name,
            }
        })
        .collect())
}

/// Fetch every row marked `is_private = true`.
///
/// Used by the auth-gated media list endpoint to filter out items the
/// caller is not allowed to see in a single bulk query (rather than one
/// per filesystem entry).
pub async fn list_private(pool: &Pool) -> Result<Vec<MediaRow>> {
    let rows = sqlx::query_as::<_, MediaRow>(
        &q("SELECT * FROM media WHERE is_private = 1"),
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn list_by_backend(pool: &Pool, backend: &str) -> Result<Vec<MediaRow>> {
    let rows = sqlx::query_as::<_, MediaRow>(
        &q("SELECT * FROM media WHERE backend = $1 ORDER BY filename"),
    )
    .bind(backend)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn delete(pool: &Pool, filename: &str) -> Result<()> {
    sqlx::query(&q("DELETE FROM media WHERE filename = $1"))
        .bind(filename)
        .execute(pool)
        .await?;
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
    let count: i64 = sqlx::query_scalar(&q("SELECT COUNT(*) FROM media"))
        .fetch_one(pool)
        .await?;
    if count > 0 {
        return Ok(());
    }

    // Nothing to import if the manifest doesn't exist yet.
    if !manifest_path.exists() {
        return Ok(());
    }

    let contents = std::fs::read_to_string(manifest_path)?;

    #[derive(serde::Deserialize)]
    struct Manifest {
        files: HashMap<String, String>,
    }

    let manifest: Manifest = match serde_json::from_str(&contents) {
        Ok(m) => m,
        Err(_) => return Ok(()), // malformed manifest — skip silently
    };

    let media_dir = manifest_path.parent().unwrap_or(Path::new("."));
    let now = chrono::Utc::now().timestamp();

    for (filename, sha256) in &manifest.files {
        let file_path = media_dir.join(filename);
        let size = match std::fs::metadata(&file_path) {
            Ok(m) => m.len() as i64,
            Err(_) => continue, // file listed in manifest but missing — skip
        };

        let content_type = mime_guess::from_path(filename)
            .first_or_octet_stream()
            .to_string();

        let row = MediaRow {
            filename:     filename.clone(),
            content_type,
            size,
            sha256:       sha256.clone(),
            uploaded_at:  now,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   false,
        };

        upsert(pool, &row).await?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;
    use tempfile::TempDir;

    async fn make_user(pool: &Pool, username: &str) -> i64 {
        crate::users::create(pool, username, "$2b$hash", crate::users::Role::User)
            .await
            .unwrap()
    }

    fn make_row(filename: &str) -> MediaRow {
        MediaRow {
            filename:     filename.to_string(),
            content_type: "image/png".to_string(),
            size:         1024,
            sha256:       "abcdef1234567890".to_string(),
            uploaded_at:  chrono::Utc::now().timestamp(),
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   false,
        }
    }

    #[tokio::test]
    async fn test_upsert_and_find() {
        let pool = init_in_memory().await.unwrap();
        let row = make_row("photo.png");
        upsert(&pool, &row).await.unwrap();
        let found = find(&pool, "photo.png").await.unwrap().expect("must find");
        assert_eq!(found.filename, "photo.png");
        assert_eq!(found.content_type, "image/png");
        assert_eq!(found.size, 1024);
    }

    #[tokio::test]
    async fn test_upsert_is_idempotent() {
        let pool = init_in_memory().await.unwrap();
        let row = make_row("img.png");
        upsert(&pool, &row).await.unwrap();
        upsert(&pool, &row).await.unwrap();
        let all = list(&pool, 1000, 0).await.unwrap();
        assert_eq!(all.len(), 1);
    }

    #[tokio::test]
    async fn test_upsert_updates_on_conflict() {
        let pool = init_in_memory().await.unwrap();
        let row = make_row("doc.pdf");
        upsert(&pool, &row).await.unwrap();

        let updated = MediaRow {
            filename:     "doc.pdf".to_string(),
            content_type: "application/pdf".to_string(),
            size:         2048,
            sha256:       "newsha256".to_string(),
            uploaded_at:  row.uploaded_at + 1,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   false,
        };
        upsert(&pool, &updated).await.unwrap();

        let found = find(&pool, "doc.pdf").await.unwrap().unwrap();
        assert_eq!(found.content_type, "application/pdf");
        assert_eq!(found.size, 2048);
        assert_eq!(found.sha256, "newsha256");
    }

    #[tokio::test]
    async fn test_delete_removes_row() {
        let pool = init_in_memory().await.unwrap();
        let row = make_row("rm.png");
        upsert(&pool, &row).await.unwrap();
        delete(&pool, "rm.png").await.unwrap();
        assert!(find(&pool, "rm.png").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_delete_nonexistent_is_noop() {
        let pool = init_in_memory().await.unwrap();
        delete(&pool, "ghost.png").await.unwrap();
    }

    #[tokio::test]
    async fn test_list_ordered_by_uploaded_at_desc() {
        let pool = init_in_memory().await.unwrap();
        let now = chrono::Utc::now().timestamp();
        for i in 0..3_u32 {
            let row = MediaRow {
                filename:     format!("img{i}.png"),
                content_type: "image/png".to_string(),
                size:         100,
                sha256:       format!("sha{i}"),
                uploaded_at:  now + i as i64,
                uploaded_by:  None,
                backend:      "local".into(),
                is_private:   false,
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
        let pool = init_in_memory().await.unwrap();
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
        let pool = init_in_memory().await.unwrap();
        let row = make_row("anon.jpg");
        upsert(&pool, &row).await.unwrap();
        let found = find(&pool, "anon.jpg").await.unwrap().unwrap();
        assert!(found.uploaded_by.is_none());
    }

    #[tokio::test]
    async fn test_sync_from_manifest_imports_entries() {
        let pool = init_in_memory().await.unwrap();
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
        let pool = init_in_memory().await.unwrap();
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
        let pool = init_in_memory().await.unwrap();
        let tmp = TempDir::new().unwrap();
        let manifest_path = tmp.path().join(".manifest.json");
        // Manifest doesn't exist — must not error.
        sync_from_manifest(&pool, &manifest_path).await.unwrap();
        assert!(list(&pool, 1000, 0).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn test_sync_skips_missing_files() {
        let pool = init_in_memory().await.unwrap();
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
        let pool = init_in_memory().await.unwrap();
        let injection = "'; DROP TABLE media; --";
        let row = MediaRow {
            filename:     injection.to_string(),
            content_type: "image/png".to_string(),
            size:         1,
            sha256:       "sha".to_string(),
            uploaded_at:  0,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   false,
        };
        upsert(&pool, &row).await.unwrap();
        let found = find(&pool, injection).await.unwrap().expect("must survive");
        assert_eq!(found.filename, injection);
        assert!(find(&pool, "legit.png").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_unicode_in_filename() {
        let pool = init_in_memory().await.unwrap();
        let filename = "照片-🦀-صورة.jpg";
        let row = MediaRow {
            filename:     filename.to_string(),
            content_type: "image/jpeg".to_string(),
            size:         512,
            sha256:       "unisha".to_string(),
            uploaded_at:  0,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   false,
        };
        upsert(&pool, &row).await.unwrap();
        let found = find(&pool, filename).await.unwrap().unwrap();
        assert_eq!(found.filename, filename);
    }

    /// Pagination: limit and offset must work correctly.
    #[tokio::test]
    async fn test_list_pagination() {
        let pool = init_in_memory().await.unwrap();
        let now = chrono::Utc::now().timestamp();
        for i in 0..5_u32 {
            let row = MediaRow {
                filename:     format!("page{i}.png"),
                content_type: "image/png".to_string(),
                size:         100,
                sha256:       format!("sha{i}"),
                uploaded_at:  now + i as i64,
                uploaded_by:  None,
                backend:      "local".into(),
                is_private:   false,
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
        let pool = init_in_memory().await.unwrap();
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
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "alice").await;

        // Set a display name on the user.
        sqlx::query(&q("UPDATE users SET display_name = $1 WHERE id = $2"))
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
        let with_user = results.iter().find(|r| r.row.filename == "photo.png").unwrap();
        assert_eq!(with_user.uploaded_by_name.as_deref(), Some("Alice W."));

        // The anonymous one should have None.
        let without_user = results.iter().find(|r| r.row.filename == "anon.png").unwrap();
        assert!(without_user.uploaded_by_name.is_none());
    }

    #[tokio::test]
    async fn test_list_with_usernames_falls_back_to_username() {
        let pool = init_in_memory().await.unwrap();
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
            filename:     filename.to_string(),
            content_type: "image/png".to_string(),
            size:         100,
            sha256:       "deadbeef".to_string(),
            uploaded_at:  1000,
            uploaded_by:  None,
            backend:      "local".to_string(),
            is_private,
        }
    }

    #[tokio::test]
    async fn upsert_persists_is_private() {
        let pool = init_in_memory().await.unwrap();
        upsert(&pool, &make_row_with_privacy("test/private.png", true)).await.unwrap();
        let row = find(&pool, "test/private.png").await.unwrap().unwrap();
        assert!(row.is_private);
    }

    #[tokio::test]
    async fn upsert_persists_public_default() {
        let pool = init_in_memory().await.unwrap();
        upsert(&pool, &make_row_with_privacy("test/public.png", false)).await.unwrap();
        let row = find(&pool, "test/public.png").await.unwrap().unwrap();
        assert!(!row.is_private);
    }

    #[tokio::test]
    async fn set_visibility_flips_the_column() {
        let pool = init_in_memory().await.unwrap();
        upsert(&pool, &make_row_with_privacy("test/file.png", false)).await.unwrap();

        set_visibility(&pool, "test/file.png", true).await.unwrap();
        let row1 = find(&pool, "test/file.png").await.unwrap().unwrap();
        assert!(row1.is_private);

        set_visibility(&pool, "test/file.png", false).await.unwrap();
        let row2 = find(&pool, "test/file.png").await.unwrap().unwrap();
        assert!(!row2.is_private);
    }

    #[tokio::test]
    async fn set_visibility_on_missing_file_is_noop() {
        let pool = init_in_memory().await.unwrap();
        // Should not error, just affect zero rows.
        set_visibility(&pool, "nonexistent.png", true).await.unwrap();
    }

    #[tokio::test]
    async fn upsert_preserves_is_private_on_conflict() {
        let pool = init_in_memory().await.unwrap();
        upsert(&pool, &make_row_with_privacy("doc.pdf", true)).await.unwrap();
        // Simulates a re-upload: same filename, but caller mistakenly passes
        // is_private=false. The ON CONFLICT clause must preserve the original.
        upsert(&pool, &make_row_with_privacy("doc.pdf", false)).await.unwrap();
        let found = find(&pool, "doc.pdf").await.unwrap().unwrap();
        assert!(found.is_private, "ON CONFLICT must NOT clobber is_private");
    }
}
