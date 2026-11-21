use super::Pool;

#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Row {
    pub id: i64,
    pub name: String,
    pub revision: i64,
    pub recipe_json: String,
    pub created_at: i64,
    pub updated_at: i64,
}

fn name_key(name: &str) -> String {
    // Preserve the display name while enforcing case-insensitive uniqueness
    // through the repository-owned key on both SQLite and PostgreSQL.
    name.to_lowercase()
}

pub async fn list(pool: &Pool) -> Result<Vec<Row>, sqlx::Error> {
    sqlx::query_as::<_, Row>(crate::sq(
        "SELECT id, name, revision, recipe_json, created_at, updated_at \
         FROM encoding_presets ORDER BY name_key ASC, id ASC",
    ))
    .fetch_all(pool)
    .await
}

pub async fn get(pool: &Pool, id: i64) -> Result<Option<Row>, sqlx::Error> {
    sqlx::query_as::<_, Row>(crate::sq(
        "SELECT id, name, revision, recipe_json, created_at, updated_at \
         FROM encoding_presets WHERE id = $1",
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn create(pool: &Pool, name: &str, recipe_json: &str) -> Result<Row, sqlx::Error> {
    let mut tx = crate::begin_write(pool).await?;
    let row = create_in(&mut tx, name, recipe_json).await?;
    tx.commit().await?;
    Ok(row)
}

/// Insert a preset inside an authorized write transaction.
pub(crate) async fn create_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    name: &str,
    recipe_json: &str,
) -> Result<Row, sqlx::Error> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query_as::<_, Row>(crate::sq(
        "INSERT INTO encoding_presets \
            (name, name_key, revision, recipe_json, created_at, updated_at) \
         VALUES ($1, $2, 1, $3, $4, $5) \
         RETURNING id, name, revision, recipe_json, created_at, updated_at",
    ))
    .bind(name)
    .bind(name_key(name))
    .bind(recipe_json)
    .bind(now)
    .bind(now)
    .fetch_one(&mut **tx)
    .await
}

pub async fn update(
    pool: &Pool,
    id: i64,
    expected_revision: i64,
    name: &str,
    recipe_json: &str,
) -> Result<Option<Row>, sqlx::Error> {
    let mut tx = crate::begin_write(pool).await?;
    let row = update_in(&mut tx, id, expected_revision, name, recipe_json).await?;
    tx.commit().await?;
    Ok(row)
}

/// Revisioned update inside an authorized write transaction.
pub(crate) async fn update_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    id: i64,
    expected_revision: i64,
    name: &str,
    recipe_json: &str,
) -> Result<Option<Row>, sqlx::Error> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query_as::<_, Row>(crate::sq(
        "UPDATE encoding_presets \
         SET name = $1, name_key = $2, recipe_json = $3, \
             revision = revision + 1, updated_at = $4 \
         WHERE id = $5 AND revision = $6 \
         RETURNING id, name, revision, recipe_json, created_at, updated_at",
    ))
    .bind(name)
    .bind(name_key(name))
    .bind(recipe_json)
    .bind(now)
    .bind(id)
    .bind(expected_revision)
    .fetch_optional(&mut **tx)
    .await
}

pub async fn delete(pool: &Pool, id: i64) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(crate::sq("DELETE FROM encoding_presets WHERE id = $1"))
        .bind(id)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// Delete a preset within an authorized write transaction.
pub(crate) async fn delete_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    id: i64,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(crate::sq("DELETE FROM encoding_presets WHERE id = $1"))
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn list_defaults(pool: &Pool) -> Result<Vec<(String, i64)>, sqlx::Error> {
    sqlx::query_as::<_, (String, i64)>(crate::sq(
        "SELECT kind, preset_id FROM encoding_defaults ORDER BY kind ASC",
    ))
    .fetch_all(pool)
    .await
}

