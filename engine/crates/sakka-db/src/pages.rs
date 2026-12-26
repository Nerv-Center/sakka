//! Legacy and section-page rows, with transaction-scoped operator writes.
//!
//! The authorized writer holds the presenting user's credential and explicit
//! operator assignment through page persistence. Publication stays separate.

use super::{Db, Pool};
use crate::grant_authority::{GrantActor, GrantStatus};

/// Result of acquiring current operator authority for a page mutation.
pub enum BeginOperatorWrite {
    Granted(PageWrite),
    CredentialRevoked,
    AuthorityRevoked,
}

/// A page writer that owns the current operator's write transaction.
pub struct PageWrite {
    tx: crate::WriteTransaction,
}

/// Lock and verify the operator before changing page rows. The publication
/// queue is locked before the user, as an account change locks them.
pub async fn begin_operator_write(
    pool: &Pool,
    actor: GrantActor<'_>,
) -> anyhow::Result<BeginOperatorWrite> {
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    authorize(tx, actor).await
}

/// [`begin_operator_write`] for creating a section page or saving its draft.
/// Neither changes a public page, so the write leaves the publication queue
/// alone. Every other page write changes what a build shows and needs the queue.
pub async fn begin_draft_write(
    pool: &Pool,
    actor: GrantActor<'_>,
) -> anyhow::Result<BeginOperatorWrite> {
    let tx = crate::begin_write(pool).await?;
    authorize(tx, actor).await
}

async fn authorize(
    mut tx: crate::WriteTransaction,
    actor: GrantActor<'_>,
) -> anyhow::Result<BeginOperatorWrite> {
    match crate::grant_authority::current_operator(&mut tx, actor).await? {
        GrantStatus::Current => Ok(BeginOperatorWrite::Granted(PageWrite { tx })),
        GrantStatus::CredentialRevoked => Ok(BeginOperatorWrite::CredentialRevoked),
        GrantStatus::AuthorityRevoked => Ok(BeginOperatorWrite::AuthorityRevoked),
    }
}

impl PageWrite {
    /// Insert a legacy block or code page while operator authority is held.
    pub async fn create(
        &mut self,
        slug: &str,
        title: &str,
        mode: &str,
        body: &str,
        layout: &str,
        in_nav: bool,
        nav_order: i32,
        template: Option<&str>,
    ) -> Result<i64, sqlx::Error> {
        create_in(
            &mut self.tx,
            slug,
            title,
            mode,
            body,
            layout,
            in_nav,
            nav_order,
            template,
        )
        .await
    }

    /// Insert a section page and its initial draft atomically.
    pub async fn create_section(
        &mut self,
        slug: &str,
        draft: &sakka_content::page_document::PageDraft,
        template: &str,
    ) -> anyhow::Result<i64> {
        crate::page_drafts::create_in(&mut self.tx, slug, draft, template).await
    }

    /// Update a legacy page while operator authority is held.
    pub async fn update(
        &mut self,
        slug: &str,
        title: &str,
        mode: &str,
        body: &str,
        layout: &str,
        in_nav: bool,
        nav_order: i32,
    ) -> Result<bool, sqlx::Error> {
        update_in(
            &mut self.tx,
            slug,
            title,
            mode,
            body,
            layout,
            in_nav,
            nav_order,
        )
        .await
    }

    /// Save a section-page draft and its admin-list metadata while authorized.
    pub async fn save_draft(
        &mut self,
        slug: &str,
        draft: &sakka_content::page_document::PageDraft,
        expected: i64,
    ) -> anyhow::Result<Option<sakka_content::page_document::PageEditorState>> {
        crate::page_drafts::save_state_in(&mut self.tx, slug, draft, expected).await
    }

    /// Enqueue a page publication and capture its dependencies while authorized.
    pub async fn enqueue_publication(
        &mut self,
        slug: &str,
        expected: i64,
        request_id: &str,
    ) -> anyhow::Result<Option<crate::publications::Operation>> {
        crate::publications::enqueue_page_in(&mut self.tx, slug, expected, request_id).await
    }

    /// Remove a Page and its publication references while current operator
    /// authority is held.
    pub async fn delete(&mut self, slug: &str) -> Result<bool, sqlx::Error> {
        delete_in(&mut self.tx, slug).await
    }

