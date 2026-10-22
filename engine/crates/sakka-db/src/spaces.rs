use super::Pool;
use sakka_content::content::post_visibility::PostVisibility;
use sakka_content::content::space_visibility::SpaceVisibility;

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
    pub cover_remix_id: Option<i64>,
    #[sqlx(try_from = "StoredSpaceVisibility")]
    pub visibility: SpaceVisibility,
    pub default_visibility: Option<String>,
    pub default_license: Option<String>,
    pub sort_order: i32,
    /// Named media backend for this space (e.g. "bunny", "wasabi").
    /// NULL means use the site default backend.
    pub backend_name: Option<String>,
    /// Codename from git_remotes table. NULL = local-only (no git push).
    pub git_remote: Option<String>,
    /// Optional looping video cover (media filename). The `cover` image
    /// doubles as its poster/fallback. NULL = image-only cover.
    pub cover_video: Option<String>,
    /// Free-text kicker shown above the card (e.g. "Chapter 1"). NULL = none.
    pub card_label: Option<String>,
    /// Per-space accent hex (e.g. "#21bc6b"). NULL = inherit theme --accent.
    pub accent_color: Option<String>,
    /// Card visual source: "auto" | "og" | "video" | "animation". NULL = auto.
    pub card_source: Option<String>,
    /// Curated card animation id, only when card_source="animation". NULL = none.
    pub card_animation: Option<String>,
}

/// The `visibility` column as stored. It decodes through
/// [`SpaceVisibility::from_stored`], so a row holding a value other than
/// public, unlisted or private reads as private.
#[derive(sqlx::Type)]
#[sqlx(transparent)]
struct StoredSpaceVisibility(String);

impl From<StoredSpaceVisibility> for SpaceVisibility {
    fn from(stored: StoredSpaceVisibility) -> Self {
        SpaceVisibility::from_stored(&stored.0)
    }
}

pub async fn list(pool: &Pool) -> Result<Vec<SpaceRow>, sqlx::Error> {
    sqlx::query_as::<_, SpaceRow>(crate::sq(
        "SELECT slug, name, description, theme, space_type, layout, sections_json,
                cover, cover_remix_id, visibility, default_visibility,
                default_license, sort_order, backend_name, git_remote, cover_video,
                card_label, accent_color, card_source, card_animation
         FROM spaces ORDER BY sort_order, name",
    ))
    .fetch_all(pool)
    .await
}

pub async fn get(pool: &Pool, slug: &str) -> Result<Option<SpaceRow>, sqlx::Error> {
    sqlx::query_as::<_, SpaceRow>(crate::sq(
        "SELECT slug, name, description, theme, space_type, layout, sections_json,
                cover, cover_remix_id, visibility, default_visibility,
                default_license, sort_order, backend_name, git_remote, cover_video,
                card_label, accent_color, card_source, card_animation
         FROM spaces WHERE slug = $1",
    ))
    .bind(slug)
    .fetch_optional(pool)
    .await
}

