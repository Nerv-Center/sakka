use sqlx::SqlitePool;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SpaceRow {
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub theme: Option<String>,
    pub space_type: String,
    pub layout: Option<String>,
    pub sections_json: Option<String>,
    pub cover: Option<String>,
    pub cover_display: Option<String>,
    pub visibility: String,
    pub default_visibility: Option<String>,
    pub default_license: Option<String>,
    pub sort_order: i32,
}

pub async fn list(pool: &SqlitePool) -> Result<Vec<SpaceRow>, sqlx::Error> {
    sqlx::query_as::<_, SpaceRow>(
        "SELECT slug, name, description, theme, space_type, layout, sections_json,
                cover, cover_display, visibility, default_visibility, default_license,
                sort_order
         FROM spaces ORDER BY sort_order, name",
    )
    .fetch_all(pool)
    .await
}

pub async fn get(pool: &SqlitePool, slug: &str) -> Result<Option<SpaceRow>, sqlx::Error> {
    sqlx::query_as::<_, SpaceRow>(
        "SELECT slug, name, description, theme, space_type, layout, sections_json,
                cover, cover_display, visibility, default_visibility, default_license,
                sort_order
         FROM spaces WHERE slug = ?",
    )
    .bind(slug)
    .fetch_optional(pool)
    .await
}