    /// Publish the page mutation and release the operator's user-row lock.
    pub async fn commit(self) -> Result<(), sqlx::Error> {
        self.tx.commit().await
    }
}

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
    /// Space selected in the saved section-page draft; legacy pages are unassigned.
    pub space: Option<String>,
}

pub async fn list(pool: &Pool) -> Result<Vec<PageSummary>, sqlx::Error> {
    // Extract only the assigned space in one query, without returning or parsing
    // every section document in the admin list's request path.
    #[cfg(feature = "sqlite")]
    let query = "SELECT p.id,p.slug,p.title,p.mode,p.layout,p.in_nav,p.nav_order,p.template,p.created_at,p.updated_at,
        json_extract(d.draft_json, '$.document.space') AS space FROM pages p
        LEFT JOIN page_drafts d ON d.page_id=p.id AND p.mode='sections'
        ORDER BY p.nav_order,p.title,p.slug";
    #[cfg(feature = "postgres")]
    let query = "SELECT p.id,p.slug,p.title,p.mode,p.layout,p.in_nav,p.nav_order,p.template,p.created_at,p.updated_at,
        d.draft_json::jsonb #>> '{document,space}' AS space FROM pages p
        LEFT JOIN page_drafts d ON d.page_id=p.id AND p.mode='sections'
        ORDER BY p.nav_order,p.title,p.slug";
    sqlx::query_as::<_, PageSummary>(crate::sq(query))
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
    let published = crate::page_drafts::list_published(pool)
        .await
        .map_err(|e| sqlx::Error::Decode(e.into()))?;
    let snapshots: std::collections::HashMap<_, _> =
        published.into_iter().map(|p| (p.slug, p.draft)).collect();
    pages.retain_mut(|page| {
        if page.mode != "sections" {
            return true;
        }
        let Some(draft) = snapshots.get(&page.slug) else {
            return false;
        };
        page.title = draft.title.clone();
        page.in_nav = draft.in_nav;
        page.nav_order = draft.nav_order;
        page.body = serde_json::to_string(&draft.document).expect("page document serializes");
        true
    });
    pages.sort_by(|a, b| {
        a.nav_order
            .cmp(&b.nav_order)
            .then_with(|| a.title.cmp(&b.title))
    });
    Ok(pages)
}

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
    let mut tx = crate::begin_write(pool).await?;
    let id = create_in(
        &mut tx, slug, title, mode, body, layout, in_nav, nav_order, template,
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}

async fn create_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    slug: &str,
    title: &str,
    mode: &str,
    body: &str,
    layout: &str,
    in_nav: bool,
    nav_order: i32,
    template: Option<&str>,
) -> Result<i64, sqlx::Error> {
    let now = sakka_content::dates::now_seconds();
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
    .fetch_one(&mut **tx)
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
    let mut tx = crate::begin_write(pool).await?;
    let updated = update_in(&mut tx, slug, title, mode, body, layout, in_nav, nav_order).await?;
    tx.commit().await?;
    Ok(updated)
}

