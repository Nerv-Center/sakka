use super::Pool;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CategoryRow {
    pub space: String,
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub sort_order: i32,
}

pub async fn list_all(pool: &Pool) -> Result<Vec<CategoryRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM categories ORDER BY space,slug")
        .fetch_all(pool)
        .await
}

pub async fn list(pool: &Pool, space: &str) -> Result<Vec<CategoryRow>, sqlx::Error> {
    sqlx::query_as::<_, CategoryRow>(crate::sq(
        "SELECT space, slug, name, description, icon, color, sort_order
         FROM categories WHERE space = $1 ORDER BY sort_order, name",
    ))
    .bind(space)
    .fetch_all(pool)
    .await
}

pub async fn get(pool: &Pool, space: &str, slug: &str) -> Result<Option<CategoryRow>, sqlx::Error> {
    sqlx::query_as::<_, CategoryRow>(crate::sq(
        "SELECT space, slug, name, description, icon, color, sort_order
         FROM categories WHERE space = $1 AND slug = $2",
    ))
    .bind(space)
    .bind(slug)
    .fetch_optional(pool)
    .await
}

/// Read the current category while the caller holds its content-write transaction.
pub async fn get_in(
    tx: &mut crate::Transaction<'_>,
    space: &str,
    slug: &str,
) -> Result<Option<CategoryRow>, sqlx::Error> {
    #[cfg(feature = "postgres")]
    let sql = "SELECT space, slug, name, description, icon, color, sort_order
               FROM categories WHERE space = $1 AND slug = $2 FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT space, slug, name, description, icon, color, sort_order
               FROM categories WHERE space = $1 AND slug = $2";
    sqlx::query_as::<_, CategoryRow>(crate::sq(sql))
        .bind(space)
        .bind(slug)
        .fetch_optional(&mut **tx)
        .await
}

pub async fn insert(pool: &Pool, row: &CategoryRow) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    insert_in(&mut tx, row).await?;
    tx.commit().await?;
    Ok(())
}

