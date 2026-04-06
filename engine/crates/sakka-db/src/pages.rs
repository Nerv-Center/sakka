use super::{Pool, q};

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct Page {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub mode: String,
    pub body: String,
    pub layout: String,
    pub in_nav: bool,
    pub nav_order: i32,
    pub template: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Summary row for list endpoint (excludes body).
#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct PageSummary {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub mode: String,
    pub layout: String,
    pub in_nav: bool,
    pub nav_order: i32,
    pub template: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

pub async fn list(pool: &Pool) -> Result<Vec<PageSummary>, sqlx::Error> {
    sqlx::query_as::<_, PageSummary>(
        &q("SELECT id, slug, title, mode, layout, in_nav, nav_order, template, created_at, updated_at
            FROM pages ORDER BY nav_order ASC, title ASC"),
    )
    .fetch_all(pool)
    .await
}

pub async fn get_by_slug(pool: &Pool, slug: &str) -> Result<Option<Page>, sqlx::Error> {
    sqlx::query_as::<_, Page>(
        &q("SELECT id, slug, title, mode, body, layout, in_nav, nav_order, template, created_at, updated_at
            FROM pages WHERE slug = $1"),
    )
    .bind(slug)
    .fetch_optional(pool)
    .await
}

/// Load all pages (with body) for the build pipeline.
pub async fn list_full(pool: &Pool) -> Result<Vec<Page>, sqlx::Error> {
    sqlx::query_as::<_, Page>(
        &q("SELECT id, slug, title, mode, body, layout, in_nav, nav_order, template, created_at, updated_at
            FROM pages ORDER BY nav_order ASC, title ASC"),
    )
    .fetch_all(pool)
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn create(
    pool: &Pool,
    slug: &str,
    title: &str,
    mode: &str,
    body: &str,
    layout: &str,
    in_nav: bool,
    nav_order: i32,
    template: Option<&str>,
) -> Result<i64, sqlx::Error> {
    let now = chrono::Utc::now().timestamp();
    let row = sqlx::query_scalar::<_, i64>(
        &q("INSERT INTO pages (slug, title, mode, body, layout, in_nav, nav_order, template, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            RETURNING id"),
    )
    .bind(slug)
    .bind(title)
    .bind(mode)
    .bind(body)
    .bind(layout)
    .bind(in_nav)
    .bind(nav_order)
    .bind(template)
    .bind(now)
    .bind(now)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn update(
    pool: &Pool,
    slug: &str,
    title: &str,
    mode: &str,
    body: &str,
    layout: &str,
    in_nav: bool,
    nav_order: i32,
) -> Result<bool, sqlx::Error> {
    let now = chrono::Utc::now().timestamp();
    let result = sqlx::query(
        &q("UPDATE pages SET title = $1, mode = $2, body = $3, layout = $4,
            in_nav = $5, nav_order = $6, updated_at = $7
            WHERE slug = $8"),
    )
    .bind(title)
    .bind(mode)
    .bind(body)
    .bind(layout)
    .bind(in_nav)
    .bind(nav_order)
    .bind(now)
    .bind(slug)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn delete(pool: &Pool, slug: &str) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(&q("DELETE FROM pages WHERE slug = $1"))
        .bind(slug)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn list_empty() {
        let pool = crate::init_in_memory().await.unwrap();
        let pages = list(&pool).await.unwrap();
        assert!(pages.is_empty());
    }

    #[tokio::test]
    async fn get_by_slug_missing() {
        let pool = crate::init_in_memory().await.unwrap();
        let page = get_by_slug(&pool, "nope").await.unwrap();
        assert!(page.is_none());
    }

    #[tokio::test]
    async fn create_and_get() {
        let pool = crate::init_in_memory().await.unwrap();
        let id = create(&pool, "about", "About Us", "block", "[]", "default", false, 0, Some("blank-block")).await.unwrap();
        assert!(id > 0);

        let page = get_by_slug(&pool, "about").await.unwrap().unwrap();
        assert_eq!(page.slug, "about");
        assert_eq!(page.title, "About Us");
        assert_eq!(page.mode, "block");
        assert_eq!(page.body, "[]");
        assert_eq!(page.layout, "default");
        assert!(!page.in_nav);
        assert_eq!(page.template.as_deref(), Some("blank-block"));
    }

    #[tokio::test]
    async fn create_duplicate_slug_fails() {
        let pool = crate::init_in_memory().await.unwrap();
        create(&pool, "about", "About", "block", "[]", "default", false, 0, None).await.unwrap();
        let result = create(&pool, "about", "Other", "block", "[]", "default", false, 0, None).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn update_page() {
        let pool = crate::init_in_memory().await.unwrap();
        create(&pool, "about", "About", "block", "[]", "default", false, 0, None).await.unwrap();
        update(&pool, "about", "About Us", "block", r#"[{"type":"text"}]"#, "default", true, 1).await.unwrap();

        let page = get_by_slug(&pool, "about").await.unwrap().unwrap();
        assert_eq!(page.title, "About Us");
        assert!(page.in_nav);
        assert_eq!(page.nav_order, 1);
        assert!(page.body.contains("text"));
    }

    #[tokio::test]
    async fn delete_page() {
        let pool = crate::init_in_memory().await.unwrap();
        create(&pool, "about", "About", "block", "[]", "default", false, 0, None).await.unwrap();
        let deleted = delete(&pool, "about").await.unwrap();
        assert!(deleted);

        let page = get_by_slug(&pool, "about").await.unwrap();
        assert!(page.is_none());
    }

    #[tokio::test]
    async fn delete_nonexistent_returns_false() {
        let pool = crate::init_in_memory().await.unwrap();
        let deleted = delete(&pool, "nope").await.unwrap();
        assert!(!deleted);
    }

    #[tokio::test]
    async fn list_returns_summaries_ordered() {
        let pool = crate::init_in_memory().await.unwrap();
        create(&pool, "pricing", "Pricing", "block", "[]", "default", true, 2, None).await.unwrap();
        create(&pool, "about", "About", "block", "[]", "default", true, 1, None).await.unwrap();
        create(&pool, "faq", "FAQ", "code", "<h1>FAQ</h1>", "blank", false, 0, None).await.unwrap();

        let pages = list(&pool).await.unwrap();
        assert_eq!(pages.len(), 3);
        assert_eq!(pages[0].slug, "faq");
        assert_eq!(pages[1].slug, "about");
        assert_eq!(pages[2].slug, "pricing");
    }
}