pub async fn insert(pool: &Pool, row: &SpaceRow) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    sqlx::query(
        crate::sq("INSERT INTO spaces (slug, name, description, theme, space_type, layout,
            sections_json, cover, cover_remix_id, visibility,
            default_visibility, default_license, sort_order, backend_name, git_remote,
            cover_video, card_label, accent_color, card_source, card_animation)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20)"),
    )
    .bind(&row.slug)
    .bind(&row.name)
    .bind(&row.description)
    .bind(&row.theme)
    .bind(&row.space_type)
    .bind(&row.layout)
    .bind(&row.sections_json)
    .bind(&row.cover)
    .bind(row.cover_remix_id)
    .bind(row.visibility.as_str())
    .bind(&row.default_visibility)
    .bind(&row.default_license)
    .bind(row.sort_order)
    .bind(&row.backend_name)
    .bind(&row.git_remote)
    .bind(&row.cover_video)
    .bind(&row.card_label)
    .bind(&row.accent_color)
    .bind(&row.card_source)
    .bind(&row.card_animation)
    .execute(&mut *tx)
    .await?;
    crate::content_references::ensure(&mut tx, "space", "", "", &row.slug).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn update(pool: &Pool, slug: &str, row: &SpaceRow) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    let current: Option<String> =
        sqlx::query_scalar(crate::sq("SELECT space_type FROM spaces WHERE slug=$1"))
            .bind(slug)
            .fetch_optional(&mut *tx)
            .await?;
    if current
        .as_deref()
        .is_some_and(|kind| kind != row.space_type)
    {
        check_portal_owner_change(&mut tx, slug).await?;
        let published: i64 = sqlx::query_scalar(crate::sq(
            "SELECT COUNT(*) FROM space_portals WHERE space_slug=$1 AND published_json IS NOT NULL",
        ))
        .bind(slug)
        .fetch_one(&mut *tx)
        .await?;
        if published > 0 {
            return Err(sqlx::Error::Protocol(
                "A space with a published Portal must remain a blog".into(),
            ));
        }
        let owned:i64=sqlx::query_scalar(crate::sq("SELECT (SELECT COUNT(*) FROM space_pages WHERE space_slug=$1)+(SELECT COUNT(*) FROM space_navigation WHERE space_slug=$2)"))
            .bind(slug).bind(slug).fetch_one(&mut *tx).await?;
        if owned > 0 {
            return Err(sqlx::Error::Protocol(
                "A space with supporting pages or navigation must remain a blog".into(),
            ));
        }
    }
    if !row.visibility.is_readable_without_role()
        && let Some(owner) =
            crate::content_references::at_address(&mut *tx, "space", "", "", slug).await?
    {
        crate::content_dependencies::guard_delete(&mut tx, &owner.key).await?;
    }
    sqlx::query(crate::sq(
        "UPDATE spaces SET name = $1, description = $2, theme = $3, space_type = $4,
            layout = $5, sections_json = $6, cover = $7,
            cover_remix_id = $8, visibility = $9, default_visibility = $10,
            default_license = $11, sort_order = $12, backend_name = $13,
            git_remote = $14, cover_video = $15,
            card_label = $16, accent_color = $17, card_source = $18, card_animation = $19
         WHERE slug = $20",
    ))
    .bind(&row.name)
    .bind(&row.description)
    .bind(&row.theme)
    .bind(&row.space_type)
    .bind(&row.layout)
    .bind(&row.sections_json)
    .bind(&row.cover)
    .bind(row.cover_remix_id)
    .bind(row.visibility.as_str())
    .bind(&row.default_visibility)
    .bind(&row.default_license)
    .bind(row.sort_order)
    .bind(&row.backend_name)
    .bind(&row.git_remote)
    .bind(&row.cover_video)
    .bind(&row.card_label)
    .bind(&row.accent_color)
    .bind(&row.card_source)
    .bind(&row.card_animation)
    .bind(slug)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn delete(pool: &Pool, slug: &str) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    check_portal_owner_change(&mut tx, slug).await?;
    sqlx::query(crate::sq(
        "DELETE FROM space_permissions WHERE space_slug=$1",
    ))
    .bind(slug)
    .execute(&mut *tx)
    .await?;
    if let Some(owner) =
        crate::content_references::at_address(&mut *tx, "space", "", "", slug).await?
    {
        sqlx::query(crate::sq(
            "DELETE FROM content_dependencies WHERE source_owner=$1",
        ))
        .bind(&owner.key)
        .execute(&mut *tx)
        .await?;
        crate::content_dependencies::guard_delete(&mut tx, &owner.key).await?;
        sqlx::query(crate::sq(
            "UPDATE content_references SET state=2 WHERE key=$1 OR owner_key=$2",
        ))
        .bind(&owner.key)
        .bind(&owner.key)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(crate::sq("DELETE FROM spaces WHERE slug = $1"))
        .bind(slug)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn rename(pool: &Pool, old_slug: &str, new_slug: &str) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    check_portal_owner_change(&mut tx, old_slug).await?;
    let record = crate::content_references::ensure(&mut tx, "space", "", "", old_slug).await?;
    sqlx::query(crate::sq("UPDATE spaces SET slug = $1 WHERE slug = $2"))
        .bind(new_slug)
        .bind(old_slug)
        .execute(&mut *tx)
        .await?;
    crate::content_references::rekey(&mut tx, &record.key, "", "", new_slug).await?;
    sqlx::query(crate::sq(
        "UPDATE space_permissions SET space_slug=$1 WHERE space_slug=$2",
    ))
    .bind(new_slug)
    .bind(old_slug)
    .execute(&mut *tx)
    .await?;
    sqlx::query(crate::sq("UPDATE posts SET space=$1 WHERE space=$2"))
        .bind(new_slug)
        .bind(old_slug)
        .execute(&mut *tx)
        .await?;
    sqlx::query(crate::sq(
        "UPDATE post_contributors SET space=$1 WHERE space=$2",
    ))
    .bind(new_slug)
    .bind(old_slug)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn check_portal_owner_change(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    slug: &str,
) -> Result<(), sqlx::Error> {
    let active: i64 = sqlx::query_scalar(crate::sq("SELECT COUNT(*) FROM publication_operations WHERE resource_kind='space_portal' AND status IN ('queued','building') AND resource_id=(SELECT id FROM space_portals WHERE space_slug=$1)"))
        .bind(slug).fetch_one(&mut **tx).await?;
    if active > 0 {
        return Err(sqlx::Error::Protocol(
            "Wait for Portal publication before changing its owner".into(),
        ));
    }
    let active:i64=sqlx::query_scalar(crate::sq("SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building') AND ((resource_kind='space_page' AND resource_id IN (SELECT id FROM space_pages WHERE space_slug=$1)) OR (resource_kind='space_navigation' AND resource_id IN (SELECT id FROM space_navigation WHERE space_slug=$2)))"))
        .bind(slug).bind(slug).fetch_one(&mut **tx).await?;
    if active > 0 {
        return Err(sqlx::Error::Protocol(
            "Wait for page or navigation publication before changing its owner".into(),
        ));
    }
    let referenced:i64=sqlx::query_scalar(crate::sq("SELECT COUNT(*) FROM content_dependencies WHERE phase='pending' AND owner_key=(SELECT key FROM content_references WHERE kind='space' AND slug=$1 AND state=0)"))
        .bind(slug).fetch_one(&mut **tx).await?;
    if referenced > 0 {
        return Err(sqlx::Error::Protocol(
            "A pending publication uses this space".into(),
        ));
    }
    Ok(())
}

/// Update cover references when a media file is moved/renamed.
pub async fn update_cover_refs(
    pool: &Pool,
    old_name: &str,
    new_name: &str,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(crate::sq("UPDATE spaces SET cover = $1 WHERE cover = $2"))
        .bind(new_name)
        .bind(old_name)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

pub async fn exists(pool: &Pool, slug: &str) -> Result<bool, sqlx::Error> {
    let row: (i64,) = sqlx::query_as(crate::sq("SELECT COUNT(*) FROM spaces WHERE slug = $1"))
        .bind(slug)
        .fetch_one(pool)
        .await?;
    Ok(row.0 > 0)
}

/// The ingested settings of a space whose `_space.toml` cannot be read or
/// parsed. Its intended visibility is unknown, so the space is private.
fn unreadable_space_file(
    path: &std::path::Path,
    slug: &str,
) -> (
    String,
    Option<String>,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    SpaceVisibility,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    eprintln!(
        "  warning: {}: cannot read the space settings; treating the space as private",
        path.display()
    );
    (
        slug.to_string(),
        None,
        None,
        "blog".into(),
        None,
        None,
        None,
        SpaceVisibility::Private,
        None,
        None,
        None,
    )
}

/// Ingest existing _space.toml and _category.toml files into DB on first boot.
/// Idempotent: skips spaces/categories that already exist in DB.
pub async fn ingest_from_filesystem(
    pool: &Pool,
    content_dir: &std::path::Path,
) -> Result<(usize, usize), sqlx::Error> {
    let mut spaces_added = 0usize;
    let mut cats_added = 0usize;

    if !content_dir.exists() {
        return Ok((0, 0));
    }

    let entries: Vec<_> = std::fs::read_dir(content_dir)
        .map(|rd| rd.filter_map(|e| e.ok()).collect())
        .unwrap_or_default();

    for entry in entries {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let slug = match path.file_name().and_then(|n| n.to_str()) {
            Some(s) if !s.starts_with('.') => s.to_string(),
            _ => continue,
        };

        // Skip if space already in DB
        if exists(pool, &slug).await? {
            continue;
        }

        // Try to load _space.toml
        let config_path = path.join("_space.toml");
        let (
            name,
            description,
            theme,
            space_type,
            layout,
            sections_json,
            cover,
            visibility,
            default_visibility,
            default_license,
            backend_name,
        ) = if config_path.exists() {
            if let Ok(content) = std::fs::read_to_string(&config_path) {
                if let Ok(cfg) = toml::from_str::<toml::Value>(&content) {
                    let t = cfg.as_table().cloned().unwrap_or_default();
                    let sections_json = t
                        .get("sections")
                        .and_then(|v| serde_json::to_string(v).ok());
                    (
                        t.get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or(&slug)
                            .to_string(),
                        t.get("description")
                            .and_then(|v| v.as_str())
                            .map(String::from),
                        t.get("theme").and_then(|v| v.as_str()).map(String::from),
                        t.get("space_type")
                            .and_then(|v| v.as_str())
                            .unwrap_or("blog")
                            .to_string(),
                        t.get("layout").and_then(|v| v.as_str()).map(String::from),
                        sections_json,
                        t.get("cover").and_then(|v| v.as_str()).map(String::from),
                        t.get("visibility").map_or(SpaceVisibility::Public, |v| {
                            let written = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
                            SpaceVisibility::from_stored_in(&written, &config_path.display())
                        }),
                        // Read like a post's visibility, since it becomes one.
                        t.get("default_visibility")
                            .and_then(|v| v.as_str())
                            .filter(|v| !v.is_empty())
                            .map(|v| PostVisibility::from_stored(v).as_str().to_string()),
                        t.get("default_license")
                            .and_then(|v| v.as_str())
                            .map(String::from),
                        t.get("backend_name")
                            .and_then(|v| v.as_str())
                            .map(String::from),
                    )
                } else {
                    unreadable_space_file(&config_path, &slug)
                }
            } else {
                unreadable_space_file(&config_path, &slug)
            }
        } else {
            (
                slug.clone(),
                None,
                None,
                "blog".into(),
                None,
                None,
                None,
                SpaceVisibility::Public,
                None,
                None,
                None,
            )
        };

        let row = SpaceRow {
            slug: slug.clone(),
            name,
            description,
            theme,
            space_type,
            layout,
            sections_json,
            cover,
            cover_remix_id: None,
            visibility,
            default_visibility,
            default_license,
            sort_order: 0,
            backend_name,
            git_remote: None,
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
        };
        insert(pool, &row).await?;
        spaces_added += 1;

        // Ingest categories
        let sub_entries: Vec<_> = std::fs::read_dir(&path)
            .map(|rd| rd.filter_map(|e| e.ok()).collect())
            .unwrap_or_default();

        for sub in sub_entries {
            let sub_path = sub.path();
            if !sub_path.is_dir() {
                continue;
            }
            let cat_slug = match sub_path.file_name().and_then(|n| n.to_str()) {
                Some(s) if !s.starts_with('.') && !s.starts_with('_') => s.to_string(),
                _ => continue,
            };

            if super::categories::exists(pool, &slug, &cat_slug).await? {
                continue;
            }

            let cat_config_path = sub_path.join("_category.toml");
            let (cat_name, cat_desc, cat_icon, cat_color) = if cat_config_path.exists() {
                if let Ok(content) = std::fs::read_to_string(&cat_config_path) {
                    if let Ok(cfg) = toml::from_str::<toml::Value>(&content) {
                        let t = cfg.as_table().cloned().unwrap_or_default();
                        (
                            t.get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or(&cat_slug)
                                .to_string(),
                            t.get("description")
                                .and_then(|v| v.as_str())
                                .map(String::from),
                            t.get("icon")
                                .and_then(|v| v.as_str())
                                .filter(|s| s.contains('.') && s.is_ascii())
                                .map(String::from),
                            t.get("color").and_then(|v| v.as_str()).map(String::from),
                        )
                    } else {
                        (cat_slug.clone(), None, None, None)
                    }
                } else {
                    (cat_slug.clone(), None, None, None)
                }
            } else {
                (cat_slug.clone(), None, None, None)
            };

            super::categories::insert(
                pool,
                &super::categories::CategoryRow {
                    space: slug.clone(),
                    slug: cat_slug,
                    name: cat_name,
                    description: cat_desc,
                    icon: cat_icon,
                    color: cat_color,
                    sort_order: 0,
                },
            )
            .await?;
            cats_added += 1;
        }
    }

    Ok((spaces_added, cats_added))
}

#[cfg(test)]
mod visibility_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;

    async fn setup() -> Pool {
        test_database().await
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
        assert_eq!(fetched.visibility, SpaceVisibility::Public);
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
        insert(&pool, &test_space("a-space", "Apple"))
            .await
            .unwrap();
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
        space.visibility = SpaceVisibility::Private;
        update(&pool, "blog", &space).await.unwrap();

        let fetched = get(&pool, "blog").await.unwrap().unwrap();
        assert_eq!(fetched.name, "New Name");
        assert_eq!(fetched.description.as_deref(), Some("Updated"));
        assert_eq!(fetched.visibility, SpaceVisibility::Private);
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

        let changed = update_cover_refs(&pool, "old-photo.jpg", "new-photo.jpg")
            .await
            .unwrap();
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

        let changed = update_cover_refs(&pool, "old-photo.jpg", "new-photo.jpg")
            .await
            .unwrap();
        assert_eq!(changed, 0);
    }

    #[tokio::test]
    async fn cover_video_round_trip() {
        let pool = setup().await;
        let mut space = test_space("blog", "Blog");
        space.cover = Some("poster.jpg".into());
        space.cover_video = Some("loop.webm".into());
        insert(&pool, &space).await.unwrap();

        let fetched = get(&pool, "blog").await.unwrap().unwrap();
        assert_eq!(fetched.cover.as_deref(), Some("poster.jpg"));
        assert_eq!(fetched.cover_video.as_deref(), Some("loop.webm"));

        // Clearing the video keeps the image poster.
        space.cover_video = None;
        update(&pool, "blog", &space).await.unwrap();
        let fetched = get(&pool, "blog").await.unwrap().unwrap();
        assert!(fetched.cover_video.is_none());
        assert_eq!(fetched.cover.as_deref(), Some("poster.jpg"));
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
        space.sections_json =
            Some(r#"[{"type":"post_grid"},{"type":"post_hero","sidebar_count":3}]"#.into());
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
    async fn ingest_from_filesystem_basic() {
        let pool = setup().await;
        let tmp = tempfile::TempDir::new().unwrap();
        let content = tmp.path();

        // Create a space directory with _space.toml
        let blog_dir = content.join("blog");
        std::fs::create_dir_all(&blog_dir).unwrap();
        std::fs::write(
            blog_dir.join("_space.toml"),
            "name = \"My Blog\"\nspace_type = \"blog\"\nvisibility = \"public\"\n",
        )
        .unwrap();

        // Create a category directory with _category.toml
        let cat_dir = blog_dir.join("tutorials");
        std::fs::create_dir_all(&cat_dir).unwrap();
        std::fs::write(
            cat_dir.join("_category.toml"),
            "name = \"Tutorials\"\nicon = \"tutorials.svg\"\ncolor = \"#6366f1\"\n",
        )
        .unwrap();

        let (spaces, cats) = ingest_from_filesystem(&pool, content).await.unwrap();
        assert_eq!(spaces, 1);
        assert_eq!(cats, 1);

        let space = get(&pool, "blog").await.unwrap().unwrap();
        assert_eq!(space.name, "My Blog");
        assert_eq!(space.space_type, "blog");

        let cat = crate::categories::get(&pool, "blog", "tutorials")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cat.name, "Tutorials");
        assert_eq!(cat.icon.as_deref(), Some("tutorials.svg"));
        assert_eq!(cat.color.as_deref(), Some("#6366f1"));
    }

    #[tokio::test]
    async fn ingest_idempotent() {
        let pool = setup().await;
        let tmp = tempfile::TempDir::new().unwrap();
        let content = tmp.path();

        let blog_dir = content.join("wiki");
        std::fs::create_dir_all(&blog_dir).unwrap();
        std::fs::write(blog_dir.join("_space.toml"), "name = \"Wiki\"\n").unwrap();

        let (s1, _) = ingest_from_filesystem(&pool, content).await.unwrap();
        assert_eq!(s1, 1);

        // Second call should skip existing
        let (s2, _) = ingest_from_filesystem(&pool, content).await.unwrap();
        assert_eq!(s2, 0);
    }

    #[tokio::test]
    async fn ingest_no_toml_uses_defaults() {
        let pool = setup().await;
        let tmp = tempfile::TempDir::new().unwrap();
        let content = tmp.path();

        // Space directory with NO _space.toml
        let dir = content.join("bare-space");
        std::fs::create_dir_all(&dir).unwrap();

        // Category directory with NO _category.toml
        let cat_dir = dir.join("general");
        std::fs::create_dir_all(&cat_dir).unwrap();

        let (spaces, cats) = ingest_from_filesystem(&pool, content).await.unwrap();
        assert_eq!(spaces, 1);
        assert_eq!(cats, 1);

        let space = get(&pool, "bare-space").await.unwrap().unwrap();
        assert_eq!(space.name, "bare-space"); // slug used as fallback name
        assert_eq!(space.space_type, "blog");
        assert_eq!(space.visibility, SpaceVisibility::Public);
    }

    /// `_space.toml` is written by hand and its default feeds new posts, so
    /// the default is read like a post's visibility: case does not matter and
    /// an unknown value is private. An empty value means no default.
    #[tokio::test]
    async fn ingest_reads_default_visibility_like_post_visibility() {
        let pool = setup().await;
        let tmp = tempfile::TempDir::new().unwrap();
        let content = tmp.path();
        for (slug, written) in [
            ("shouted", "UNLISTED"),
            ("members", "members"),
            ("empty", ""),
            ("exact", "public"),
        ] {
            let dir = content.join(slug);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("_space.toml"),
                format!("name = \"{slug}\"\ndefault_visibility = \"{written}\"\n"),
            )
            .unwrap();
        }

        ingest_from_filesystem(&pool, content).await.unwrap();

        for (slug, stored) in [
            ("shouted", Some("unlisted")),
            ("members", Some("private")),
            ("empty", None),
            ("exact", Some("public")),
        ] {
            let space = get(&pool, slug).await.unwrap().unwrap();
            assert_eq!(space.default_visibility.as_deref(), stored, "{slug}");
        }
    }

    #[tokio::test]
    async fn ingest_nonexistent_dir() {
        let pool = setup().await;
        let tmp = tempfile::TempDir::new().unwrap();
        let (s, c) = ingest_from_filesystem(&pool, &tmp.path().join("nope"))
            .await
            .unwrap();
        assert_eq!(s, 0);
        assert_eq!(c, 0);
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
        };
        insert(&pool, &space).await.unwrap();
        let fetched = get(&pool, "minimal").await.unwrap().unwrap();
        assert!(fetched.description.is_none());
        assert!(fetched.theme.is_none());
        assert!(fetched.layout.is_none());
        assert!(fetched.sections_json.is_none());
        assert!(fetched.cover.is_none());
        assert!(fetched.cover_video.is_none());
        assert!(fetched.git_remote.is_none());
    }

    #[tokio::test]
    async fn git_remote_round_trip() {
        let pool = setup().await;
        let mut space = test_space("blog", "Blog");
        space.git_remote = Some("public".into());
        insert(&pool, &space).await.unwrap();

        let fetched = get(&pool, "blog").await.unwrap().unwrap();
        assert_eq!(fetched.git_remote.as_deref(), Some("public"));
    }

    #[tokio::test]
    async fn git_remote_null_by_default() {
        let pool = setup().await;
        insert(&pool, &test_space("blog", "Blog")).await.unwrap();
        let fetched = get(&pool, "blog").await.unwrap().unwrap();
        assert!(fetched.git_remote.is_none());
    }

    #[tokio::test]
    async fn update_git_remote() {
        let pool = setup().await;
        let mut space = test_space("blog", "Blog");
        insert(&pool, &space).await.unwrap();

        space.git_remote = Some("public".into());
        update(&pool, "blog", &space).await.unwrap();
        let fetched = get(&pool, "blog").await.unwrap().unwrap();
        assert_eq!(fetched.git_remote.as_deref(), Some("public"));

        // Clear it
        space.git_remote = None;
        update(&pool, "blog", &space).await.unwrap();
        let fetched = get(&pool, "blog").await.unwrap().unwrap();
        assert!(fetched.git_remote.is_none());
    }

    /// The DB allows setting git_remote to a codename that doesn't exist
    /// in the git_remotes table (no FK constraint — by design, since deleting
    /// a codename just makes spaces fall back to local-only). Validation is
    /// enforced at the API handler level instead.
    #[tokio::test]
    async fn db_allows_orphaned_git_remote_reference() {
        let pool = setup().await;
        let mut space = test_space("blog", "Blog");
        space.git_remote = Some("ghost".into());
        // DB accepts this — handler must validate
        insert(&pool, &space).await.unwrap();
        let fetched = get(&pool, "blog").await.unwrap().unwrap();
        assert_eq!(fetched.git_remote.as_deref(), Some("ghost"));
    }
}
