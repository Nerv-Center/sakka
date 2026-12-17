use super::Pool;
use sakka_content::content::post_visibility::PostVisibility;
use sakka_content::content::space_visibility::SpaceVisibility;

pub mod authorized_create;
pub mod authorized_write;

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

const GET_SPACE_SQL: &str =
    "SELECT slug, name, description, theme, space_type, layout, sections_json,
                cover, cover_remix_id, visibility, default_visibility,
                default_license, sort_order, backend_name, git_remote, cover_video,
                card_label, accent_color, card_source, card_animation
         FROM spaces WHERE slug = $1";

pub async fn get(pool: &Pool, slug: &str) -> Result<Option<SpaceRow>, sqlx::Error> {
    sqlx::query_as::<_, SpaceRow>(crate::sq(GET_SPACE_SQL))
        .bind(slug)
        .fetch_optional(pool)
        .await
}

/// Load only the stored visibility of the named spaces. Missing spaces have
/// no entry, and each value uses the same decoding as a full space row.
pub async fn visibility_many(
    pool: &Pool,
    slugs: &[String],
) -> anyhow::Result<std::collections::HashMap<String, SpaceVisibility>> {
    let mut out = std::collections::HashMap::new();
    for chunk in slugs.chunks(500) {
        let placeholders: Vec<_> = (1..=chunk.len()).map(|i| format!("${i}")).collect();
        let raw = format!(
            "SELECT slug, visibility FROM spaces WHERE slug IN ({})",
            placeholders.join(", ")
        );
        let sql = crate::q(&raw);
        let mut query =
            sqlx::query_as::<_, (String, StoredSpaceVisibility)>(sqlx::AssertSqlSafe(sql));
        for slug in chunk {
            query = query.bind(slug);
        }
        for (slug, visibility) in query.fetch_all(pool).await? {
            out.insert(slug, visibility.into());
        }
    }
    Ok(out)
}

/// Read a space in a caller-owned transaction after its authority row is locked.
pub async fn get_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    slug: &str,
) -> Result<Option<SpaceRow>, sqlx::Error> {
    sqlx::query_as::<_, SpaceRow>(crate::sq(GET_SPACE_SQL))
        .bind(slug)
        .fetch_optional(&mut **tx)
        .await
}

pub async fn insert(pool: &Pool, row: &SpaceRow) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    insert_in(&mut tx, row).await?;
    tx.commit().await?;
    Ok(())
}

/// Insert a space and its durable address in a caller-owned transaction.
pub(crate) async fn insert_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    row: &SpaceRow,
) -> Result<(), sqlx::Error> {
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
    .execute(&mut **tx)
    .await?;
    crate::content_references::ensure(tx, "space", "", "", &row.slug).await?;
    Ok(())
}

pub async fn update(pool: &Pool, slug: &str, row: &SpaceRow) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    update_in(&mut tx, slug, row).await?;
    tx.commit().await?;
    Ok(())
}