/// Insert a category under the caller's existing content-write transaction.
pub async fn insert_in(
    conn: &mut crate::content_references::Connection,
    row: &CategoryRow,
) -> Result<(), sqlx::Error> {
    check_page_route(conn, &row.space, &row.slug).await?;
    sqlx::query(crate::sq(
        "INSERT INTO categories (space, slug, name, description, icon, color, sort_order)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    ))
    .bind(&row.space)
    .bind(&row.slug)
    .bind(&row.name)
    .bind(&row.description)
    .bind(&row.icon)
    .bind(&row.color)
    .bind(row.sort_order)
    .execute(&mut *conn)
    .await?;
    crate::content_references::ensure_owned(conn, "category", &row.space, "", &row.slug).await?;
    Ok(())
}

pub async fn update(
    pool: &Pool,
    space: &str,
    slug: &str,
    row: &CategoryRow,
) -> Result<(), sqlx::Error> {
    let mut tx = crate::content_references::begin_write(pool).await?;
    update_in(&mut tx, space, slug, row).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn update_in(
    conn: &mut crate::content_references::Connection,
    space: &str,
    slug: &str,
    row: &CategoryRow,
) -> Result<(), sqlx::Error> {
    sqlx::query(crate::sq(
        "UPDATE categories SET name = $1, description = $2, icon = $3, color = $4, sort_order = $5
         WHERE space = $6 AND slug = $7",
    ))
    .bind(&row.name)
    .bind(&row.description)
    .bind(&row.icon)
    .bind(&row.color)
    .bind(row.sort_order)
    .bind(space)
    .bind(slug)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn delete(pool: &Pool, space: &str, slug: &str) -> Result<(), sqlx::Error> {
    let mut tx = crate::content_references::begin_write(pool).await?;
    delete_in(&mut tx, space, slug).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn delete_in(
    conn: &mut crate::content_references::Connection,
    space: &str,
    slug: &str,
) -> Result<(), sqlx::Error> {
    crate::posts::guard_category_in(conn, space, slug).await?;
    if crate::posts::category_has_heads_in(conn, space, slug).await? {
        return Err(sqlx::Error::Protocol(
            "Move this category's posts before deleting it".into(),
        ));
    }
    if let Some(record) = crate::content_references::owned(
        &mut *conn,
        "category",
        space,
        "",
        slug,
        crate::content_references::ReferenceState::Active,
    )
    .await?
    {
        crate::content_references::set_state(
            &mut *conn,
            &record.key,
            crate::content_references::ReferenceState::Deleted,
        )
        .await?;
    }
    sqlx::query(crate::sq(
        "DELETE FROM categories WHERE space = $1 AND slug = $2",
    ))
    .bind(space)
    .bind(slug)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

pub async fn rename(
    pool: &Pool,
    space: &str,
    old_slug: &str,
    new_slug: &str,
) -> Result<(), sqlx::Error> {
    let mut tx = crate::content_references::begin_write(pool).await?;
    rename_in(&mut tx, space, old_slug, new_slug).await?;
    tx.commit().await?;
    Ok(())
}

/// Refusals from `rename_in` that a person can act on.
pub fn rename_conflict_message(error: &sqlx::Error) -> Option<&str> {
    match error {
        sqlx::Error::Protocol(message) => Some(message),
        _ => None,
    }
}

/// Whether `rename_in` refused because a publication in the category waits.
pub fn rename_waits_for_publication(error: &sqlx::Error) -> bool {
    rename_conflict_message(error) == Some(crate::posts::CATEGORY_IS_PUBLISHING)
}

pub async fn rename_in(
    conn: &mut crate::content_references::Connection,
    space: &str,
    old_slug: &str,
    new_slug: &str,
) -> Result<(), sqlx::Error> {
    check_page_route(conn, space, new_slug).await?;
    crate::content_references::ensure_owned(&mut *conn, "category", space, "", old_slug).await?;
    let record = crate::content_references::owned(
        &mut *conn,
        "category",
        space,
        "",
        old_slug,
        crate::content_references::ReferenceState::Active,
    )
    .await?;
    sqlx::query(crate::sq(
        "UPDATE categories SET slug = $1 WHERE space = $2 AND slug = $3",
    ))
    .bind(new_slug)
    .bind(space)
    .bind(old_slug)
    .execute(&mut *conn)
    .await?;
    if let Some(record) = record {
        crate::content_references::rekey(&mut *conn, &record.key, &record.owner_key, "", new_slug)
            .await?;
    }
    crate::posts::rename_category_in(&mut *conn, space, old_slug, new_slug).await?;
    Ok(())
}

async fn check_page_route(
    conn: &mut crate::content_references::Connection,
    space: &str,
    slug: &str,
) -> Result<(), sqlx::Error> {
    let used: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM space_page_routes WHERE space_slug=$1 AND slug=LOWER($2)",
    ))
    .bind(space)
    .bind(slug)
    .fetch_one(conn)
    .await?;
    if used > 0 {
        return Err(sqlx::Error::Protocol(
            "This URL is reserved by a supporting page".into(),
        ));
    }
    Ok(())
}

/// Delete all categories for a space (used when deleting the space).
pub async fn delete_all_for_space(pool: &Pool, space: &str) -> Result<(), sqlx::Error> {
    sqlx::query(crate::sq("DELETE FROM categories WHERE space = $1"))
        .bind(space)
        .execute(pool)
        .await?;
    Ok(())
}

/// Move categories when a space is renamed.
pub async fn move_to_space(
    pool: &Pool,
    old_space: &str,
    new_space: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(crate::sq(
        "UPDATE categories SET space = $1 WHERE space = $2",
    ))
    .bind(new_space)
    .bind(old_space)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn exists(pool: &Pool, space: &str, slug: &str) -> Result<bool, sqlx::Error> {
    let row: (i64,) = sqlx::query_as(crate::sq(
        "SELECT COUNT(*) FROM categories WHERE space = $1 AND slug = $2",
    ))
    .bind(space)
    .bind(slug)
    .fetch_one(pool)
    .await?;
    Ok(row.0 > 0)
}

/// Count categories in a space.
pub async fn count(pool: &Pool, space: &str) -> Result<i64, sqlx::Error> {
    let row: (i64,) = sqlx::query_as(crate::sq(
        "SELECT COUNT(*) FROM categories WHERE space = $1",
    ))
    .bind(space)
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

/// Count all spaces in one query; spaces without categories have no entry.
pub async fn counts_by_space(
    pool: &Pool,
) -> Result<std::collections::HashMap<String, i64>, sqlx::Error> {
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT space, COUNT(*) FROM categories GROUP BY space")
            .fetch_all(pool)
            .await?;
    Ok(rows.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;
    use sakka_content::content::space_visibility::SpaceVisibility;

    async fn setup() -> Pool {
        let pool = test_database().await;
        // Insert a space first (FK constraint)
        crate::spaces::insert(
            &pool,
            &crate::spaces::SpaceRow {
                slug: "blog".into(),
                name: "Blog".into(),
                description: None,
                theme: None,
                space_type: "blog".into(),
                layout: None,
                sections_json: None,
                cover: None,
                cover_remix_id: None,
                visibility: SpaceVisibility::Public,
                default_visibility: None,
                default_license: None,
                sort_order: 0,
                backend_name: None,
                git_remote: None,
                cover_video: None,
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
            },
        )
        .await
        .unwrap();
        pool
    }

    fn test_cat(slug: &str, name: &str) -> CategoryRow {
        CategoryRow {
            space: "blog".into(),
            slug: slug.into(),
            name: name.into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        }
    }

    #[tokio::test]
    async fn insert_and_get() {
        let pool = setup().await;
        insert(&pool, &test_cat("general", "General"))
            .await
            .unwrap();

        let fetched = get(&pool, "blog", "general").await.unwrap().unwrap();
        assert_eq!(fetched.name, "General");
    }

    #[tokio::test]
    async fn get_nonexistent_returns_none() {
        let pool = setup().await;
        let fetched = get(&pool, "blog", "nope").await.unwrap();
        assert!(fetched.is_none());
    }

    #[tokio::test]
    async fn list_returns_space_categories() {
        let pool = setup().await;
        insert(&pool, &test_cat("general", "General"))
            .await
            .unwrap();
        insert(&pool, &test_cat("tutorials", "Tutorials"))
            .await
            .unwrap();

        let all = list(&pool, "blog").await.unwrap();
        assert_eq!(all.len(), 2);
    }

    #[tokio::test]
    async fn list_filters_by_space() {
        let pool = setup().await;
        crate::spaces::insert(
            &pool,
            &crate::spaces::SpaceRow {
                slug: "wiki".into(),
                name: "Wiki".into(),
                description: None,
                theme: None,
                space_type: "wiki".into(),
                layout: None,
                sections_json: None,
                cover: None,
                cover_remix_id: None,
                visibility: SpaceVisibility::Public,
                default_visibility: None,
                default_license: None,
                sort_order: 0,
                backend_name: None,
                git_remote: None,
                cover_video: None,
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
            },
        )
        .await
        .unwrap();
        insert(&pool, &test_cat("general", "General"))
            .await
            .unwrap();
        insert(
            &pool,
            &CategoryRow {
                space: "wiki".into(),
                slug: "guides".into(),
                name: "Guides".into(),
                description: None,
                icon: None,
                color: None,
                sort_order: 0,
            },
        )
        .await
        .unwrap();

        let blog_cats = list(&pool, "blog").await.unwrap();
        assert_eq!(blog_cats.len(), 1);
        let wiki_cats = list(&pool, "wiki").await.unwrap();
        assert_eq!(wiki_cats.len(), 1);
    }

    #[tokio::test]
    async fn update_fields() {
        let pool = setup().await;
        let mut cat = test_cat("general", "General");
        insert(&pool, &cat).await.unwrap();

        cat.name = "Updated".into();
        cat.icon = Some("notes-icon.png".into());
        cat.color = Some("#ff0000".into());
        update(&pool, "blog", "general", &cat).await.unwrap();

        let fetched = get(&pool, "blog", "general").await.unwrap().unwrap();
        assert_eq!(fetched.name, "Updated");
        assert_eq!(fetched.icon.as_deref(), Some("notes-icon.png"));
        assert_eq!(fetched.color.as_deref(), Some("#ff0000"));
    }

    #[tokio::test]
    async fn delete_removes_category() {
        let pool = setup().await;
        insert(&pool, &test_cat("general", "General"))
            .await
            .unwrap();
        assert!(exists(&pool, "blog", "general").await.unwrap());

        delete(&pool, "blog", "general").await.unwrap();
        assert!(!exists(&pool, "blog", "general").await.unwrap());
    }

    #[tokio::test]
    async fn rename_changes_slug() {
        let pool = setup().await;
        insert(&pool, &test_cat("old", "Old")).await.unwrap();

        rename(&pool, "blog", "old", "new").await.unwrap();
        assert!(!exists(&pool, "blog", "old").await.unwrap());
        assert!(exists(&pool, "blog", "new").await.unwrap());
    }

    #[tokio::test]
    async fn cascade_delete_on_space_removal() {
        let pool = setup().await;
        insert(&pool, &test_cat("general", "General"))
            .await
            .unwrap();
        assert_eq!(count(&pool, "blog").await.unwrap(), 1);

        crate::spaces::delete(&pool, "blog").await.unwrap();
        assert_eq!(count(&pool, "blog").await.unwrap(), 0);
    }

    #[tokio::test]
    async fn move_to_space_updates_all() {
        let pool = setup().await;
        crate::spaces::insert(
            &pool,
            &crate::spaces::SpaceRow {
                slug: "new-blog".into(),
                name: "New Blog".into(),
                description: None,
                theme: None,
                space_type: "blog".into(),
                layout: None,
                sections_json: None,
                cover: None,
                cover_remix_id: None,
                visibility: SpaceVisibility::Public,
                default_visibility: None,
                default_license: None,
                sort_order: 0,
                backend_name: None,
                git_remote: None,
                cover_video: None,
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
            },
        )
        .await
        .unwrap();
        insert(&pool, &test_cat("general", "General"))
            .await
            .unwrap();
        insert(&pool, &test_cat("tutorials", "Tutorials"))
            .await
            .unwrap();

        move_to_space(&pool, "blog", "new-blog").await.unwrap();
        assert_eq!(count(&pool, "blog").await.unwrap(), 0);
        assert_eq!(count(&pool, "new-blog").await.unwrap(), 2);
    }

    #[tokio::test]
    async fn count_empty_space() {
        let pool = setup().await;
        assert_eq!(count(&pool, "blog").await.unwrap(), 0);
    }

    #[tokio::test]
    async fn duplicate_space_slug_fails() {
        let pool = setup().await;
        insert(&pool, &test_cat("general", "General"))
            .await
            .unwrap();
        let result = insert(&pool, &test_cat("general", "Different")).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn insert_nonexistent_space_fails() {
        let pool = setup().await;
        let cat = CategoryRow {
            space: "nonexistent".into(),
            slug: "general".into(),
            name: "General".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        };
        let result = insert(&pool, &cat).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn unicode_name_and_media_icon() {
        let pool = setup().await;
        let mut cat = test_cat("guides", "ガイド");
        cat.icon = Some("guides-icon.svg".into());
        insert(&pool, &cat).await.unwrap();

        let fetched = get(&pool, "blog", "guides").await.unwrap().unwrap();
        assert_eq!(fetched.name, "ガイド");
        assert_eq!(fetched.icon.as_deref(), Some("guides-icon.svg"));
    }

    #[tokio::test]
    async fn delete_all_for_space_removes_all() {
        let pool = setup().await;
        insert(&pool, &test_cat("general", "General"))
            .await
            .unwrap();
        insert(&pool, &test_cat("tutorials", "Tutorials"))
            .await
            .unwrap();
        assert_eq!(count(&pool, "blog").await.unwrap(), 2);

        delete_all_for_space(&pool, "blog").await.unwrap();
        assert_eq!(count(&pool, "blog").await.unwrap(), 0);
    }

    #[tokio::test]
    async fn exists_false_for_wrong_space() {
        let pool = setup().await;
        insert(&pool, &test_cat("general", "General"))
            .await
            .unwrap();
        assert!(!exists(&pool, "wiki", "general").await.unwrap());
    }

    #[tokio::test]
    async fn category_lookup_inside_write_transaction_reads_current_row_or_none() {
        let pool = setup().await;
        insert(&pool, &test_cat("general", "General"))
            .await
            .unwrap();
        let mut tx = crate::content_references::begin_write(&pool).await.unwrap();
        assert_eq!(
            get_in(&mut tx, "blog", "general")
                .await
                .unwrap()
                .unwrap()
                .name,
            "General"
        );
        assert!(get_in(&mut tx, "blog", "missing").await.unwrap().is_none());
    }
}
