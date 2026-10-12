use super::Pool;

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize, schemars::JsonSchema)]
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
#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize, schemars::JsonSchema)]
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
        crate::sq("SELECT id, slug, title, mode, layout, in_nav, nav_order, template, created_at, updated_at
            FROM pages ORDER BY nav_order ASC, title ASC"),
    )
    .fetch_all(pool)
    .await
}

pub async fn get_by_slug(pool: &Pool, slug: &str) -> Result<Option<Page>, sqlx::Error> {
    sqlx::query_as::<_, Page>(
        crate::sq("SELECT id, slug, title, mode, body, layout, in_nav, nav_order, template, created_at, updated_at
            FROM pages WHERE slug = $1"),
    )
    .bind(slug)
    .fetch_optional(pool)
    .await
}

/// Load all pages (with body) for the build pipeline.
pub async fn list_full(pool: &Pool) -> Result<Vec<Page>, sqlx::Error> {
    let mut pages = sqlx::query_as::<_, Page>(
        crate::sq("SELECT id, slug, title, mode, body, layout, in_nav, nav_order, template, created_at, updated_at
            FROM pages ORDER BY nav_order ASC, title ASC"),
    )
    .fetch_all(pool)
    .await?;
    // Load all published documents once. Draft titles and navigation must never
    // reach public output, even during an unrelated site rebuild.
    let published = crate::page_drafts::list_published(pool).await
        .map_err(|e| sqlx::Error::Decode(e.into()))?;
    let snapshots: std::collections::HashMap<_, _> = published.into_iter()
        .map(|p| (p.slug, p.draft)).collect();
    pages.retain_mut(|page| {
        if page.mode != "sections" { return true; }
        let Some(draft) = snapshots.get(&page.slug) else { return false; };
        page.title = draft.title.clone();
        page.in_nav = draft.in_nav;
        page.nav_order = draft.nav_order;
        page.body = serde_json::to_string(&draft.document).expect("page document serializes");
        true
    });
    pages.sort_by(|a,b| a.nav_order.cmp(&b.nav_order).then_with(|| a.title.cmp(&b.title)));
    Ok(pages)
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
        crate::sq("INSERT INTO pages (slug, title, mode, body, layout, in_nav, nav_order, template, created_at, updated_at)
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
        crate::sq("UPDATE pages SET title = $1, mode = $2, body = $3, layout = $4,
            in_nav = $5, nav_order = $6, updated_at = $7
            WHERE slug = $8 AND mode != 'sections'"),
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
    let result = sqlx::query(crate::sq("DELETE FROM pages WHERE slug = $1"))
        .bind(slug)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// Migrate contacts page data from settings keys to a pages row.
///
/// Idempotent: skips if no contacts links exist in settings, or if a
/// page with slug matching the contacts path already exists.
/// After successful migration, deletes the old contacts settings keys.
pub async fn migrate_contacts_to_pages(pool: &Pool) -> anyhow::Result<bool> {
    use super::settings;

    // Read existing contacts data from settings.
    let links_json = match settings::get(pool, settings::CONTACTS_LINKS).await? {
        Some(v) if !v.is_empty() && v != "[]" => v,
        _ => return Ok(false), // nothing to migrate
    };
    let path = settings::get(pool, settings::CONTACTS_PATH).await?
        .unwrap_or_else(|| "contact".into());
    let slug = path.trim_matches('/');
    if slug.is_empty() {
        return Ok(false);
    }

    // Skip if a page with this slug already exists.
    if get_by_slug(pool, slug).await?.is_some() {
        return Ok(false);
    }

    let title = settings::get(pool, settings::CONTACTS_TITLE).await?
        .unwrap_or_else(|| "Contact".into());
    let bio = settings::get(pool, settings::CONTACTS_BIO).await?
        .unwrap_or_default();
    let in_nav = settings::get(pool, settings::CONTACTS_IN_NAV).await?
        .map(|v| v == "true")
        .unwrap_or(false);

    // Build block body: text block (bio) + links block.
    let body = if bio.is_empty() {
        format!(r#"[{{"type":"links","items":{links_json}}}]"#)
    } else {
        let bio_escaped = serde_json::to_string(&bio).unwrap_or_else(|_| "\"\"".into());
        format!(
            r#"[{{"type":"text","heading":"","body":{bio_escaped}}},{{"type":"links","items":{links_json}}}]"#,
        )
    };

    create(pool, slug, &title, "block", &body, "default", in_nav, 0, Some("contacts")).await?;

    // Delete old settings keys.
    for key in [
        settings::CONTACTS_LINKS,
        settings::CONTACTS_PATH,
        settings::CONTACTS_TITLE,
        settings::CONTACTS_BIO,
        settings::CONTACTS_IN_NAV,
    ] {
        settings::delete(pool, key).await?;
    }

    Ok(true)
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

    #[tokio::test]
    async fn migrate_contacts_creates_page() {
        let pool = crate::init_in_memory().await.unwrap();
        use crate::settings;
        settings::set(&pool, settings::CONTACTS_LINKS, r#"[{"label":"GitHub","url":"https://github.com","icon":"github"}]"#).await.unwrap();
        settings::set(&pool, settings::CONTACTS_PATH, "contact").await.unwrap();
        settings::set(&pool, settings::CONTACTS_TITLE, "Contact Me").await.unwrap();
        settings::set(&pool, settings::CONTACTS_BIO, "Hello there").await.unwrap();
        settings::set(&pool, settings::CONTACTS_IN_NAV, "true").await.unwrap();

        let migrated = migrate_contacts_to_pages(&pool).await.unwrap();
        assert!(migrated);

        let page = get_by_slug(&pool, "contact").await.unwrap().unwrap();
        assert_eq!(page.title, "Contact Me");
        assert_eq!(page.mode, "block");
        assert!(page.in_nav);
        assert_eq!(page.template.as_deref(), Some("contacts"));
        assert!(page.body.contains("GitHub"));
        assert!(page.body.contains("Hello there"));

        // Settings should be deleted.
        assert!(settings::get(&pool, settings::CONTACTS_LINKS).await.unwrap().is_none());
        assert!(settings::get(&pool, settings::CONTACTS_PATH).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn migrate_contacts_idempotent() {
        let pool = crate::init_in_memory().await.unwrap();
        // No contacts data — should return false.
        let migrated = migrate_contacts_to_pages(&pool).await.unwrap();
        assert!(!migrated);
    }

    #[tokio::test]
    async fn migrate_contacts_skips_if_page_exists() {
        let pool = crate::init_in_memory().await.unwrap();
        use crate::settings;
        settings::set(&pool, settings::CONTACTS_LINKS, r#"[{"label":"X","url":"https://x.com"}]"#).await.unwrap();
        settings::set(&pool, settings::CONTACTS_PATH, "contact").await.unwrap();

        // Pre-create the page.
        create(&pool, "contact", "My Contact", "block", "[]", "default", false, 0, None).await.unwrap();

        let migrated = migrate_contacts_to_pages(&pool).await.unwrap();
        assert!(!migrated);

        // Original page should be unchanged.
        let page = get_by_slug(&pool, "contact").await.unwrap().unwrap();
        assert_eq!(page.title, "My Contact");
    }
}
