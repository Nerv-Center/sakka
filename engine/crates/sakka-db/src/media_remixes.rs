use super::Pool;

pub mod authorized_write;

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize, schemars::JsonSchema)]
pub struct Remix {
    pub id: i64,
    pub filename: String,
    pub label: String,
    pub transforms: String,
    pub created_at: i64,
    pub updated_at: i64,
}

pub async fn list_for_file(pool: &Pool, filename: &str) -> Result<Vec<Remix>, sqlx::Error> {
    sqlx::query_as::<_, Remix>(crate::sq(
        "SELECT id, filename, label, transforms, created_at, updated_at
            FROM media_remixes WHERE filename = $1 ORDER BY label ASC, id ASC",
    ))
    .bind(filename)
    .fetch_all(pool)
    .await
}

pub async fn get(pool: &Pool, id: i64) -> Result<Option<Remix>, sqlx::Error> {
    sqlx::query_as::<_, Remix>(crate::sq(
        "SELECT id, filename, label, transforms, created_at, updated_at
            FROM media_remixes WHERE id = $1",
    ))
    .bind(id)
    .fetch_one(pool)
    .await
    .map(Some)
    .or_else(|e| match e {
        sqlx::Error::RowNotFound => Ok(None),
        other => Err(other),
    })
}

pub async fn create(
    pool: &Pool,
    filename: &str,
    label: &str,
    transforms: &str,
) -> Result<i64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let id = create_in(&mut tx, filename, label, transforms).await?;
    tx.commit().await?;
    Ok(id)
}

pub(crate) async fn create_in(
    tx: &mut crate::Transaction<'_>,
    filename: &str,
    label: &str,
    transforms: &str,
) -> Result<i64, sqlx::Error> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO media_remixes (filename, label, transforms, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5)
            RETURNING id",
    ))
    .bind(filename)
    .bind(label)
    .bind(transforms)
    .bind(now)
    .bind(now)
    .fetch_one(&mut **tx)
    .await
}

pub async fn update(
    pool: &Pool,
    id: i64,
    label: &str,
    transforms: &str,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let updated = update_in(&mut tx, id, label, transforms).await?;
    if updated {
        tx.commit().await?;
    }
    Ok(updated)
}

pub(crate) async fn update_in(
    tx: &mut crate::Transaction<'_>,
    id: i64,
    label: &str,
    transforms: &str,
) -> Result<bool, sqlx::Error> {
    let now = sakka_content::dates::now_seconds();
    let result = sqlx::query(crate::sq(
        "UPDATE media_remixes SET label = $1, transforms = $2, updated_at = $3
            WHERE id = $4",
    ))
    .bind(label)
    .bind(transforms)
    .bind(now)
    .bind(id)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn delete(pool: &Pool, id: i64) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(crate::sq("DELETE FROM media_remixes WHERE id = $1"))
        .bind(id)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

pub(crate) async fn delete_in(
    tx: &mut crate::Transaction<'_>,
    id: i64,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(crate::sq("DELETE FROM media_remixes WHERE id = $1"))
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// Find spaces that reference a given remix ID (for usage tracking).
pub async fn spaces_using_remix(pool: &Pool, remix_id: i64) -> Result<Vec<String>, sqlx::Error> {
    let rows = sqlx::query_scalar::<_, String>(crate::sq(
        "SELECT slug FROM spaces WHERE cover_remix_id = $1 ORDER BY name",
    ))
    .bind(remix_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn create_and_get() {
        let pool = crate::test_support::pool().await;
        let id = create(&pool, "photo.jpg", "face crop", r#"{"focal":"30% 20%"}"#)
            .await
            .unwrap();
        assert!(id > 0);

        let remix = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(remix.filename, "photo.jpg");
        assert_eq!(remix.label, "face crop");
        assert!(remix.transforms.contains("30% 20%"));
    }

    #[tokio::test]
    async fn list_for_file_filters() {
        let pool = crate::test_support::pool().await;
        create(&pool, "a.jpg", "crop1", "{}").await.unwrap();
        create(&pool, "a.jpg", "crop2", "{}").await.unwrap();
        create(&pool, "b.jpg", "other", "{}").await.unwrap();

        let remixes = list_for_file(&pool, "a.jpg").await.unwrap();
        assert_eq!(remixes.len(), 2);

        let remixes = list_for_file(&pool, "b.jpg").await.unwrap();
        assert_eq!(remixes.len(), 1);

        let remixes = list_for_file(&pool, "c.jpg").await.unwrap();
        assert!(remixes.is_empty());
    }

    #[tokio::test]
    async fn update_remix() {
        let pool = crate::test_support::pool().await;
        let id = create(&pool, "photo.jpg", "old", r#"{"focal":"50% 50%"}"#)
            .await
            .unwrap();
        let updated = update(&pool, id, "new label", r#"{"focal":"30% 20%"}"#)
            .await
            .unwrap();
        assert!(updated);

        let remix = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(remix.label, "new label");
        assert!(remix.transforms.contains("30% 20%"));
    }

    #[tokio::test]
    async fn delete_remix() {
        let pool = crate::test_support::pool().await;
        let id = create(&pool, "photo.jpg", "temp", "{}").await.unwrap();
        assert!(delete(&pool, id).await.unwrap());
        assert!(get(&pool, id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn delete_nonexistent() {
        let pool = crate::test_support::pool().await;
        assert!(!delete(&pool, 999).await.unwrap());
    }

    #[tokio::test]
    async fn spaces_using_remix_query() {
        let pool = crate::test_support::pool().await;
        let id = create(&pool, "photo.jpg", "test", "{}").await.unwrap();

        // No spaces reference it yet.
        let slugs = spaces_using_remix(&pool, id).await.unwrap();
        assert!(slugs.is_empty());
    }

    // Regression: remix focal point must be resolvable from cover_remix_id.
    // The watcher previously hardcoded cover_focal: None, losing focal points
    // during file-watch rebuilds. This test verifies the resolution logic
    // that both builder and watcher should use.
    #[tokio::test]
    async fn regression_focal_point_resolvable_from_remix() {
        let pool = crate::test_support::pool().await;
        let id = create(&pool, "cover.jpg", "face", r#"{"focal":"30% 20%"}"#)
            .await
            .unwrap();

        // Simulate the resolution logic used by builder/watcher.
        let remix = get(&pool, id).await.unwrap().unwrap();
        let transforms: serde_json::Value = serde_json::from_str(&remix.transforms).unwrap();
        let focal = transforms.get("focal").and_then(|v| v.as_str());
        assert_eq!(focal, Some("30% 20%"));
    }

    // Regression: missing remix (deleted) must not panic — returns None.
    #[tokio::test]
    async fn regression_deleted_remix_returns_none() {
        let pool = crate::test_support::pool().await;
        let id = create(&pool, "cover.jpg", "temp", r#"{"focal":"50% 50%"}"#)
            .await
            .unwrap();
        delete(&pool, id).await.unwrap();

        // Builder/watcher should handle this gracefully.
        let result = get(&pool, id).await.unwrap();
        assert!(result.is_none());
    }
}