pub async fn insert(pool: &SqlitePool, row: &SpaceRow) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO spaces (slug, name, description, theme, space_type, layout,
            sections_json, cover, cover_display, visibility, default_visibility,
            default_license, sort_order)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&row.slug)
    .bind(&row.name)
    .bind(&row.description)
    .bind(&row.theme)
    .bind(&row.space_type)
    .bind(&row.layout)
    .bind(&row.sections_json)
    .bind(&row.cover)
    .bind(&row.cover_display)
    .bind(&row.visibility)
    .bind(&row.default_visibility)
    .bind(&row.default_license)
    .bind(row.sort_order)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update(pool: &SqlitePool, slug: &str, row: &SpaceRow) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE spaces SET name = ?, description = ?, theme = ?, space_type = ?,
            layout = ?, sections_json = ?, cover = ?, cover_display = ?,
            visibility = ?, default_visibility = ?, default_license = ?,
            sort_order = ?
         WHERE slug = ?",
    )
    .bind(&row.name)
    .bind(&row.description)
    .bind(&row.theme)
    .bind(&row.space_type)
    .bind(&row.layout)
    .bind(&row.sections_json)
    .bind(&row.cover)
    .bind(&row.cover_display)
    .bind(&row.visibility)
    .bind(&row.default_visibility)
    .bind(&row.default_license)
    .bind(row.sort_order)
    .bind(slug)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete(pool: &SqlitePool, slug: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM spaces WHERE slug = ?")
        .bind(slug)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn rename(pool: &SqlitePool, old_slug: &str, new_slug: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE spaces SET slug = ? WHERE slug = ?")
        .bind(new_slug)
        .bind(old_slug)
        .execute(pool)
        .await?;
    Ok(())
}

/// Update cover references when a media file is moved/renamed.
pub async fn update_cover_refs(
    pool: &SqlitePool,
    old_name: &str,
    new_name: &str,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("UPDATE spaces SET cover = ? WHERE cover = ?")
        .bind(new_name)
        .bind(old_name)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

pub async fn exists(pool: &SqlitePool, slug: &str) -> Result<bool, sqlx::Error> {
    let row: (i32,) = sqlx::query_as("SELECT COUNT(*) FROM spaces WHERE slug = ?")
        .bind(slug)
        .fetch_one(pool)
        .await?;
    Ok(row.0 > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;

    async fn setup() -> SqlitePool {
        let pool = init_in_memory().await.unwrap();
        pool
    }

    fn test_space(slug: &str, name: &str) -> SpaceRow {
        SpaceRow {
            slug: slug.into(),
            name: name.into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_display: Some("dominant".into()),
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            sort_order: 0,
        }
    }

    #[tokio::test]
    async fn insert_and_get() {
        let pool = setup().await;
        let space = test_space("blog", "My Blog");
        insert(&pool, &space).await.unwrap();

        let fetched = get(&pool, "blog").await.unwrap().unwrap();
        assert_eq!(fetched.name, "My Blog");
        assert_eq!(fetched.space_type, "blog");
        assert_eq!(fetched.visibility, "public");
    }

    #[tokio::test]
    async fn get_nonexistent_returns_none() {
        let pool = setup().await;
        let fetched = get(&pool, "nope").await.unwrap();
        assert!(fetched.is_none());
    }

    #[tokio::test]
    async fn list_returns_all() {
        let pool = setup().await;
        insert(&pool, &test_space("blog", "Blog")).await.unwrap();
        insert(&pool, &test_space("wiki", "Wiki")).await.unwrap();

        let all = list(&pool).await.unwrap();
        assert_eq!(all.len(), 2);
    }

    #[tokio::test]
    async fn list_ordered_by_sort_then_name() {
        let pool = setup().await;
        let mut z = test_space("z-space", "Zebra");
        z.sort_order = 1;
        insert(&pool, &test_space("a-space", "Apple")).await.unwrap();
        insert(&pool, &z).await.unwrap();

        let all = list(&pool).await.unwrap();
        assert_eq!(all[0].slug, "a-space");
        assert_eq!(all[1].slug, "z-space");
    }

    #[tokio::test]
    async fn update_fields() {
        let pool = setup().await;
        let mut space = test_space("blog", "Old Name");
        insert(&pool, &space).await.unwrap();

        space.name = "New Name".into();
        space.description = Some("Updated".into());
        space.visibility = "private".into();
        update(&pool, "blog", &space).await.unwrap();

        let fetched = get(&pool, "blog").await.unwrap().unwrap();
        assert_eq!(fetched.name, "New Name");
        assert_eq!(fetched.description.as_deref(), Some("Updated"));
        assert_eq!(fetched.visibility, "private");
    }

    #[tokio::test]
    async fn delete_removes_space() {
        let pool = setup().await;
        insert(&pool, &test_space("blog", "Blog")).await.unwrap();
        assert!(exists(&pool, "blog").await.unwrap());

        delete(&pool, "blog").await.unwrap();
        assert!(!exists(&pool, "blog").await.unwrap());
    }

    #[tokio::test]
    async fn rename_changes_slug() {
        let pool = setup().await;
        insert(&pool, &test_space("old", "Space")).await.unwrap();

        rename(&pool, "old", "new").await.unwrap();
        assert!(!exists(&pool, "old").await.unwrap());
        assert!(exists(&pool, "new").await.unwrap());
    }

    #[tokio::test]
    async fn update_cover_refs_changes_matching() {
        let pool = setup().await;
        let mut space = test_space("blog", "Blog");
        space.cover = Some("old-photo.jpg".into());
        insert(&pool, &space).await.unwrap();

        let changed = update_cover_refs(&pool, "old-photo.jpg", "new-photo.jpg").await.unwrap();
        assert_eq!(changed, 1);

        let fetched = get(&pool, "blog").await.unwrap().unwrap();
        assert_eq!(fetched.cover.as_deref(), Some("new-photo.jpg"));
    }

    #[tokio::test]
    async fn update_cover_refs_skips_non_matching() {
        let pool = setup().await;
        let mut space = test_space("blog", "Blog");
        space.cover = Some("other.jpg".into());
        insert(&pool, &space).await.unwrap();

        let changed = update_cover_refs(&pool, "old-photo.jpg", "new-photo.jpg").await.unwrap();
        assert_eq!(changed, 0);
    }

    #[tokio::test]
    async fn exists_false_for_missing() {
        let pool = setup().await;
        assert!(!exists(&pool, "nope").await.unwrap());
    }

    #[tokio::test]
    async fn sections_json_round_trip() {
        let pool = setup().await;
        let mut space = test_space("blog", "Blog");
        space.sections_json = Some(r#"[{"type":"post_grid"},{"type":"post_hero","sidebar_count":3}]"#.into());
        insert(&pool, &space).await.unwrap();

        let fetched = get(&pool, "blog").await.unwrap().unwrap();
        assert!(fetched.sections_json.unwrap().contains("post_hero"));
    }

    #[tokio::test]
    async fn duplicate_slug_fails() {
        let pool = setup().await;
        insert(&pool, &test_space("blog", "Blog")).await.unwrap();
        let result = insert(&pool, &test_space("blog", "Different Name")).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn unicode_name_and_description() {
        let pool = setup().await;
        let mut space = test_space("cafe", "カフェ日記");
        space.description = Some("日本語の説明 🍵".into());
        insert(&pool, &space).await.unwrap();

        let fetched = get(&pool, "cafe").await.unwrap().unwrap();
        assert_eq!(fetched.name, "カフェ日記");
        assert_eq!(fetched.description.as_deref(), Some("日本語の説明 🍵"));
    }

    #[tokio::test]
    async fn all_optional_fields_nullable() {
        let pool = setup().await;
        let space = SpaceRow {
            slug: "minimal".into(),
            name: "Minimal".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_display: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            sort_order: 0,
        };
        insert(&pool, &space).await.unwrap();
        let fetched = get(&pool, "minimal").await.unwrap().unwrap();
        assert!(fetched.description.is_none());
        assert!(fetched.theme.is_none());
        assert!(fetched.layout.is_none());
        assert!(fetched.sections_json.is_none());
        assert!(fetched.cover.is_none());
    }
}