/// Preserve space-row, portal, and publication invariants in a caller-owned
/// transaction so authorized HTTP writers can hold their actor lock to commit.
/// The caller must first lock the publication queue, before locking a space
/// row, to match Portal publication's queue-then-space order on PostgreSQL.
pub(crate) async fn update_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    slug: &str,
    row: &SpaceRow,
) -> Result<(), sqlx::Error> {
    let current: Option<(String, String)> = sqlx::query_as(crate::sq(
        "SELECT space_type, visibility FROM spaces WHERE slug=$1",
    ))
    .bind(slug)
    .fetch_optional(&mut **tx)
    .await?;
    if current
        .as_ref()
        .is_some_and(|(kind, _)| kind != &row.space_type)
    {
        check_portal_owner_change(tx, slug).await?;
        let published: i64 = sqlx::query_scalar(crate::sq(
            "SELECT COUNT(*) FROM space_portals WHERE space_slug=$1 AND published_json IS NOT NULL",
        ))
        .bind(slug)
        .fetch_one(&mut **tx)
        .await?;
        if published > 0 {
            return Err(sqlx::Error::Protocol(
                "A space with a published Portal must remain a blog".into(),
            ));
        }
        let owned:i64=sqlx::query_scalar(crate::sq("SELECT (SELECT COUNT(*) FROM space_pages WHERE space_slug=$1)+(SELECT COUNT(*) FROM space_navigation WHERE space_slug=$2)"))
            .bind(slug).bind(slug).fetch_one(&mut **tx).await?;
        if owned > 0 {
            return Err(sqlx::Error::Protocol(
                "A space with supporting pages or navigation must remain a blog".into(),
            ));
        }
    }
    if !row.visibility.is_readable_without_role()
        && let Some(owner) =
            crate::content_references::at_address(&mut **tx, "space", "", "", slug).await?
    {
        crate::content_dependencies::guard_delete(tx, &owner.key).await?;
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
    .execute(&mut **tx)
    .await?;
    if current.is_some_and(|(_, old_visibility)| {
        SpaceVisibility::from_stored(&old_visibility).is_readable_without_role()
            && !row.visibility.is_readable_without_role()
    }) {
        crate::build_revision::mark_privacy_change_in(tx).await?;
    }
    Ok(())
}

pub async fn delete(pool: &Pool, slug: &str) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    // A grant read locks the space before the permission row, so this does too.
    crate::grant_authority::lock_space(&mut tx, slug).await?;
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
    sqlx::query(crate::sq("DELETE FROM theme_assignments WHERE scope = $1"))
        .bind(format!("space.{slug}"))
        .execute(&mut *tx)
        .await?;
    crate::tag_lists::release_space_lists_in(&mut tx, slug).await?;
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
    // The space's theme assignment follows it. A row already under the new
    // slug belongs to no space (one deleted before delete removed its row)
    // and would otherwise theme the renamed space.
    let new_scope = format!("space.{new_slug}");
    sqlx::query(crate::sq("DELETE FROM theme_assignments WHERE scope = $1"))
        .bind(&new_scope)
        .execute(&mut *tx)
        .await?;
    sqlx::query(crate::sq(
        "UPDATE theme_assignments SET scope = $1 WHERE scope = $2",
    ))
    .bind(&new_scope)
    .bind(format!("space.{old_slug}"))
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

    // The directories and their TOML files are read off the runtime.
    let content = content_dir.to_path_buf();
    let scanned = tokio::task::spawn_blocking(move || scan_content(&content))
        .await
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic.into_panic()));

    for space in scanned {
        let slug = space.slug;

        // Skip if space already in DB
        if exists(pool, &slug).await? {
            continue;
        }

        // Try to load _space.toml
        let config_path = space.dir.join("_space.toml");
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
        ) = if let Some(read) = space.config {
            if let Some(content) = read {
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
        for (cat_slug, cat_config) in space.categories {
            if super::categories::exists(pool, &slug, &cat_slug).await? {
                continue;
            }

            let (cat_name, cat_desc, cat_icon, cat_color) = if let Some(Some(content)) = cat_config
                && let Ok(cfg) = toml::from_str::<toml::Value>(&content)
            {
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

/// A space directory found by [`scan_content`]. A TOML file is `None` when
/// absent and `Some(None)` when present but unreadable.
struct ScannedSpace {
    slug: String,
    dir: std::path::PathBuf,
    config: Option<Option<String>>,
    categories: Vec<(String, Option<Option<String>>)>,
}

/// Each space directory under `content_dir` with its `_space.toml` and its
/// category directories with their `_category.toml`, in directory order.
fn scan_content(content_dir: &std::path::Path) -> Vec<ScannedSpace> {
    let read = |path: std::path::PathBuf| path.exists().then(|| std::fs::read_to_string(path).ok());
    let dirs = |dir: &std::path::Path| -> Vec<std::path::PathBuf> {
        std::fs::read_dir(dir)
            .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).collect())
            .unwrap_or_default()
    };
    if !content_dir.exists() {
        return Vec::new();
    }
    let mut spaces = Vec::new();
    for path in dirs(content_dir) {
        if !path.is_dir() {
            continue;
        }
        let slug = match path.file_name().and_then(|n| n.to_str()) {
            Some(s) if !s.starts_with('.') => s.to_string(),
            _ => continue,
        };
        let mut categories = Vec::new();
        for sub_path in dirs(&path) {
            if !sub_path.is_dir() {
                continue;
            }
            let cat_slug = match sub_path.file_name().and_then(|n| n.to_str()) {
                Some(s) if !s.starts_with('.') && !s.starts_with('_') => s.to_string(),
                _ => continue,
            };
            categories.push((cat_slug, read(sub_path.join("_category.toml"))));
        }
        let config = read(path.join("_space.toml"));
        spaces.push(ScannedSpace {
            slug,
            dir: path,
            config,
            categories,
        });
    }
    spaces
}

#[cfg(test)]
mod visibility_tests;

#[cfg(test)]
mod tests;