/// Read current default references inside the same transaction as deletion.
pub(crate) async fn list_defaults_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
) -> Result<Vec<(String, i64)>, sqlx::Error> {
    sqlx::query_as::<_, (String, i64)>(crate::sq(
        "SELECT kind, preset_id FROM encoding_defaults ORDER BY kind ASC",
    ))
    .fetch_all(&mut **tx)
    .await
}

pub async fn set_default(
    pool: &Pool,
    kind: &str,
    preset_id: Option<i64>,
) -> Result<(), sqlx::Error> {
    match preset_id {
        Some(preset_id) => {
            sqlx::query(crate::sq(
                "INSERT INTO encoding_defaults (kind, preset_id) VALUES ($1, $2) \
                 ON CONFLICT(kind) DO UPDATE SET preset_id = excluded.preset_id",
            ))
            .bind(kind)
            .bind(preset_id)
            .execute(pool)
            .await?;
        }
        None => {
            sqlx::query(crate::sq("DELETE FROM encoding_defaults WHERE kind = $1"))
                .bind(kind)
                .execute(pool)
                .await?;
        }
    }
    Ok(())
}

/// Assign a default only while the referenced preset still exists.
///
/// The existence check and foreign-key write happen in one statement. A preset
/// already absent produces no row; PostgreSQL may still report a foreign-key
/// violation when a concurrent deletion wins during referential-integrity
/// checking. Both cases return `false`. Clearing a default always returns
/// `true`; unrelated database errors are preserved.
pub async fn set_default_if_present(
    pool: &Pool,
    kind: &str,
    preset_id: Option<i64>,
) -> Result<bool, sqlx::Error> {
    let Some(preset_id) = preset_id else {
        set_default(pool, kind, None).await?;
        return Ok(true);
    };

    let result = sqlx::query(crate::sq(
        "INSERT INTO encoding_defaults (kind, preset_id) \
         SELECT $1, id FROM encoding_presets WHERE id = $2 \
         ON CONFLICT(kind) DO UPDATE SET preset_id = excluded.preset_id",
    ))
    .bind(kind)
    .bind(preset_id)
    .execute(pool)
    .await;
    let result = match result {
        Ok(result) => result,
        Err(error)
            if error
                .as_database_error()
                .is_some_and(|database| database.is_foreign_key_violation()) =>
        {
            return Ok(false);
        }
        Err(error) => return Err(error),
    };
    Ok(result.rows_affected() > 0)
}