async fn update_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    slug: &str,
    title: &str,
    mode: &str,
    body: &str,
    layout: &str,
    in_nav: bool,
    nav_order: i32,
) -> Result<bool, sqlx::Error> {
    let now = sakka_content::dates::now_seconds();
    let result = sqlx::query(crate::sq(
        "UPDATE pages SET title = $1, mode = $2, body = $3, layout = $4,
            in_nav = $5, nav_order = $6, updated_at = $7
            WHERE slug = $8 AND mode != 'sections'",
    ))
    .bind(title)
    .bind(mode)
    .bind(body)
    .bind(layout)
    .bind(in_nav)
    .bind(nav_order)
    .bind(now)
    .bind(slug)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn delete(pool: &Pool, slug: &str) -> Result<bool, sqlx::Error> {
    let mut tx = crate::content_references::begin_write(pool).await?;
    let deleted = delete_in(&mut tx, slug).await?;
    tx.commit().await?;
    Ok(deleted)
}

async fn delete_in(tx: &mut sqlx::Transaction<'_, Db>, slug: &str) -> Result<bool, sqlx::Error> {
    let removed: Option<i64> = sqlx::query_scalar(crate::sq("DELETE FROM pages WHERE slug = $1 AND NOT EXISTS (SELECT 1 FROM publication_operations o WHERE o.resource_kind='page' AND o.resource_id=pages.id AND o.status IN ('queued','building')) RETURNING id"))
        .bind(slug)
        .fetch_optional(&mut **tx)
        .await?;
    if let Some(id) = removed {
        crate::content_dependencies::clear(tx, "page", id, "published").await?;
        crate::content_dependencies::clear(tx, "page", id, "pending").await?;
        // Pages have no public-build revision trigger. Close the publication
        // gate in this transaction so old generated HTML cannot outlive delete.
        sqlx::query(
            "UPDATE public_build_state SET revision=revision+1, privacy_revision=revision+1 WHERE id=1",
        )
        .execute(&mut **tx)
        .await?;
    }
    Ok(removed.is_some())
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
    let path = settings::get(pool, settings::CONTACTS_PATH)
        .await?
        .unwrap_or_else(|| "contact".into());
    let slug = path.trim_matches('/');
    if slug.is_empty() {
        return Ok(false);
    }

    // Skip if a page with this slug already exists.
    if get_by_slug(pool, slug).await?.is_some() {
        return Ok(false);
    }

    let title = settings::get(pool, settings::CONTACTS_TITLE)
        .await?
        .unwrap_or_else(|| "Contact".into());
    let bio = settings::get(pool, settings::CONTACTS_BIO)
        .await?
        .unwrap_or_default();
    let in_nav = settings::get(pool, settings::CONTACTS_IN_NAV)
        .await?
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

    create(
        pool,
        slug,
        &title,
        "block",
        &body,
        "default",
        in_nav,
        0,
        Some("contacts"),
    )
    .await?;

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
        let pool = crate::test_support::pool().await;
        let pages = list(&pool).await.unwrap();
        assert!(pages.is_empty());
    }

    #[tokio::test]
    async fn summaries_use_saved_space_without_exposing_draft_content() {
        use sakka_content::page_document::{PageDocument, PageDraft};
        let pool = crate::test_support::pool().await;
        let mut draft = PageDraft {
            title: "Game".into(),
            in_nav: false,
            nav_order: 0,
            document: PageDocument {
                space: Some("original".into()),
                css: "private draft CSS".into(),
                ..Default::default()
            },
        };
        crate::page_drafts::create(&pool, "unrelated-url", &draft, "blank-sections")
            .await
            .unwrap();
        crate::page_drafts::promote(&pool, "unrelated-url", 0)
            .await
            .unwrap();
        draft.document.space = Some("new-circle".into());
        crate::page_drafts::save(&pool, "unrelated-url", &draft, 0)
            .await
            .unwrap();
        create(
            &pool, "legacy", "Legacy", "block", "[]", "default", false, 0, None,
        )
        .await
        .unwrap();
        let rows = serde_json::to_value(list(&pool).await.unwrap()).unwrap();
        let game = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["slug"] == "unrelated-url")
            .unwrap();
        assert_eq!(game.get("space"), Some(&serde_json::json!("new-circle")));
        assert!(!game.to_string().contains("private draft CSS"));
        let legacy = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["slug"] == "legacy")
            .unwrap();
        assert_eq!(legacy.get("space"), Some(&serde_json::Value::Null));
        draft.document.space = None;
        crate::page_drafts::save(&pool, "unrelated-url", &draft, 1)
            .await
            .unwrap();
        let rows = serde_json::to_value(list(&pool).await.unwrap()).unwrap();
        assert!(
            rows.as_array()
                .unwrap()
                .iter()
                .all(|p| p["space"].is_null())
        );
    }

    #[tokio::test]
    async fn get_by_slug_missing() {
        let pool = crate::test_support::pool().await;
        let page = get_by_slug(&pool, "nope").await.unwrap();
        assert!(page.is_none());
    }

    #[tokio::test]
    async fn create_and_get() {
        let pool = crate::test_support::pool().await;
        let id = create(
            &pool,
            "about",
            "About Us",
            "block",
            "[]",
            "default",
            false,
            0,
            Some("blank-block"),
        )
        .await
        .unwrap();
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
        let pool = crate::test_support::pool().await;
        create(
            &pool, "about", "About", "block", "[]", "default", false, 0, None,
        )
        .await
        .unwrap();
        let result = create(
            &pool, "about", "Other", "block", "[]", "default", false, 0, None,
        )
        .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn update_page() {
        let pool = crate::test_support::pool().await;
        create(
            &pool, "about", "About", "block", "[]", "default", false, 0, None,
        )
        .await
        .unwrap();
        update(
            &pool,
            "about",
            "About Us",
            "block",
            r#"[{"type":"text"}]"#,
            "default",
            true,
            1,
        )
        .await
        .unwrap();

        let page = get_by_slug(&pool, "about").await.unwrap().unwrap();
        assert_eq!(page.title, "About Us");
        assert!(page.in_nav);
        assert_eq!(page.nav_order, 1);
        assert!(page.body.contains("text"));
    }

    #[tokio::test]
    async fn delete_page() {
        let pool = crate::test_support::pool().await;
        create(
            &pool, "about", "About", "block", "[]", "default", false, 0, None,
        )
        .await
        .unwrap();
        let deleted = delete(&pool, "about").await.unwrap();
        assert!(deleted);

        let page = get_by_slug(&pool, "about").await.unwrap();
        assert!(page.is_none());
    }

    #[tokio::test]
    async fn delete_nonexistent_returns_false() {
        let pool = crate::test_support::pool().await;
        let deleted = delete(&pool, "nope").await.unwrap();
        assert!(!deleted);
    }

    #[tokio::test]
    async fn list_returns_summaries_ordered() {
        let pool = crate::test_support::pool().await;
        create(
            &pool, "pricing", "Pricing", "block", "[]", "default", true, 2, None,
        )
        .await
        .unwrap();
        create(
            &pool, "about", "About", "block", "[]", "default", true, 1, None,
        )
        .await
        .unwrap();
        create(
            &pool,
            "faq",
            "FAQ",
            "code",
            "<h1>FAQ</h1>",
            "blank",
            false,
            0,
            None,
        )
        .await
        .unwrap();

        let pages = list(&pool).await.unwrap();
        assert_eq!(pages.len(), 3);
        assert_eq!(pages[0].slug, "faq");
        assert_eq!(pages[1].slug, "about");
        assert_eq!(pages[2].slug, "pricing");
    }

    #[tokio::test]
    async fn migrate_contacts_creates_page() {
        let pool = crate::test_support::pool().await;
        use crate::settings;
        settings::set(
            &pool,
            settings::CONTACTS_LINKS,
            r#"[{"label":"GitHub","url":"https://github.com","icon":"github"}]"#,
        )
        .await
        .unwrap();
        settings::set(&pool, settings::CONTACTS_PATH, "contact")
            .await
            .unwrap();
        settings::set(&pool, settings::CONTACTS_TITLE, "Contact Me")
            .await
            .unwrap();
        settings::set(&pool, settings::CONTACTS_BIO, "Hello there")
            .await
            .unwrap();
        settings::set(&pool, settings::CONTACTS_IN_NAV, "true")
            .await
            .unwrap();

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
        assert!(
            settings::get(&pool, settings::CONTACTS_LINKS)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            settings::get(&pool, settings::CONTACTS_PATH)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn migrate_contacts_idempotent() {
        let pool = crate::test_support::pool().await;
        // No contacts data — should return false.
        let migrated = migrate_contacts_to_pages(&pool).await.unwrap();
        assert!(!migrated);
    }

    #[tokio::test]
    async fn migrate_contacts_skips_if_page_exists() {
        let pool = crate::test_support::pool().await;
        use crate::settings;
        settings::set(
            &pool,
            settings::CONTACTS_LINKS,
            r#"[{"label":"X","url":"https://x.com"}]"#,
        )
        .await
        .unwrap();
        settings::set(&pool, settings::CONTACTS_PATH, "contact")
            .await
            .unwrap();

        // Pre-create the page.
        create(
            &pool,
            "contact",
            "My Contact",
            "block",
            "[]",
            "default",
            false,
            0,
            None,
        )
        .await
        .unwrap();

        let migrated = migrate_contacts_to_pages(&pool).await.unwrap();
        assert!(!migrated);

        // Original page should be unchanged.
        let page = get_by_slug(&pool, "contact").await.unwrap().unwrap();
        assert_eq!(page.title, "My Contact");
    }
}

#[cfg(test)]
mod authority_tests;
