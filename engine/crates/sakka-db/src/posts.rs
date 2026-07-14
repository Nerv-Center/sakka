use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::SystemTime;

use anyhow::Result;
use super::{Pool, q};

use sakka_content::content::frontmatter::parse_frontmatter;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PostRow {
    pub space: String,
    pub category: String,
    pub slug: String,
    pub title: String,
    pub date: String,
    pub summary: Option<String>,
    pub draft: bool,
    pub sticky: bool,
    pub visibility: String,
    pub publish_at: Option<String>,
    pub content_type: String,
    /// Wiki hierarchy: category of the parent page (same space). NULL = top-level.
    pub parent_category: Option<String>,
    /// Wiki hierarchy: slug of the parent page (within parent_category). NULL = top-level.
    pub parent_slug: Option<String>,
    /// JSON-encoded `Vec<String>`.
    pub tags: String,
    pub file_mtime: i64,
    /// The user_id of the account that first created this post via the API.
    /// `None` for posts created before auth was wired or synced from disk.
    pub author_id: Option<i64>,
    /// Content license (e.g. "CC-BY-4.0"). `None` = use site default.
    pub license: Option<String>,
    /// Cover image filename from media library (for og:image background).
    pub cover: Option<String>,
}

pub async fn upsert(pool: &Pool, row: &PostRow) -> Result<()> {
    // Use ON CONFLICT DO UPDATE (not INSERT OR REPLACE) so that the AFTER UPDATE
    // trigger fires on existing rows, keeping the FTS5 index in sync.
    // INSERT OR REPLACE fires a DELETE + INSERT internally, but SQLite suppresses
    // AFTER DELETE triggers during REPLACE conflict resolution unless
    // recursive_triggers is enabled — causing stale FTS entries.
    //
    // author_id is included in INSERT but intentionally excluded from the
    // ON CONFLICT UPDATE clause — the original author must be preserved on edits.
    sqlx::query(
        crate::sq("INSERT INTO posts
         (space, category, slug, title, date, summary, draft, sticky,
          visibility, publish_at, content_type, parent_category, parent_slug, tags, file_mtime, author_id, license, cover)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18)
         ON CONFLICT(space, category, slug) DO UPDATE SET
           title           = excluded.title,
           date            = excluded.date,
           summary         = excluded.summary,
           draft           = excluded.draft,
           sticky          = excluded.sticky,
           visibility      = excluded.visibility,
           publish_at      = excluded.publish_at,
           content_type    = excluded.content_type,
           parent_category = excluded.parent_category,
           parent_slug     = excluded.parent_slug,
           tags            = excluded.tags,
           file_mtime      = excluded.file_mtime,
           license         = excluded.license,
           cover           = excluded.cover"),
    )
    .bind(&row.space)
    .bind(&row.category)
    .bind(&row.slug)
    .bind(&row.title)
    .bind(&row.date)
    .bind(&row.summary)
    .bind(row.draft as i64)
    .bind(row.sticky as i64)
    .bind(&row.visibility)
    .bind(&row.publish_at)
    .bind(&row.content_type)
    .bind(&row.parent_category)
    .bind(&row.parent_slug)
    .bind({
        #[cfg(feature = "sqlite")]
        { &row.tags }
        #[cfg(feature = "postgres")]
        { serde_json::from_str::<Vec<String>>(&row.tags).unwrap_or_default() }
    })
    .bind(row.file_mtime)
    .bind(row.author_id)
    .bind(&row.license)
    .bind(&row.cover)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn delete(pool: &Pool, space: &str, category: &str, slug: &str) -> Result<()> {
    sqlx::query(crate::sq("DELETE FROM posts WHERE space = $1 AND category = $2 AND slug = $3"))
        .bind(space)
        .bind(category)
        .bind(slug)
        .execute(pool)
        .await?;

    Ok(())
}

/// Update the category slug for all posts in a space when a category is renamed.
pub async fn rename_category(pool: &Pool, space: &str, old_cat: &str, new_cat: &str) -> Result<u64> {
    let result = sqlx::query(
        crate::sq("UPDATE posts SET category = $1 WHERE space = $2 AND category = $3")
    )
        .bind(new_cat)
        .bind(space)
        .bind(old_cat)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

/// Move all posts from one space/category to another space/category.
pub async fn move_category_posts(pool: &Pool, from_space: &str, from_cat: &str, to_space: &str, to_cat: &str) -> Result<u64> {
    let result = sqlx::query(
        crate::sq("UPDATE posts SET space = $1, category = $2 WHERE space = $3 AND category = $4")
    )
        .bind(to_space)
        .bind(to_cat)
        .bind(from_space)
        .bind(from_cat)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

pub async fn list_all(pool: &Pool, limit: i64, offset: i64) -> Result<Vec<PostRow>> {
    let rows = sqlx::query_as::<_, PostRow>(
        crate::sq("SELECT * FROM posts ORDER BY date DESC LIMIT $1 OFFSET $2"),
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    Ok(rows)
}

/// List publicly accessible posts: non-draft, public posts in non-private
/// spaces only. Unlisted posts are URL-only and omitted from this feed. Used
/// by the unauthenticated `GET /posts` feed.
pub async fn list_public(pool: &Pool, limit: i64, offset: i64) -> Result<Vec<PostRow>> {
    let rows = sqlx::query_as::<_, PostRow>(
        crate::sq("SELECT p.* FROM posts p
            JOIN spaces s ON s.slug = p.space
            WHERE p.draft = FALSE
              AND p.visibility != 'private'
              AND p.visibility != 'unlisted'
              AND s.visibility != 'private'
            ORDER BY p.date DESC
            LIMIT $1 OFFSET $2"),
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    Ok(rows)
}

/// List every post in a single space — drafts and private posts included —
/// ordered by `date` DESC. Unlike [`list_public`], this applies no visibility
/// filter: it is the raw per-space candidate set for the authenticated
/// management surface. The caller is responsible for the space-read gate and
/// for filtering the rows through per-post RBAC (`readable_post_keys_in_space`)
/// before returning them, so drafts/private posts the caller may not see are
/// dropped at the API layer.
pub async fn list_in_space(
    pool: &Pool,
    space: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<PostRow>> {
    let rows = sqlx::query_as::<_, PostRow>(
        crate::sq("SELECT * FROM posts
            WHERE space = $1
            ORDER BY date DESC
            LIMIT $2 OFFSET $3"),
    )
    .bind(space)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    Ok(rows)
}

/// Returns the `author_id` stored for a post (the user who first created it).
/// Returns `None` either when the post doesn't exist or when no author was
/// recorded (legacy content created before auth was wired).
pub async fn find_author_id(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<i64>> {
    let row: Option<(Option<i64>,)> = sqlx::query_as(
        crate::sq("SELECT author_id FROM posts WHERE space = $1 AND category = $2 AND slug = $3"),
    )
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_optional(pool)
    .await?;

    Ok(row.and_then(|(id,)| id))
}

/// Batch sibling of [`find_author_id`].  Given a set of `(space, category,
/// slug)` keys, returns a map from each key that **exists and has a recorded
/// author** to its `author_id`.  Keys that are missing or whose `author_id`
/// is NULL are simply absent from the map — callers treat absence as `None`,
/// matching `find_author_id`'s semantics (which collapses "row missing" and
/// "author NULL" into `None`).
///
/// Replaces an N-query loop (`find_author_id` per post) with one query per
/// 300-key chunk.  Chunking keeps the bind count (3 per key) well under
/// SQLite's default 999-variable statement ceiling.
pub async fn find_author_ids(
    pool: &Pool,
    keys: &[(String, String, String)],
) -> Result<std::collections::HashMap<(String, String, String), i64>> {
    use std::collections::HashMap;
    let mut out: HashMap<(String, String, String), i64> = HashMap::new();
    if keys.is_empty() {
        return Ok(out);
    }
    for chunk in keys.chunks(300) {
        // Portable across SQLite and PostgreSQL: an OR of fully-qualified PK
        // equalities (each hits the posts primary key) rather than row-value
        // `IN`, whose multi-column list form SQLite does not accept.
        let mut clauses = Vec::with_capacity(chunk.len());
        let mut n = 0;
        for _ in chunk {
            clauses.push(format!(
                "(space = ${} AND category = ${} AND slug = ${})",
                n + 1,
                n + 2,
                n + 3,
            ));
            n += 3;
        }
        let raw = format!(
            "SELECT space, category, slug, author_id FROM posts WHERE {}",
            clauses.join(" OR "),
        );
        let sql = q(&raw);
        let mut query =
            sqlx::query_as::<_, (String, String, String, Option<i64>)>(sqlx::AssertSqlSafe(sql));
        for (space, category, slug) in chunk {
            query = query.bind(space).bind(category).bind(slug);
        }
        for (space, category, slug, author) in query.fetch_all(pool).await? {
            if let Some(id) = author {
                out.insert((space, category, slug), id);
            }
        }
    }
    Ok(out)
}

/// Look up a post's title by `(space, category, slug)`.  Returns `Ok(None)`
/// when no row matches (e.g. post was deleted between contributor list
/// build and title lookup).
pub async fn find_title(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<String>> {
    let row: Option<(String,)> = sqlx::query_as(
        crate::sq("SELECT title FROM posts WHERE space = $1 AND category = $2 AND slug = $3"),
    )
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| r.0))
}

/// Batch sibling of [`find_title`].  Given a set of `(space, category, slug)`
/// keys, returns a map from each existing key to its post title.  Missing keys
/// are absent from the map (callers fall back as they see fit).  Replaces an
/// N-query loop (`find_title` per post) with one query per 300-key chunk; the
/// 3-binds-per-key chunking keeps the statement under SQLite's variable ceiling.
pub async fn find_titles(
    pool: &Pool,
    keys: &[(String, String, String)],
) -> Result<std::collections::HashMap<(String, String, String), String>> {
    use std::collections::HashMap;
    let mut out: HashMap<(String, String, String), String> = HashMap::new();
    if keys.is_empty() {
        return Ok(out);
    }
    for chunk in keys.chunks(300) {
        let mut clauses = Vec::with_capacity(chunk.len());
        let mut n = 0;
        for _ in chunk {
            clauses.push(format!(
                "(space = ${} AND category = ${} AND slug = ${})",
                n + 1,
                n + 2,
                n + 3,
            ));
            n += 3;
        }
        let raw = format!(
            "SELECT space, category, slug, title FROM posts WHERE {}",
            clauses.join(" OR "),
        );
        let sql = q(&raw);
        let mut query =
            sqlx::query_as::<_, (String, String, String, String)>(sqlx::AssertSqlSafe(sql));
        for (space, category, slug) in chunk {
            query = query.bind(space).bind(category).bind(slug);
        }
        for (space, category, slug, title) in query.fetch_all(pool).await? {
            out.insert((space, category, slug), title);
        }
    }
    Ok(out)
}

/// Slim post-row projection containing only the fields the API layer needs
/// for RBAC decisions (visibility + draft + author_id).
#[derive(Debug, Clone)]
pub struct PostMetaRow {
    pub visibility: String,
    pub draft:      bool,
    pub author_id:  Option<i64>,
}

/// Look up the RBAC-relevant metadata for a post.  Returns `Ok(None)` when
/// no row matches.  Used by handlers (e.g. the user-profile endpoint) that
/// need to project a contributor row onto `access::PostMeta` without paying
/// the cost of fetching the full `PostRow`.
pub async fn find_post_metadata(
    pool:     &Pool,
    space:    &str,
    category: &str,
    slug:     &str,
) -> Result<Option<PostMetaRow>> {
    // draft is stored as INTEGER (0/1) in both SQLite and PostgreSQL — see
    // 0001_posts.sql in both migration trees.  Decode as i64 and convert
    // to bool here for a portable tuple-style read.
    let row: Option<(String, i64, Option<i64>)> = sqlx::query_as(
        crate::sq("SELECT visibility, draft, author_id FROM posts
             WHERE space = $1 AND category = $2 AND slug = $3"),
    )
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|(v, d, a)| PostMetaRow {
        visibility: v,
        draft:      d != 0,
        author_id:  a,
    }))
}

/// Batch sibling of [`find_post_metadata`].  Returns a map from each existing
/// `(space, category, slug)` key to its RBAC metadata.  Missing keys are absent
/// (callers skip them, matching `find_post_metadata` returning `None`).
/// Replaces an N-query loop (`find_post_metadata` per post) with one query per
/// 300-key chunk.
pub async fn find_post_metadata_many(
    pool: &Pool,
    keys: &[(String, String, String)],
) -> Result<std::collections::HashMap<(String, String, String), PostMetaRow>> {
    use std::collections::HashMap;
    let mut out: HashMap<(String, String, String), PostMetaRow> = HashMap::new();
    if keys.is_empty() {
        return Ok(out);
    }
    for chunk in keys.chunks(300) {
        let mut clauses = Vec::with_capacity(chunk.len());
        let mut n = 0;
        for _ in chunk {
            clauses.push(format!(
                "(space = ${} AND category = ${} AND slug = ${})",
                n + 1,
                n + 2,
                n + 3,
            ));
            n += 3;
        }
        let raw = format!(
            "SELECT space, category, slug, visibility, draft, author_id FROM posts WHERE {}",
            clauses.join(" OR "),
        );
        let sql = q(&raw);
        let mut query = sqlx::query_as::<
            _,
            (String, String, String, String, i64, Option<i64>),
        >(sqlx::AssertSqlSafe(sql));
        for (space, category, slug) in chunk {
            query = query.bind(space).bind(category).bind(slug);
        }
        for (space, category, slug, visibility, draft, author_id) in query.fetch_all(pool).await? {
            out.insert(
                (space, category, slug),
                PostMetaRow { visibility, draft: draft != 0, author_id },
            );
        }
    }
    Ok(out)
}

/// Returns `(tag, count)` pairs sorted alphabetically by tag name.
pub async fn list_tags(pool: &Pool) -> Result<Vec<(String, i64)>> {
    #[cfg(feature = "sqlite")]
    let sql = q("SELECT value, COUNT(*) as cnt \
                 FROM posts, json_each(posts.tags) \
                 GROUP BY value \
                 ORDER BY value");

    #[cfg(feature = "postgres")]
    let sql = q("SELECT t.tag, COUNT(*) as cnt \
                 FROM posts, unnest(posts.tags) AS t(tag) \
                 GROUP BY t.tag \
                 ORDER BY t.tag");

    let rows: Vec<(String, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_all(pool)
        .await?;
    Ok(rows)
}

/// Like `list_tags` but restricted to publicly visible posts/spaces.
/// Excludes posts in private spaces or with `visibility = 'private'`.
/// Uses LEFT JOIN so posts whose space has no DB row (disk-only spaces
/// not yet registered) are treated as non-private (fail-open for tags,
/// since no space row means it can't be private).
/// Used by the unauthenticated `GET /tags` endpoint.
pub async fn list_tags_public(pool: &Pool) -> Result<Vec<(String, i64)>> {
    #[cfg(feature = "sqlite")]
    let sql = q("SELECT t.value, COUNT(*) as cnt \
                 FROM posts p \
                 LEFT JOIN spaces s ON s.slug = p.space, \
                      json_each(p.tags) AS t \
                 WHERE p.visibility != 'private' \
                   AND p.draft = FALSE \
                   AND (s.visibility IS NULL OR s.visibility != 'private') \
                 GROUP BY t.value \
                 ORDER BY t.value");

    #[cfg(feature = "postgres")]
    let sql = q("SELECT t.tag, COUNT(*) as cnt \
                 FROM posts p \
                 LEFT JOIN spaces s ON s.slug = p.space, \
                      unnest(p.tags) AS t(tag) \
                 WHERE p.visibility != 'private' \
                   AND p.draft = FALSE \
                   AND (s.visibility IS NULL OR s.visibility != 'private') \
                 GROUP BY t.tag \
                 ORDER BY t.tag");

    let rows: Vec<(String, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_all(pool)
        .await?;
    Ok(rows)
}

/// Read the codename mirror repo's history for one post's `.typ` file and
/// upsert one `post_contributors` row per non-Sakka identity that appears.
/// Errors are logged and swallowed — contributor reconciliation must not
/// abort the broader sync.
async fn reconcile_contributors_from_git(
    pool:         &Pool,
    project_dir:  &Path,
    codename:     &str,
    space:        &str,
    category:     &str,
    slug:         &str,
) {
    let repo_path = project_dir.join(".repos").join(codename);
    let rel = format!("{}/{}/{}.typ", space, category, slug);
    let commits = match sakka_git::log_for_path(&repo_path, &rel) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("log_for_path failed for {}/{}/{} in repo {}: {}",
                      space, category, slug, codename, e);
            return;
        }
    };
    if commits.is_empty() {
        return;
    }

    // Aggregate per identity.  Sakka-mediated commits all carry the
    // `sakka@localhost` author email — skip them; the web handler writes
    // those rows directly with the correct local user_id.
    struct ContribAgg {
        first_seen:   i64,
        last_seen:    i64,
        count:        i64,
        display_name: Option<String>,
    }
    let mut by_identity: HashMap<String, ContribAgg> = HashMap::new();
    for c in commits {
        if c.email == "sakka@localhost" { continue; }
        let entry = by_identity.entry(c.email.clone()).or_insert(ContribAgg {
            first_seen:   c.timestamp,
            last_seen:    c.timestamp,
            count:        0,
            display_name: None,
        });
        if c.timestamp < entry.first_seen { entry.first_seen = c.timestamp; }
        if c.timestamp > entry.last_seen  { entry.last_seen  = c.timestamp; }
        entry.count += 1;
        if entry.display_name.is_none() && !c.author_name.is_empty() {
            entry.display_name = Some(c.author_name.clone());
        }
    }

    for (identity, agg) in by_identity {
        if let Err(e) = crate::post_contributors::record_edit_from_git(
            pool, space, category, slug,
            &identity, agg.display_name.as_deref(),
            agg.first_seen, agg.last_seen, agg.count,
        ).await {
            eprintln!("post_contributors write failed for {}/{}/{} identity={}: {}",
                      space, category, slug, identity, e);
        }
    }
}

/// Walk `content_dir`, upsert changed posts, delete removed posts.
///
/// Files unchanged since the last sync (same `file_mtime`) are skipped.
pub async fn sync_from_dir(pool: &Pool, content_dir: &Path) -> Result<()> {
    if !content_dir.exists() {
        return Ok(());
    }

    // Collect (space, category, slug, path) for all .typ files on disk.
    let mut on_disk: Vec<(String, String, String, std::path::PathBuf)> = Vec::new();

    for sp_entry in std::fs::read_dir(content_dir)? {
        let sp_entry = sp_entry?;
        let sp_path = sp_entry.path();
        if !sp_path.is_dir() {
            continue;
        }
        let space = match sp_path.file_name().and_then(|n| n.to_str()) {
            Some(s) if !s.starts_with('.') => s.to_string(),
            _ => continue,
        };

        for cat_entry in std::fs::read_dir(&sp_path)? {
            let cat_entry = cat_entry?;
            let cat_path = cat_entry.path();
            if !cat_path.is_dir() {
                continue;
            }
            let category = match cat_path.file_name().and_then(|n| n.to_str()) {
                Some(s) if !s.starts_with('.') && !s.starts_with('_') => s.to_string(),
                _ => continue,
            };

            for file_entry in std::fs::read_dir(&cat_path)? {
                let file_entry = file_entry?;
                let path = file_entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("typ") {
                    continue;
                }
                let slug = match path.file_stem().and_then(|n| n.to_str()) {
                    Some(s) => s.to_string(),
                    None => continue,
                };
                on_disk.push((space.clone(), category.clone(), slug, path));
            }
        }
    }

    // Fetch all current DB mtimes in a single query.
    let db_mtimes: HashMap<(String, String, String), i64> = {
        let rows: Vec<(String, String, String, i64)> = sqlx::query_as(
            crate::sq("SELECT space, category, slug, file_mtime FROM posts"),
        )
        .fetch_all(pool)
        .await?;

        rows.into_iter()
            .map(|(sp, cat, sl, mt)| ((sp, cat, sl), mt))
            .collect()
    };

    // Precompute space → codename lookup so we can find each post's git mirror
    // without an N+1 query inside the loop.
    let space_codenames: HashMap<String, Option<String>> = {
        let rows: Vec<(String, Option<String>)> = sqlx::query_as(
            crate::sq("SELECT slug, git_remote FROM spaces"),
        )
        .fetch_all(pool)
        .await?;
        rows.into_iter().collect()
    };

    // Upsert any file whose mtime differs from the DB.
    for (space, category, slug, path) in &on_disk {
        let mtime = file_mtime_ms(path)?;
        let key = (space.clone(), category.clone(), slug.clone());

        if db_mtimes.get(&key) == Some(&mtime) {
            continue; // unchanged, skip
        }

        let raw = match std::fs::read_to_string(path) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let (fm, _) = match parse_frontmatter(&raw) {
            Ok(r) => r,
            Err(_) => continue,
        };

        let row = PostRow {
            space: space.clone(),
            category: category.clone(),
            slug: slug.clone(),
            title: fm.title,
            date: fm.date,
            summary: fm.summary,
            draft: fm.draft,
            sticky: fm.sticky,
            visibility: fm.visibility,
            publish_at: fm.publish_at,
            content_type: fm.content_type,
            parent_category: fm.parent_category,
            parent_slug: fm.parent_slug,
            tags: serde_json::to_string(&fm.tags).unwrap_or_else(|_| "[]".to_string()),
            license: fm.license,
            cover: fm.cover,
            file_mtime: mtime,
            author_id: None, // filesystem sync has no user context
        };

        upsert(pool, &row).await?;

        // Reconcile wiki contributors from git history.  Local-only spaces
        // (no codename) have no git mirror, so they skip this step — web
        // edits write rows directly via the API handler.
        if let Some(project_dir) = content_dir.parent()
            && let Some(Some(codename)) = space_codenames.get(space)
        {
            reconcile_contributors_from_git(
                pool, project_dir, codename, space, category, slug,
            ).await;
        }
    }

    // Delete DB rows for slugs no longer on disk.
    let on_disk_keys: HashSet<(String, String, String)> = on_disk
        .iter()
        .map(|(sp, cat, sl, _)| (sp.clone(), cat.clone(), sl.clone()))
        .collect();

    for key in db_mtimes.keys() {
        if !on_disk_keys.contains(key) {
            delete(pool, &key.0, &key.1, &key.2).await?;
        }
    }

    Ok(())
}

/// Return the file's last-modified time as Unix milliseconds.
pub fn file_mtime_ms(path: &Path) -> Result<i64> {
    let meta = std::fs::metadata(path)?;
    let mtime = meta.modified()?;
    let ms = mtime
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    Ok(ms)
}

/// Build a `PostRow` from a `Frontmatter` and the path it was written to.
///
/// `author_id` should be `Some(user.id)` when called from a post-create
/// handler so that ownership is recorded.  Pass `None` for filesystem syncs
/// and post-update paths (the upsert preserves the original author on update).
pub fn row_from_fm(
    space: &str,
    category: &str,
    slug: &str,
    fm: &sakka_content::content::frontmatter::Frontmatter,
    path: &Path,
    author_id: Option<i64>,
) -> PostRow {
    PostRow {
        space: space.to_string(),
        category: category.to_string(),
        slug: slug.to_string(),
        title: fm.title.clone(),
        date: fm.date.clone(),
        summary: fm.summary.clone(),
        draft: fm.draft,
        sticky: fm.sticky,
        visibility: fm.visibility.clone(),
        publish_at: fm.publish_at.clone(),
        content_type: fm.content_type.clone(),
        parent_category: fm.parent_category.clone(),
        parent_slug: fm.parent_slug.clone(),
        tags: serde_json::to_string(&fm.tags).unwrap_or_else(|_| "[]".to_string()),
        license: fm.license.clone(),
        cover: fm.cover.clone(),
        file_mtime: file_mtime_ms(path).unwrap_or(0),
        author_id,
    }
}

/// Walk the parent chain for a post, root → self, returning each (category, slug).
///
/// Hard-capped at 32 hops to defend against cycles or malformed data. If a
/// parent reference points at a post that doesn't exist, the walk terminates
/// (no error — the caller is responsible for whatever that means in context).
/// Non-existent nodes are NOT included in the chain.
///
/// Used for breadcrumb derivation (server-side, e.g. for the future static-
/// renderer) and cycle detection during POST/PUT validation.
///
/// If the starting post itself doesn't exist, returns an empty vec.
pub async fn walk_ancestors(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Vec<(String, String)>> {
    const MAX_HOPS: usize = 32;
    let mut chain: Vec<(String, String)> = Vec::new();
    let mut current = Some((category.to_string(), slug.to_string()));

    while let Some((cat, sl)) = current.take() {
        // Fetch this node's row. If the row doesn't exist (dangling pointer),
        // terminate — don't include the missing node in the chain.
        let row = sqlx::query_as::<_, (Option<String>, Option<String>)>(
            crate::sq("SELECT parent_category, parent_slug
                  FROM posts
                 WHERE space = $1 AND category = $2 AND slug = $3"),
        )
        .bind(space)
        .bind(&cat)
        .bind(&sl)
        .fetch_optional(pool)
        .await?;

        match row {
            None => break, // node doesn't exist → stop without pushing it
            Some((parent_cat, parent_sl)) => {
                chain.push((cat, sl));
                if chain.len() >= MAX_HOPS {
                    break;
                }
                current = match (parent_cat, parent_sl) {
                    (Some(pc), Some(ps)) => Some((pc, ps)),
                    _ => None, // top-level post → end of walk
                };
            }
        }
    }

    // chain is currently self → root; flip to root → self for callers that
    // want breadcrumb order. (Cycle case may include up to MAX_HOPS entries
    // before the cap fires, but we never loop infinitely.)
    chain.reverse();
    Ok(chain)
}

/// Return the direct children of (space, parent_category, parent_slug).
///
/// Used by the tree navigator's server-side counterpart and future federation
/// routes. The frontend derives this client-side from the posts cache for
/// phase 2 — this helper exists for parity and future consumers.
pub async fn children_of(
    pool: &Pool,
    space: &str,
    parent_category: &str,
    parent_slug: &str,
) -> Result<Vec<PostRow>> {
    let rows = sqlx::query_as::<_, PostRow>(
        crate::sq("SELECT * FROM posts
             WHERE space = $1
               AND parent_category = $2
               AND parent_slug = $3"),
    )
    .bind(space)
    .bind(parent_category)
    .bind(parent_slug)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Update children's `parent_slug` after a parent's slug has been renamed.
/// Call immediately after the parent's UPDATE statement to keep child
/// references in sync. NOT transactional with the parent rename — the two
/// statements run as separate auto-commits, so a process crash between them
/// would leave children with a dangling `parent_slug` until `sync_from_dir`
/// reconciles from on-disk frontmatter. This narrow window is acceptable
/// for now; if data integrity becomes critical, change the signature to
/// accept `impl sqlx::Executor<'_>` and have the caller wrap both
/// statements in a transaction.
pub async fn cascade_slug_rename(
    pool: &Pool,
    space: &str,
    category: &str,
    old_slug: &str,
    new_slug: &str,
) -> Result<()> {
    sqlx::query(
        crate::sq("UPDATE posts
              SET parent_slug = $1
            WHERE space = $2
              AND parent_category = $3
              AND parent_slug = $4"),
    )
    .bind(new_slug)
    .bind(space)
    .bind(category)
    .bind(old_slug)
    .execute(pool)
    .await?;
    Ok(())
}

/// Orphan all direct children of a post — set their `parent_category` and
/// `parent_slug` to NULL so they become top-level pages.
///
/// Used when a parent is hard-deleted (purged from trash). Soft-trash does
/// NOT call this: trashed parents preserve refs so a restore re-attaches the
/// subtree automatically.
pub async fn orphan_children(
    pool: &Pool,
    space: &str,
    parent_category: &str,
    parent_slug: &str,
) -> Result<()> {
    sqlx::query(
        crate::sq("UPDATE posts
              SET parent_category = NULL,
                  parent_slug     = NULL
            WHERE space = $1
              AND parent_category = $2
              AND parent_slug = $3"),
    )
    .bind(space)
    .bind(parent_category)
    .bind(parent_slug)
    .execute(pool)
    .await?;
    Ok(())
}

/// Update `parent_category` for all posts in `space` whose parent_category
/// matches `old_category`. Called when a category itself is renamed —
/// without this, cross-category parent references would dangle. NOT
/// transactional with the category rename (same caveat as
/// cascade_slug_rename — see its docstring for details).
pub async fn cascade_category_rename(
    pool: &Pool,
    space: &str,
    old_category: &str,
    new_category: &str,
) -> Result<()> {
    sqlx::query(
        crate::sq("UPDATE posts
              SET parent_category = $1
            WHERE space = $2
              AND parent_category = $3"),
    )
    .bind(new_category)
    .bind(space)
    .bind(old_category)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;
    use tempfile::TempDir;

    fn write_post(dir: &std::path::Path, space: &str, category: &str, slug: &str, title: &str) {
        let cat_dir = dir.join("content").join(space).join(category);
        std::fs::create_dir_all(&cat_dir).unwrap();
        let content = format!(
            "---\ntitle = \"{}\"\ndate = \"2026-01-01\"\n---\n\nBody.\n",
            title
        );
        std::fs::write(cat_dir.join(format!("{}.typ", slug)), content).unwrap();
    }

    #[tokio::test]
    async fn test_upsert_and_list() {
        let pool = init_in_memory().await.unwrap();

        let row_a = PostRow {
            space: "blog".to_string(),
            category: "general".to_string(),
            slug: "hello".to_string(),
            title: "Hello".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 1000,
            author_id: None,
            license: None,
            cover: None,
        };
        let row_b = PostRow {
            slug: "world".to_string(),
            title: "World".to_string(),
            date: "2026-02-01".to_string(),
            file_mtime: 2000,
            ..row_a.clone()
        };

        upsert(&pool, &row_a).await.unwrap();
        upsert(&pool, &row_b).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows.len(), 2);
        // Ordered by date DESC
        assert_eq!(rows[0].slug, "world");
        assert_eq!(rows[1].slug, "hello");
    }

    #[tokio::test]
    async fn test_delete_removes_row() {
        let pool = init_in_memory().await.unwrap();

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "x".to_string(),
            title: "X".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 1,
            author_id: None,
            license: None,
            cover: None,
        };

        upsert(&pool, &row).await.unwrap();
        assert_eq!(list_all(&pool, 1000, 0).await.unwrap().len(), 1);

        delete(&pool, "s", "c", "x").await.unwrap();
        assert!(list_all(&pool, 1000, 0).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn test_sync_from_dir() {
        let tmp = TempDir::new().unwrap();
        let pool = init_in_memory().await.unwrap();

        write_post(tmp.path(), "blog", "posts", "alpha", "Alpha Post");
        write_post(tmp.path(), "blog", "posts", "beta", "Beta Post");

        let content_dir = tmp.path().join("content");
        sync_from_dir(&pool, &content_dir).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows.len(), 2);
        let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
        assert!(titles.contains(&"Alpha Post"));
        assert!(titles.contains(&"Beta Post"));
    }

    #[tokio::test]
    async fn test_sync_deletes_removed_files() {
        let tmp = TempDir::new().unwrap();
        let pool = init_in_memory().await.unwrap();

        write_post(tmp.path(), "blog", "posts", "keep", "Keep");
        write_post(tmp.path(), "blog", "posts", "gone", "Gone");

        let content_dir = tmp.path().join("content");
        sync_from_dir(&pool, &content_dir).await.unwrap();
        assert_eq!(list_all(&pool, 1000, 0).await.unwrap().len(), 2);

        // Remove one file
        std::fs::remove_file(
            tmp.path().join("content/blog/posts/gone.typ"),
        )
        .unwrap();
        sync_from_dir(&pool, &content_dir).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].slug, "keep");
    }

    #[tokio::test]
    async fn test_list_tags() {
        let pool = init_in_memory().await.unwrap();

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "p".to_string(),
            title: "P".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: r#"["rust","wasm","rust"]"#.to_string(),
            file_mtime: 1,
            author_id: None,
            license: None,
            cover: None,
        };
        upsert(&pool, &row).await.unwrap();

        let tags = list_tags(&pool).await.unwrap();
        // "rust" appears twice (deduped by GROUP BY on json_each values)
        // json_each returns one row per array element so "rust" appears twice
        // COUNT(*) counts rows, so rust=2, wasm=1
        assert_eq!(tags.len(), 2);
        let rust = tags.iter().find(|(t, _)| t == "rust").unwrap();
        let wasm = tags.iter().find(|(t, _)| t == "wasm").unwrap();
        assert_eq!(rust.1, 2);
        assert_eq!(wasm.1, 1);
    }

    // ── Field-value edge cases ─────────────────────────────────────────────────

    /// SQL metacharacters in every text field must be stored and retrieved as-is.
    /// Verifies parameterized queries prevent SQL injection attempts.
    #[tokio::test]
    async fn test_sql_injection_in_fields() {
        let pool = init_in_memory().await.unwrap();

        let row = PostRow {
            space: "'; DROP TABLE posts; --".to_string(),
            category: "c".to_string(),
            slug: "p".to_string(),
            title: "'; DROP TABLE posts; SELECT '1'='1".to_string(),
            date: "2026-01-01".to_string(),
            summary: Some("UNION SELECT * FROM posts WHERE '1'='1".to_string()),
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post'.to_string(); DROP TABLE posts; --".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: r#"["tag'; DELETE FROM posts;--","normal"]"#.to_string(),
            file_mtime: 1,
            author_id: None,
            license: None,
            cover: None,
        };

        upsert(&pool, &row).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows.len(), 1, "table must survive injection attempts");
        assert_eq!(rows[0].title, "'; DROP TABLE posts; SELECT '1'='1");
        assert_eq!(rows[0].summary.as_deref(), Some("UNION SELECT * FROM posts WHERE '1'='1"));
    }

    /// Unicode including CJK, emoji, RTL, and combining characters must
    /// round-trip through the DB without corruption.
    #[tokio::test]
    async fn test_unicode_in_fields() {
        let pool = init_in_memory().await.unwrap();

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "unicode".to_string(),
            title: "日本語 🦀 العربية Ünïcödë".to_string(),
            date: "2026-01-01".to_string(),
            summary: Some("한국어 \u{200f}RTL\u{200e} mixed".to_string()),
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: r#"["rust🦀","日本語","한국어"]"#.to_string(),
            file_mtime: 1,
            author_id: None,
            license: None,
            cover: None,
        };

        upsert(&pool, &row).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "日本語 🦀 العربية Ünïcödë");
        assert_eq!(rows[0].summary.as_deref(), Some("한국어 \u{200f}RTL\u{200e} mixed"));
    }

    /// Optional fields (summary, publish_at, parent) must round-trip as None,
    /// not as empty strings or the text "NULL".
    #[tokio::test]
    async fn test_none_fields_round_trip() {
        let pool = init_in_memory().await.unwrap();

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "x".to_string(),
            title: "T".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 1,
            author_id: None,
            license: None,
            cover: None,
        };
        upsert(&pool, &row).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert!(rows[0].summary.is_none(), "summary must be None, not an empty string");
        assert!(rows[0].publish_at.is_none());
        assert!(rows[0].parent_category.is_none());
        assert!(rows[0].parent_slug.is_none());
    }

    // ── Upsert / conflict behaviour ────────────────────────────────────────────

    /// INSERT OR REPLACE must update all columns, not create a duplicate row.
    #[tokio::test]
    async fn test_upsert_replaces_on_pk_conflict() {
        let pool = init_in_memory().await.unwrap();

        // Create real users — author_id is a FK to users(id).
        let original_uid = crate::users::create(
            &pool, "original_author", "$2b$hash", crate::users::Role::User,
        ).await.unwrap();
        let other_uid = crate::users::create(
            &pool, "other_author", "$2b$hash", crate::users::Role::User,
        ).await.unwrap();

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "x".to_string(),
            title: "Original".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 1,
            author_id: Some(original_uid),
            license: None,
            cover: None,
        };
        upsert(&pool, &row).await.unwrap();

        let updated = PostRow {
            title: "Updated".to_string(),
            draft: true,
            file_mtime: 2,
            author_id: Some(other_uid), // should be ignored — original author preserved
            ..row
        };
        upsert(&pool, &updated).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows.len(), 1, "must not create duplicate row on conflict");
        assert_eq!(rows[0].title, "Updated");
        assert!(rows[0].draft);
        assert_eq!(rows[0].file_mtime, 2);
        // author_id must not be overwritten on update
        assert_eq!(rows[0].author_id, Some(original_uid), "original author must be preserved on upsert");
    }

    /// Deleting a row that doesn't exist must succeed silently.
    #[tokio::test]
    async fn test_delete_nonexistent_is_noop() {
        let pool = init_in_memory().await.unwrap();
        delete(&pool, "ghost", "phantom", "missing").await.unwrap();
        assert!(list_all(&pool, 1000, 0).await.unwrap().is_empty());
    }

    // ── list_all ordering ──────────────────────────────────────────────────────

    #[tokio::test]
    async fn test_list_all_ordered_by_date_desc() {
        let pool = init_in_memory().await.unwrap();

        for (slug, date) in [
            ("oldest", "2026-01-01"),
            ("newest", "2026-03-01"),
            ("middle", "2026-02-01"),
        ] {
            let row = PostRow {
                space: "s".to_string(),
                category: "c".to_string(),
                slug: slug.to_string(),
                title: slug.to_uppercase(),
                date: date.to_string(),
                summary: None,
                draft: false,
                sticky: false,
                visibility: "public".to_string(),
                publish_at: None,
                content_type: "post".to_string(),
                parent_category: None,
                parent_slug: None,
                tags: "[]".to_string(),
                file_mtime: 1,
                author_id: None,
                license: None,
                cover: None,
            };
            upsert(&pool, &row).await.unwrap();
        }

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows[0].slug, "newest");
        assert_eq!(rows[1].slug, "middle");
        assert_eq!(rows[2].slug, "oldest");
    }

    // ── list_tags edge cases ───────────────────────────────────────────────────

    /// Posts with an empty tags array must not contribute any entries.
    #[tokio::test]
    async fn test_list_tags_empty_array_contributes_nothing() {
        let pool = init_in_memory().await.unwrap();

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "untagged".to_string(),
            title: "T".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 1,
            author_id: None,
            license: None,
            cover: None,
        };
        upsert(&pool, &row).await.unwrap();

        assert!(list_tags(&pool).await.unwrap().is_empty());
    }

    /// Tags containing unicode, quotes, and special characters must be
    /// serialized as valid JSON and round-trip correctly through list_tags.
    /// This verifies the invariant maintained by `serde_json::to_string`.
    #[tokio::test]
    async fn test_list_tags_special_chars_round_trip() {
        let pool = init_in_memory().await.unwrap();

        let special_tags = vec![
            "rust🦀".to_string(),
            "c++".to_string(),
            "tag with spaces".to_string(),
            "日本語".to_string(),
            r#"tag"with"quotes"#.to_string(),
        ];

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "special".to_string(),
            title: "T".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: serde_json::to_string(&special_tags).unwrap(),
            file_mtime: 1,
            author_id: None,
            license: None,
            cover: None,
        };
        upsert(&pool, &row).await.unwrap();

        let tags = list_tags(&pool).await.unwrap();
        assert_eq!(tags.len(), 5);
        let names: Vec<&str> = tags.iter().map(|(t, _)| t.as_str()).collect();
        // ORDER BY value — alphabetical
        assert!(names.contains(&"c++"));
        assert!(names.contains(&"rust🦀"));
        assert!(names.contains(&"日本語"));
        assert!(names.contains(&"tag with spaces"));
        assert!(names.contains(&r#"tag"with"quotes"#));
    }

    // ── Sync behaviour ─────────────────────────────────────────────────────────

    /// Running sync twice on an unchanged directory must not duplicate rows.
    #[tokio::test]
    async fn test_sync_is_idempotent() {
        let tmp = TempDir::new().unwrap();
        let pool = init_in_memory().await.unwrap();

        write_post(tmp.path(), "blog", "posts", "alpha", "Alpha");
        let content_dir = tmp.path().join("content");

        sync_from_dir(&pool, &content_dir).await.unwrap();
        sync_from_dir(&pool, &content_dir).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows.len(), 1, "idempotent sync must not duplicate rows");
    }

    /// Files whose mtime hasn't changed since the last sync must NOT be
    /// re-parsed.  We verify this by corrupting the DB row and checking it
    /// is not restored by the second sync.
    #[tokio::test]
    async fn test_sync_skips_unchanged_files() {
        let tmp = TempDir::new().unwrap();
        let pool = init_in_memory().await.unwrap();

        write_post(tmp.path(), "blog", "posts", "stable", "Stable");
        let content_dir = tmp.path().join("content");
        sync_from_dir(&pool, &content_dir).await.unwrap();

        // Corrupt the DB row without touching the file.
        sqlx::query("UPDATE posts SET title = 'Corrupted' WHERE slug = 'stable'")
            .execute(&pool)
            .await
            .unwrap();

        // Second sync — file mtime is identical, row must NOT be re-parsed.
        sync_from_dir(&pool, &content_dir).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(
            rows[0].title, "Corrupted",
            "unchanged file must be skipped (mtime-based optimization)"
        );
    }

    /// A file that is rewritten after the last sync must be re-parsed and the
    /// DB row updated.
    #[tokio::test]
    async fn test_sync_reparsed_after_file_change() {
        let tmp = TempDir::new().unwrap();
        let pool = init_in_memory().await.unwrap();

        write_post(tmp.path(), "blog", "posts", "article", "Original Title");
        let content_dir = tmp.path().join("content");
        sync_from_dir(&pool, &content_dir).await.unwrap();

        // Give the OS enough time to record a distinct mtime.
        std::thread::sleep(std::time::Duration::from_millis(10));
        write_post(tmp.path(), "blog", "posts", "article", "Updated Title");

        sync_from_dir(&pool, &content_dir).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows[0].title, "Updated Title", "modified file must be re-synced");
    }

    /// SQL metacharacters in frontmatter values must be stored correctly after
    /// going through the full sync → TOML-parse → upsert pipeline.
    #[tokio::test]
    async fn test_sync_sql_injection_in_file_content() {
        let tmp = TempDir::new().unwrap();
        let pool = init_in_memory().await.unwrap();

        // Use the Frontmatter serializer — it uses TOML serialization which
        // properly escapes all special characters before writing to disk.
        let dangerous_title = "'; DROP TABLE posts; SELECT '1'='1";
        let fm = sakka_content::content::frontmatter::Frontmatter {
            title: dangerous_title.to_string(),
            date: "2026-01-01".to_string(),
            tags: vec!["tag'; DELETE FROM posts;--".to_string()],
            summary: None,
            draft: false,
            content_type: "post".to_string(),
            refs: vec![],
            series: None,
            episode: None,
            deleted_at: None,
            publish_at: None,
            visibility: "public".to_string(),
            sticky: false,
            parent_category: None,
            parent_slug: None,
            license: None,
            cover: None,
        };

        let cat_dir = tmp.path().join("content/blog/posts");
        std::fs::create_dir_all(&cat_dir).unwrap();
        std::fs::write(
            cat_dir.join("dangerous.typ"),
            fm.serialize_with_body("Body.").unwrap(),
        )
        .unwrap();

        let content_dir = tmp.path().join("content");
        sync_from_dir(&pool, &content_dir).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows.len(), 1, "table must survive injection via file content");
        assert_eq!(rows[0].title, dangerous_title);

        let tags = list_tags(&pool).await.unwrap();
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].0, "tag'; DELETE FROM posts;--");
    }

    // ── find_author_id ─────────────────────────────────────────────────────────

    #[tokio::test]
    async fn test_find_author_id_returns_stored_value() {
        let pool = init_in_memory().await.unwrap();

        // Create a real user — author_id is a FK to users(id).
        let uid = crate::users::create(
            &pool, "post_author", "$2b$hash", crate::users::Role::User,
        ).await.unwrap();

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "authored".to_string(),
            title: "T".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 1,
            author_id: Some(uid),
            license: None,
            cover: None,
        };
        upsert(&pool, &row).await.unwrap();

        let id = find_author_id(&pool, "s", "c", "authored").await.unwrap();
        assert_eq!(id, Some(uid));
    }

    #[tokio::test]
    async fn test_find_author_id_returns_none_for_anonymous() {
        let pool = init_in_memory().await.unwrap();

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "anon".to_string(),
            title: "T".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 1,
            author_id: None,
            license: None,
            cover: None,
        };
        upsert(&pool, &row).await.unwrap();

        let id = find_author_id(&pool, "s", "c", "anon").await.unwrap();
        assert_eq!(id, None);
    }

    #[tokio::test]
    async fn test_find_author_id_missing_post_returns_none() {
        let pool = init_in_memory().await.unwrap();
        let id = find_author_id(&pool, "s", "c", "nonexistent").await.unwrap();
        assert_eq!(id, None);
    }

    // ── find_author_ids (batched) ──────────────────────────────────────────────

    /// The batched lookup must agree with N individual `find_author_id` calls:
    /// authored posts map to their id, anonymous (NULL author) and absent keys
    /// are omitted from the map.  This locks the contract that lets the API
    /// layer collapse a per-post N+1 into a single query.
    #[tokio::test]
    async fn test_find_author_ids_matches_per_post_lookup() {
        let pool = init_in_memory().await.unwrap();
        let alice = crate::users::create(
            &pool, "alice_b", "$2b$hash", crate::users::Role::User,
        ).await.unwrap();
        let bob = crate::users::create(
            &pool, "bob_b", "$2b$hash", crate::users::Role::User,
        ).await.unwrap();

        // Two authored posts (different authors), one anonymous post.
        let base = PostRow {
            space: "s".into(), category: "c".into(), slug: String::new(),
            title: "T".into(), date: "2026-01-01".into(), summary: None,
            draft: false, sticky: false, visibility: "public".into(),
            publish_at: None, content_type: "post".into(),
            parent_category: None, parent_slug: None, tags: "[]".into(),
            file_mtime: 1, author_id: None, license: None, cover: None,
        };
        upsert(&pool, &PostRow { slug: "p_alice".into(), author_id: Some(alice), ..base.clone() }).await.unwrap();
        upsert(&pool, &PostRow { slug: "p_bob".into(),   author_id: Some(bob),   ..base.clone() }).await.unwrap();
        upsert(&pool, &PostRow { slug: "p_anon".into(),  author_id: None,        ..base.clone() }).await.unwrap();

        let keys = vec![
            ("s".to_string(), "c".to_string(), "p_alice".to_string()),
            ("s".to_string(), "c".to_string(), "p_bob".to_string()),
            ("s".to_string(), "c".to_string(), "p_anon".to_string()),
            ("s".to_string(), "c".to_string(), "p_missing".to_string()),
        ];
        let map = find_author_ids(&pool, &keys).await.unwrap();

        // Batched result equals the per-post result for every key.
        for (space, category, slug) in &keys {
            let single = find_author_id(&pool, space, category, slug).await.unwrap();
            assert_eq!(map.get(&(space.clone(), category.clone(), slug.clone())).copied(), single);
        }
        assert_eq!(map.get(&("s".into(), "c".into(), "p_alice".into())).copied(), Some(alice));
        assert_eq!(map.get(&("s".into(), "c".into(), "p_bob".into())).copied(), Some(bob));
        assert!(!map.contains_key(&("s".into(), "c".into(), "p_anon".into())), "NULL author omitted");
        assert!(!map.contains_key(&("s".into(), "c".into(), "p_missing".into())), "absent post omitted");
    }

    /// Empty input must not issue a query and must return an empty map.
    #[tokio::test]
    async fn test_find_author_ids_empty_input() {
        let pool = init_in_memory().await.unwrap();
        let map = find_author_ids(&pool, &[]).await.unwrap();
        assert!(map.is_empty());
    }

    /// Exercise the chunk boundary: more keys than the 300-per-query chunk
    /// size must still resolve every authored post correctly.
    #[tokio::test]
    async fn test_find_author_ids_spans_multiple_chunks() {
        let pool = init_in_memory().await.unwrap();
        let uid = crate::users::create(
            &pool, "chunk_author", "$2b$hash", crate::users::Role::User,
        ).await.unwrap();
        let base = PostRow {
            space: "s".into(), category: "c".into(), slug: String::new(),
            title: "T".into(), date: "2026-01-01".into(), summary: None,
            draft: false, sticky: false, visibility: "public".into(),
            publish_at: None, content_type: "post".into(),
            parent_category: None, parent_slug: None, tags: "[]".into(),
            file_mtime: 1, author_id: Some(uid), license: None, cover: None,
        };
        let mut keys = Vec::new();
        for i in 0..701 {
            let slug = format!("post-{i}");
            upsert(&pool, &PostRow { slug: slug.clone(), ..base.clone() }).await.unwrap();
            keys.push(("s".to_string(), "c".to_string(), slug));
        }
        let map = find_author_ids(&pool, &keys).await.unwrap();
        assert_eq!(map.len(), 701);
        assert!(map.values().all(|&id| id == uid));
    }

    // ── find_titles (batched) ──────────────────────────────────────────────────

    /// The batched title lookup must agree with N individual `find_title`
    /// calls: existing posts map to their title, absent keys are omitted.
    #[tokio::test]
    async fn test_find_titles_matches_per_post_lookup() {
        let pool = init_in_memory().await.unwrap();
        let base = PostRow {
            space: "s".into(), category: "c".into(), slug: String::new(),
            title: String::new(), date: "2026-01-01".into(), summary: None,
            draft: false, sticky: false, visibility: "public".into(),
            publish_at: None, content_type: "post".into(),
            parent_category: None, parent_slug: None, tags: "[]".into(),
            file_mtime: 1, author_id: None, license: None, cover: None,
        };
        upsert(&pool, &PostRow { slug: "one".into(), title: "First".into(),  ..base.clone() }).await.unwrap();
        upsert(&pool, &PostRow { slug: "two".into(), title: "Second".into(), ..base.clone() }).await.unwrap();

        let keys = vec![
            ("s".to_string(), "c".to_string(), "one".to_string()),
            ("s".to_string(), "c".to_string(), "two".to_string()),
            ("s".to_string(), "c".to_string(), "missing".to_string()),
        ];
        let map = find_titles(&pool, &keys).await.unwrap();

        assert_eq!(map.len(), 2);
        for (space, category, slug) in &keys {
            let single = find_title(&pool, space, category, slug).await.unwrap();
            assert_eq!(map.get(&(space.clone(), category.clone(), slug.clone())).cloned(), single);
        }
        assert_eq!(map.get(&("s".into(), "c".into(), "one".into())).map(String::as_str), Some("First"));
        assert!(!map.contains_key(&("s".into(), "c".into(), "missing".into())));
    }

    #[tokio::test]
    async fn test_find_titles_empty_input() {
        let pool = init_in_memory().await.unwrap();
        assert!(find_titles(&pool, &[]).await.unwrap().is_empty());
    }

    // ── find_post_metadata_many (batched) ──────────────────────────────────────

    /// The batched metadata lookup must agree with N individual
    /// `find_post_metadata` calls: existing posts map to their visibility /
    /// draft / author_id, absent keys are omitted.
    #[tokio::test]
    async fn test_find_post_metadata_many_matches_per_post() {
        let pool = init_in_memory().await.unwrap();
        let uid = crate::users::create(
            &pool, "meta_author", "$2b$hash", crate::users::Role::User,
        ).await.unwrap();
        let base = PostRow {
            space: "s".into(), category: "c".into(), slug: String::new(),
            title: "T".into(), date: "2026-01-01".into(), summary: None,
            draft: false, sticky: false, visibility: "public".into(),
            publish_at: None, content_type: "post".into(),
            parent_category: None, parent_slug: None, tags: "[]".into(),
            file_mtime: 1, author_id: None, license: None, cover: None,
        };
        upsert(&pool, &PostRow { slug: "pub".into(),   visibility: "public".into(),  draft: false, author_id: Some(uid), ..base.clone() }).await.unwrap();
        upsert(&pool, &PostRow { slug: "draft".into(), visibility: "private".into(), draft: true,  author_id: None,      ..base.clone() }).await.unwrap();

        let keys = vec![
            ("s".to_string(), "c".to_string(), "pub".to_string()),
            ("s".to_string(), "c".to_string(), "draft".to_string()),
            ("s".to_string(), "c".to_string(), "gone".to_string()),
        ];
        let map = find_post_metadata_many(&pool, &keys).await.unwrap();

        assert_eq!(map.len(), 2);
        for (space, category, slug) in &keys {
            let single = find_post_metadata(&pool, space, category, slug).await.unwrap();
            let batched = map.get(&(space.clone(), category.clone(), slug.clone()));
            assert_eq!(batched.map(|m| (m.visibility.clone(), m.draft, m.author_id)),
                       single.map(|m| (m.visibility, m.draft, m.author_id)));
        }
        let draft = map.get(&("s".into(), "c".into(), "draft".into())).unwrap();
        assert!(draft.draft && draft.visibility == "private" && draft.author_id.is_none());
        assert!(!map.contains_key(&("s".into(), "c".into(), "gone".into())));
    }

    #[tokio::test]
    async fn test_find_post_metadata_many_empty_input() {
        let pool = init_in_memory().await.unwrap();
        assert!(find_post_metadata_many(&pool, &[]).await.unwrap().is_empty());
    }

    // ── FTS trigger correctness ────────────────────────────────────────────────

    /// After INSERT, the FTS virtual table must contain the title and summary.
    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn test_fts_populated_on_insert() {
        let pool = init_in_memory().await.unwrap();

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "searchable".to_string(),
            title: "UniqueTitleWord".to_string(),
            date: "2026-01-01".to_string(),
            summary: Some("UniqueSummaryWord content".to_string()),
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 1,
            author_id: None,
            license: None,
            cover: None,
        };
        upsert(&pool, &row).await.unwrap();

        let title_hits: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM posts_fts WHERE posts_fts MATCH 'UniqueTitleWord'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        let summary_hits: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM posts_fts WHERE posts_fts MATCH 'UniqueSummaryWord'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(title_hits, 1, "FTS must index title on insert");
        assert_eq!(summary_hits, 1, "FTS must index summary on insert");
    }

    /// After upsert (INSERT OR REPLACE), the old title must be removed from FTS
    /// and the new title must be added (tests posts_ad + posts_ai triggers).
    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn test_fts_updated_on_upsert() {
        let pool = init_in_memory().await.unwrap();

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "x".to_string(),
            title: "OldTitleXyz".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 1,
            author_id: None,
            license: None,
            cover: None,
        };
        upsert(&pool, &row).await.unwrap();

        let updated = PostRow { title: "NewTitleXyz".to_string(), file_mtime: 2, ..row };
        upsert(&pool, &updated).await.unwrap();

        let old_hits: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM posts_fts WHERE posts_fts MATCH 'OldTitleXyz'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        let new_hits: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM posts_fts WHERE posts_fts MATCH 'NewTitleXyz'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(old_hits, 0, "old title must be removed from FTS after upsert");
        assert_eq!(new_hits, 1, "new title must appear in FTS after upsert");
    }

    /// After delete, FTS must not return the deleted post (tests posts_ad trigger).
    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn test_fts_cleaned_on_delete() {
        let pool = init_in_memory().await.unwrap();

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "x".to_string(),
            title: "DeletedTitleAbc".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 1,
            author_id: None,
            license: None,
            cover: None,
        };
        upsert(&pool, &row).await.unwrap();
        delete(&pool, "s", "c", "x").await.unwrap();

        let hits: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM posts_fts WHERE posts_fts MATCH 'DeletedTitleAbc'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(hits, 0, "FTS must be cleaned after delete");
    }

    // ── Pagination ───────────────────────────────────────────────────────────

    #[tokio::test]
    async fn test_list_all_pagination() {
        let pool = init_in_memory().await.unwrap();

        for i in 0..5 {
            let row = PostRow {
                space: "s".to_string(),
                category: "c".to_string(),
                slug: format!("p{i}"),
                title: format!("Post {i}"),
                date: format!("2026-01-0{}", i + 1),
                summary: None,
                draft: false,
                sticky: false,
                visibility: "public".to_string(),
                publish_at: None,
                content_type: "post".to_string(),
                parent_category: None,
                parent_slug: None,
                tags: "[]".to_string(),
                file_mtime: i,
                author_id: None,
                license: None,
                cover: None,
            };
            upsert(&pool, &row).await.unwrap();
        }

        let page1 = list_all(&pool, 2, 0).await.unwrap();
        assert_eq!(page1.len(), 2);

        let page2 = list_all(&pool, 2, 2).await.unwrap();
        assert_eq!(page2.len(), 2);

        let page3 = list_all(&pool, 2, 4).await.unwrap();
        assert_eq!(page3.len(), 1);

        let beyond = list_all(&pool, 10, 100).await.unwrap();
        assert!(beyond.is_empty());
    }

    // ── Cover field ──────────────────────────────────────────────────────────

    #[tokio::test]
    async fn test_cover_field_round_trip() {
        let pool = init_in_memory().await.unwrap();

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "covered".to_string(),
            title: "Covered".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 1,
            author_id: None,
            license: None,
            cover: Some("hero.jpg".to_string()),
        };
        upsert(&pool, &row).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows[0].cover.as_deref(), Some("hero.jpg"));
    }

    #[tokio::test]
    async fn test_cover_field_none_round_trip() {
        let pool = init_in_memory().await.unwrap();

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "nocov".to_string(),
            title: "No Cover".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 1,
            author_id: None,
            license: None,
            cover: None,
        };
        upsert(&pool, &row).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert!(rows[0].cover.is_none(), "cover must be None, not empty string");
    }

    #[tokio::test]
    async fn test_cover_field_updated_on_upsert() {
        let pool = init_in_memory().await.unwrap();

        let row = PostRow {
            space: "s".to_string(),
            category: "c".to_string(),
            slug: "x".to_string(),
            title: "T".to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".to_string(),
            publish_at: None,
            content_type: "post".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 1,
            author_id: None,
            license: None,
            cover: None,
        };
        upsert(&pool, &row).await.unwrap();

        let updated = PostRow {
            cover: Some("new-cover.png".to_string()),
            file_mtime: 2,
            ..row
        };
        upsert(&pool, &updated).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows[0].cover.as_deref(), Some("new-cover.png"));
    }

    // ── Bug reproduction: restore without DB upsert leaves stale index ────────

    /// Simulates the git restore bug: file content changes on disk but
    /// sync_from_dir skips it because file_mtime in the DB matches the
    /// *previous* write (no upsert was called after restore).
    ///
    /// This proves that if you update a file's content WITHOUT calling
    /// upsert(), the next sync_from_dir silently skips it when the mtime
    /// happens to match (which occurs when the restore + commit happen
    /// within the same filesystem mtime granularity window).
    #[tokio::test]
    async fn test_restore_without_upsert_leaves_stale_db() {
        let pool = init_in_memory().await.unwrap();
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        // 1. Write original post and sync into DB
        write_post(root, "blog", "general", "mypost", "Original Title");
        sync_from_dir(&pool, &root.join("content")).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Original Title");
        let original_mtime = rows[0].file_mtime;

        // 2. Simulate git restore: overwrite the file with different content
        //    but preserve the same mtime (mimicking a fast restore where the
        //    filesystem clock hasn't ticked).
        write_post(root, "blog", "general", "mypost", "Restored Title");
        let post_path = root.join("content/blog/general/mypost.typ");
        // Force the mtime to match what's already in the DB
        let mtime_system = std::time::SystemTime::UNIX_EPOCH
            + std::time::Duration::from_millis(original_mtime as u64);
        filetime::set_file_mtime(
            &post_path,
            filetime::FileTime::from_system_time(mtime_system),
        )
        .unwrap();

        // 3. Run sync_from_dir again — this is what happens on next server
        //    restart. Because mtime matches, the file is SKIPPED.
        sync_from_dir(&pool, &root.join("content")).await.unwrap();

        // 4. DB still has the OLD title — this is the bug.
        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].title, "Original Title",
            "BUG CONFIRMED: sync_from_dir skipped the restored file because \
             mtime matched, leaving stale metadata in the DB index"
        );

        // 5. THE FIX: calling upsert (as the restore handler now does)
        //    immediately syncs the DB, regardless of mtime.
        let raw = std::fs::read_to_string(&post_path).unwrap();
        let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(&raw).unwrap();
        let row = row_from_fm("blog", "general", "mypost", &fm, &post_path, None);
        upsert(&pool, &row).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(
            rows[0].title, "Restored Title",
            "After explicit upsert, the DB reflects the restored content"
        );
    }

    // ── Bug reproduction: cross-space category move leaves stale space ─────

    /// When deleting a category and moving posts to a different space,
    /// move_category_posts only updates the `category` column — the `space`
    /// column stays as the source space. The files are on disk in the target
    /// space but the DB still points to the old space.
    #[tokio::test]
    async fn test_cross_space_move_leaves_stale_space() {
        let pool = init_in_memory().await.unwrap();
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        // Create posts in space1/recipes
        write_post(root, "space1", "recipes", "post-a", "Post A");
        write_post(root, "space1", "recipes", "post-b", "Post B");
        sync_from_dir(&pool, &root.join("content")).await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.space == "space1" && r.category == "recipes"));

        // Simulate cross-space move: move posts from space1/recipes → space2/general
        move_category_posts(&pool, "space1", "recipes", "space2", "general").await.unwrap();

        // After fix: both space AND category are updated
        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows.len(), 2);
        for row in &rows {
            assert_eq!(row.category, "general", "category should be updated");
            assert_eq!(
                row.space, "space2",
                "space column must be updated to target space after cross-space move"
            );
        }
    }

    /// Same-space category move should update category but keep the space.
    #[tokio::test]
    async fn test_same_space_move_preserves_space() {
        let pool = init_in_memory().await.unwrap();
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        write_post(root, "blog", "recipes", "post-a", "Post A");
        sync_from_dir(&pool, &root.join("content")).await.unwrap();

        move_category_posts(&pool, "blog", "recipes", "blog", "general").await.unwrap();

        let rows = list_all(&pool, 1000, 0).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].space, "blog");
        assert_eq!(rows[0].category, "general");
    }

    // ── walk_ancestors ────────────────────────────────────────────────────────

    async fn seed_post(
        pool: &Pool,
        space: &str,
        category: &str,
        slug: &str,
        pcat: Option<&str>,
        pslug: Option<&str>,
    ) {
        let row = PostRow {
            space: space.into(),
            category: category.into(),
            slug: slug.into(),
            title: slug.into(),
            date: "2026-05-23".into(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: "public".into(),
            publish_at: None,
            content_type: "post".into(),
            parent_category: pcat.map(String::from),
            parent_slug:     pslug.map(String::from),
            tags: "[]".into(),
            file_mtime: 0,
            author_id: None,
            license: None,
            cover: None,
        };
        upsert(pool, &row).await.unwrap();
    }

    #[tokio::test]
    async fn walk_ancestors_returns_chain_root_to_self() {
        let pool = init_in_memory().await.unwrap();
        // Seed three posts: docs/reference/api → docs/reference/overview → docs (root)
        seed_post(&pool, "docs", "reference", "overview", None, None).await;
        seed_post(&pool, "docs", "reference", "api", Some("reference"), Some("overview")).await;
        seed_post(&pool, "docs", "reference", "auth", Some("reference"), Some("api")).await;

        let chain = walk_ancestors(&pool, "docs", "reference", "auth").await.unwrap();
        // chain returned root → current. Each entry is (category, slug).
        assert_eq!(chain.len(), 3);
        assert_eq!(chain[0], ("reference".to_string(), "overview".to_string()));
        assert_eq!(chain[1], ("reference".to_string(), "api".to_string()));
        assert_eq!(chain[2], ("reference".to_string(), "auth".to_string()));
    }

    #[tokio::test]
    async fn walk_ancestors_caps_at_32_hops_for_cycles() {
        let pool = init_in_memory().await.unwrap();
        // Cycle: a → b → a (b's parent is a; a's parent is b — illegal, but defend).
        seed_post(&pool, "x", "g", "a", Some("g"), Some("b")).await;
        seed_post(&pool, "x", "g", "b", Some("g"), Some("a")).await;

        let chain = walk_ancestors(&pool, "x", "g", "a").await.unwrap();
        // Cap kicks in — returns at most 32 entries without infinite-looping.
        assert_eq!(chain.len(), 32, "cap should produce exactly MAX_HOPS entries for a tight cycle");
    }

    #[tokio::test]
    async fn walk_ancestors_stops_at_missing_parent() {
        let pool = init_in_memory().await.unwrap();
        // Child references a nonexistent parent slug.
        seed_post(&pool, "x", "g", "orphan", Some("g"), Some("ghost")).await;

        let chain = walk_ancestors(&pool, "x", "g", "orphan").await.unwrap();
        // Chain returns just the self post (the missing parent terminates the walk).
        assert_eq!(chain.len(), 1);
        assert_eq!(chain[0], ("g".to_string(), "orphan".to_string()));
    }

    #[tokio::test]
    async fn walk_ancestors_returns_empty_for_nonexistent_self() {
        let pool = init_in_memory().await.unwrap();
        // Don't seed anything — the starting slug doesn't exist at all.
        let chain = walk_ancestors(&pool, "x", "g", "ghost").await.unwrap();
        assert_eq!(chain.len(), 0);
    }

    // ── children_of ───────────────────────────────────────────────────────────

    #[tokio::test]
    async fn children_of_returns_matching_posts() {
        let pool = init_in_memory().await.unwrap();
        seed_post(&pool, "docs", "reference", "api", None, None).await;
        seed_post(&pool, "docs", "reference", "auth", Some("reference"), Some("api")).await;
        seed_post(&pool, "docs", "reference", "users", Some("reference"), Some("api")).await;
        seed_post(&pool, "docs", "reference", "other", None, None).await;

        let kids = children_of(&pool, "docs", "reference", "api").await.unwrap();
        let mut slugs: Vec<String> = kids.into_iter().map(|r| r.slug).collect();
        slugs.sort();
        assert_eq!(slugs, vec!["auth".to_string(), "users".to_string()]);
    }

    #[tokio::test]
    async fn children_of_returns_empty_when_no_children() {
        let pool = init_in_memory().await.unwrap();
        seed_post(&pool, "docs", "reference", "api", None, None).await;
        let kids = children_of(&pool, "docs", "reference", "api").await.unwrap();
        assert!(kids.is_empty());
    }

    // ── cascade_slug_rename ───────────────────────────────────────────────────

    #[tokio::test]
    async fn cascade_slug_rename_updates_children_parent_slug() {
        let pool = init_in_memory().await.unwrap();
        seed_post(&pool, "docs", "reference", "api", None, None).await;
        seed_post(&pool, "docs", "reference", "auth", Some("reference"), Some("api")).await;
        seed_post(&pool, "docs", "reference", "users", Some("reference"), Some("api")).await;

        cascade_slug_rename(&pool, "docs", "reference", "api", "api-v2").await.unwrap();

        let auth_row: (Option<String>, Option<String>) = sqlx::query_as(
            crate::sq("SELECT parent_category, parent_slug FROM posts WHERE space='docs' AND category='reference' AND slug='auth'"),
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(auth_row, (Some("reference".to_string()), Some("api-v2".to_string())));

        let users_row: (Option<String>, Option<String>) = sqlx::query_as(
            crate::sq("SELECT parent_category, parent_slug FROM posts WHERE space='docs' AND category='reference' AND slug='users'"),
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(users_row, (Some("reference".to_string()), Some("api-v2".to_string())));
    }

    // ── orphan_children ───────────────────────────────────────────────────────

    #[tokio::test]
    async fn orphan_children_clears_parent_refs() {
        let pool = init_in_memory().await.unwrap();
        seed_post(&pool, "docs", "reference", "api", None, None).await;
        seed_post(&pool, "docs", "reference", "auth", Some("reference"), Some("api")).await;
        seed_post(&pool, "docs", "reference", "users", Some("reference"), Some("api")).await;

        orphan_children(&pool, "docs", "reference", "api").await.unwrap();

        let auth_row: (Option<String>, Option<String>) = sqlx::query_as(
            crate::sq("SELECT parent_category, parent_slug FROM posts WHERE space='docs' AND category='reference' AND slug='auth'"),
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(auth_row, (None, None));
    }

    #[tokio::test]
    async fn orphan_children_is_noop_when_no_children() {
        let pool = init_in_memory().await.unwrap();
        seed_post(&pool, "docs", "reference", "api", None, None).await;
        // No children — should silently succeed.
        orphan_children(&pool, "docs", "reference", "api").await.unwrap();
    }

    // ── cascade_category_rename ───────────────────────────────────────────────

    #[tokio::test]
    async fn cascade_category_rename_updates_parent_category() {
        let pool = init_in_memory().await.unwrap();
        // Seed posts where some have parent_category = "reference"
        seed_post(&pool, "docs", "reference", "api", None, None).await;
        seed_post(&pool, "docs", "guides", "auth-guide", Some("reference"), Some("api")).await;
        seed_post(&pool, "docs", "guides", "another", Some("reference"), Some("api")).await;

        cascade_category_rename(&pool, "docs", "reference", "reference-v2").await.unwrap();

        // Both posts with parent_category="reference" should now have parent_category="reference-v2"
        let row: (Option<String>,) = sqlx::query_as(
            crate::sq("SELECT parent_category FROM posts WHERE space='docs' AND category='guides' AND slug='auth-guide'"),
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(row.0.as_deref(), Some("reference-v2"));

        let row: (Option<String>,) = sqlx::query_as(
            crate::sq("SELECT parent_category FROM posts WHERE space='docs' AND category='guides' AND slug='another'"),
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(row.0.as_deref(), Some("reference-v2"));
    }

    #[tokio::test]
    async fn cascade_category_rename_scoped_to_space() {
        let pool = init_in_memory().await.unwrap();
        // Two different spaces with the same category name
        seed_post(&pool, "docs", "guides", "doc-guide", Some("reference"), Some("api")).await;
        seed_post(&pool, "blog", "guides", "blog-guide", Some("reference"), Some("api")).await;

        // Rename "reference" only in docs space
        cascade_category_rename(&pool, "docs", "reference", "reference-v2").await.unwrap();

        // docs row updated
        let docs_row: (Option<String>,) = sqlx::query_as(
            crate::sq("SELECT parent_category FROM posts WHERE space='docs' AND slug='doc-guide'"),
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(docs_row.0.as_deref(), Some("reference-v2"));

        // blog row NOT updated (different space)
        let blog_row: (Option<String>,) = sqlx::query_as(
            crate::sq("SELECT parent_category FROM posts WHERE space='blog' AND slug='blog-guide'"),
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(blog_row.0.as_deref(), Some("reference"));
    }

    #[tokio::test]
    async fn sync_from_dir_writes_contributors_from_codename_repo() {
        use std::process::Command;

        let pool = crate::init_in_memory().await.unwrap();
        let td = tempfile::tempdir().unwrap();
        let project = td.path();

        // Create the space row WITH a codename so the lookup finds it.
        let space_row = crate::spaces::SpaceRow {
            slug:                "docs".into(),
            name:                "Docs".into(),
            description:         None,
            theme:               None,
            space_type:          "wiki".into(),
            layout:              None,
            sections_json:       None,
            cover:               None,
            cover_remix_id:      None,
            visibility:          "public".into(),
            default_visibility:  None,
            default_license:     None,
            sort_order:          0,
            backend_name:        None,
            git_remote:          Some("test-codename".into()),
            cover_video:         None,
            card_label:          None,
            accent_color:        None,
            card_source:         None,
            card_animation:      None,
        };
        crate::spaces::insert(&pool, &space_row).await.unwrap();

        // Create the post on disk so sync's filesystem walk picks it up.
        let content_dir = project.join("content");
        let post_dir = content_dir.join("docs").join("general");
        std::fs::create_dir_all(&post_dir).unwrap();
        let post_path = post_dir.join("hello.typ");
        std::fs::write(&post_path, "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\n---\nbody\n").unwrap();

        // Set up the codename repo at .repos/test-codename/ with the same post,
        // committed by three different authors.
        let repo_path = project.join(".repos").join("test-codename");
        std::fs::create_dir_all(&repo_path).unwrap();
        let inner_post_dir = repo_path.join("docs").join("general");
        std::fs::create_dir_all(&inner_post_dir).unwrap();
        let inner_post_path = inner_post_dir.join("hello.typ");

        let git = |args: &[&str]| {
            let status = Command::new("git").args(args).current_dir(&repo_path).status()
                .expect("git command should run");
            assert!(status.success(), "git {:?} failed", args);
        };

        git(&["init", "-q"]);
        git(&["config", "user.name",  "Sakka CMS"]);
        git(&["config", "user.email", "sakka@localhost"]);
        git(&["config", "commit.gpgsign", "false"]);

        // Commit 1: Alice (external).
        std::fs::write(&inner_post_path, "---\ntitle = \"Hello\"\n---\nfirst\n").unwrap();
        git(&["add", "."]);
        git(&["-c", "user.name=Alice", "-c", "user.email=alice@external.com",
              "commit", "-q", "-m", "initial"]);

        // Commit 2: Sakka CMS (must be filtered out).
        std::fs::write(&inner_post_path, "---\ntitle = \"Hello\"\n---\nsecond\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "sakka edit"]);

        // Commit 3: Bob (external).
        std::fs::write(&inner_post_path, "---\ntitle = \"Hello\"\n---\nthird\n").unwrap();
        git(&["add", "."]);
        git(&["-c", "user.name=Bob", "-c", "user.email=bob@external.com",
              "commit", "-q", "-m", "follow-up"]);

        sync_from_dir(&pool, &content_dir).await.unwrap();

        let rows = crate::post_contributors::list_for_post(&pool, "docs", "general", "hello").await.unwrap();
        let identities: Vec<&str> = rows.iter().map(|r| r.identity.as_str()).collect();

        assert!(identities.contains(&"alice@external.com"),
                "alice should be tracked: got {:?}", identities);
        assert!(identities.contains(&"bob@external.com"),
                "bob should be tracked: got {:?}", identities);
        assert!(!identities.contains(&"sakka@localhost"),
                "Sakka CMS marker must be skipped: got {:?}", identities);

        // Also verify edit_count and timestamps survive the aggregation.
        let alice = rows.iter().find(|r| r.identity == "alice@external.com").unwrap();
        assert_eq!(alice.edit_count, 1, "alice committed once");
        let bob = rows.iter().find(|r| r.identity == "bob@external.com").unwrap();
        assert_eq!(bob.edit_count, 1, "bob committed once");
        assert!(bob.last_seen >= alice.last_seen,
                "bob's commit is newer than alice's: alice.last_seen={}, bob.last_seen={}",
                alice.last_seen, bob.last_seen);
    }

    #[tokio::test]
    async fn sync_from_dir_skips_contributor_reconciliation_for_local_only_spaces() {
        let pool = crate::init_in_memory().await.unwrap();
        let td = tempfile::tempdir().unwrap();
        let project = td.path();

        // Space with NO codename (git_remote = None).
        let space_row = crate::spaces::SpaceRow {
            slug:                "personal".into(),
            name:                "Personal".into(),
            description:         None,
            theme:               None,
            space_type:          "wiki".into(),
            layout:              None,
            sections_json:       None,
            cover:               None,
            cover_remix_id:      None,
            visibility:          "private".into(),
            default_visibility:  None,
            default_license:     None,
            sort_order:          0,
            backend_name:        None,
            git_remote:          None,  // <-- no codename
            cover_video:         None,
            card_label:          None,
            accent_color:        None,
            card_source:         None,
            card_animation:      None,
        };
        crate::spaces::insert(&pool, &space_row).await.unwrap();

        let content_dir = project.join("content");
        let post_dir = content_dir.join("personal").join("general");
        std::fs::create_dir_all(&post_dir).unwrap();
        std::fs::write(post_dir.join("note.typ"),
                       "---\ntitle = \"Note\"\ndate = \"2026-01-01\"\n---\nbody\n").unwrap();

        sync_from_dir(&pool, &content_dir).await.unwrap();

        let rows = crate::post_contributors::list_for_post(&pool, "personal", "general", "note").await.unwrap();
        assert_eq!(rows.len(), 0,
                   "local-only spaces should have no contributor rows from sync; got {:?}", rows);
    }
}