/// Conditional default assignment inside an authorized write transaction.
/// A foreign-key error is returned so the caller can roll back before mapping
/// it to a missing preset.
pub(crate) async fn set_default_if_present_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    kind: &str,
    preset_id: Option<i64>,
) -> Result<bool, sqlx::Error> {
    let Some(preset_id) = preset_id else {
        sqlx::query(crate::sq("DELETE FROM encoding_defaults WHERE kind = $1"))
            .bind(kind)
            .execute(&mut **tx)
            .await?;
        return Ok(true);
    };

    let result = sqlx::query(crate::sq(
        "INSERT INTO encoding_defaults (kind, preset_id) \
         SELECT $1, id FROM encoding_presets WHERE id = $2 \
         ON CONFLICT(kind) DO UPDATE SET preset_id = excluded.preset_id",
    ))
    .bind(kind)
    .bind(preset_id)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn presets_round_trip_and_list_in_name_order() {
        let pool = crate::test_support::pool().await;

        let zebra = create(&pool, "Zebra", r#"{"version":1,"kind":"video"}"#)
            .await
            .unwrap();
        let alpha = create(&pool, "alpha", r#"{"version":1,"kind":"avif"}"#)
            .await
            .unwrap();

        assert_eq!(zebra.revision, 1);
        assert_eq!(zebra.created_at, zebra.updated_at);
        assert_eq!(get(&pool, zebra.id).await.unwrap(), Some(zebra.clone()));
        assert_eq!(list(&pool).await.unwrap(), vec![alpha, zebra]);
    }

    #[tokio::test]
    async fn preset_names_are_unique_case_insensitively() {
        let pool = crate::test_support::pool().await;
        create(&pool, "Web video", "{}").await.unwrap();

        let error = create(&pool, "WEB VIDEO", "{}").await.unwrap_err();

        assert!(
            error
                .as_database_error()
                .is_some_and(|db| db.is_unique_violation())
        );
    }

    #[tokio::test]
    async fn update_uses_revision_compare_and_swap() {
        let pool = crate::test_support::pool().await;
        let original = create(&pool, "Web video", r#"{"quality":70}"#)
            .await
            .unwrap();

        let updated = update(
            &pool,
            original.id,
            original.revision,
            "Web video HQ",
            r#"{"quality":90}"#,
        )
        .await
        .unwrap()
        .unwrap();

        assert_eq!(updated.revision, 2);
        assert_eq!(updated.name, "Web video HQ");
        assert_eq!(updated.recipe_json, r#"{"quality":90}"#);
        assert_eq!(
            update(&pool, original.id, original.revision, "stale", "{}")
                .await
                .unwrap(),
            None
        );
        assert_eq!(get(&pool, original.id).await.unwrap(), Some(updated));
    }

    #[tokio::test]
    async fn update_of_missing_preset_returns_none() {
        let pool = crate::test_support::pool().await;

        assert_eq!(update(&pool, 404, 1, "missing", "{}").await.unwrap(), None);
    }

    #[tokio::test]
    async fn defaults_reference_presets_and_can_be_cleared() {
        let pool = crate::test_support::pool().await;
        let avif = create(&pool, "AVIF default", "{}").await.unwrap();
        let video = create(&pool, "Video default", "{}").await.unwrap();

        set_default(&pool, "video", Some(video.id)).await.unwrap();
        set_default(&pool, "avif", Some(avif.id)).await.unwrap();
        set_default(&pool, "video", Some(avif.id)).await.unwrap();

        assert_eq!(
            list_defaults(&pool).await.unwrap(),
            vec![("avif".to_owned(), avif.id), ("video".to_owned(), avif.id)]
        );

        set_default(&pool, "video", None).await.unwrap();
        assert_eq!(
            list_defaults(&pool).await.unwrap(),
            vec![("avif".to_owned(), avif.id)]
        );
    }

    #[tokio::test]
    async fn defaults_reject_missing_presets() {
        let pool = crate::test_support::pool().await;

        let error = set_default(&pool, "video", Some(404)).await.unwrap_err();

        assert!(
            error
                .as_database_error()
                .is_some_and(|db| db.is_foreign_key_violation())
        );
    }

    #[tokio::test]
    async fn conditional_default_assignment_reports_a_deleted_preset() {
        let pool = crate::test_support::pool().await;
        let preset = create(&pool, "Temporary", "{}").await.unwrap();
        assert!(delete(&pool, preset.id).await.unwrap());

        assert!(
            !set_default_if_present(&pool, "video", Some(preset.id))
                .await
                .unwrap()
        );
        assert!(list_defaults(&pool).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn referenced_presets_cannot_be_deleted() {
        let pool = crate::test_support::pool().await;
        let preset = create(&pool, "AVIF default", "{}").await.unwrap();
        set_default(&pool, "avif", Some(preset.id)).await.unwrap();

        let error = delete(&pool, preset.id).await.unwrap_err();

        assert!(
            error
                .as_database_error()
                .is_some_and(|db| db.is_foreign_key_violation())
        );
        assert!(get(&pool, preset.id).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn unreferenced_presets_can_be_deleted() {
        let pool = crate::test_support::pool().await;
        let preset = create(&pool, "Temporary", "{}").await.unwrap();

        assert!(delete(&pool, preset.id).await.unwrap());
        assert!(!delete(&pool, preset.id).await.unwrap());
        assert!(get(&pool, preset.id).await.unwrap().is_none());
    }
}
