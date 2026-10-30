use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::SystemTime;

use super::{Pool, q};
use anyhow::Result;

use sakka_content::content::frontmatter::parse_frontmatter_file;
use sakka_content::content::post_visibility::PostVisibility;

#[derive(Debug, Clone)]
#[cfg_attr(feature = "sqlite", derive(sqlx::FromRow))]
pub struct PostRow {
    pub space: String,
    pub category: String,
    pub slug: String,
    pub title: String,
    pub date: String,
    pub summary: Option<String>,
    pub draft: bool,
    pub sticky: bool,
    #[cfg_attr(feature = "sqlite", sqlx(try_from = "StoredVisibility"))]
    pub visibility: PostVisibility,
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

/// The `visibility` column as stored. It decodes through
/// [`PostVisibility::from_stored`], so a row holding a value other than
/// public, unlisted or private reads as private.
#[derive(sqlx::Type)]
#[sqlx(transparent)]
struct StoredVisibility(String);

impl From<StoredVisibility> for PostVisibility {
    fn from(stored: StoredVisibility) -> Self {
        PostVisibility::from_stored(&stored.0)
    }
}

mod date_order;
mod mutations;
pub(crate) use date_order::backfill as backfill_date_order;
#[cfg(test)]
mod date_order_tests;
#[cfg(test)]
mod history_tests;
#[cfg(feature = "postgres")]
mod postgres_row;
pub(crate) use mutations::rename_category_in;
pub use mutations::{
    delete, move_category_posts, relocate, rename_category, restore, trash, upsert,
};
pub use mutations::{
    forget_trashed_in, relocate_in, remove_in, restore_in, update_file_mtime_in, upsert_in,
};

pub async fn list_all(pool: &Pool, limit: i64, offset: i64) -> Result<Vec<PostRow>> {
    let rows = sqlx::query_as::<_, PostRow>(crate::sq(
        "SELECT * FROM posts ORDER BY date DESC LIMIT $1 OFFSET $2",
    ))
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    Ok(rows)
}

/// List publicly accessible posts: non-draft, public posts in public spaces
/// only, as the built site's feeds list them. Unlisted posts and unlisted
/// spaces are URL-only and omitted from this feed; a stored visibility other
/// than the three values is never listed. Used by the unauthenticated
/// `GET /posts` feed.
pub async fn list_public(pool: &Pool, limit: i64, offset: i64) -> Result<Vec<PostRow>> {
    #[cfg(feature = "sqlite")]
    let publication_due = "(p.publish_at IS NULL OR julianday(p.publish_at) <= julianday('now'))";
    #[cfg(feature = "postgres")]
    let publication_due = "(p.publish_at IS NULL OR p.publish_at::timestamptz <= NOW())";
    let sql = format!(
        "SELECT p.* FROM posts p
            JOIN spaces s ON s.slug = p.space
            WHERE p.draft = FALSE
              AND p.visibility = 'public'
              AND s.visibility = 'public'
              AND {publication_due}
            ORDER BY p.date DESC
            LIMIT $1 OFFSET $2"
    );
    let rows = sqlx::query_as::<_, PostRow>(crate::sq(&sql))
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    Ok(rows)
}

/// Page the authenticated management feed after applying space and post access.
/// Private and unlisted spaces require membership. Unlisted posts require
/// space membership, authorship or a share for discovery; drafts, private
/// posts and scheduled posts require authorship or a share. System roles
/// grant no additional access.
pub async fn list_readable(
    pool: &Pool,
    user_id: i64,
    limit: i64,
    offset: i64,
) -> Result<Vec<PostRow>> {
    #[cfg(feature = "sqlite")]
    let publication_due = "(p.publish_at IS NULL OR julianday(p.publish_at) <= julianday('now'))";
    #[cfg(feature = "postgres")]
    let publication_due = "(p.publish_at IS NULL OR p.publish_at::timestamptz <= NOW())";
    let sql = format!(
        "SELECT p.* FROM posts p JOIN spaces s ON s.slug = p.space
         WHERE (s.visibility = 'public' OR EXISTS (
             SELECT 1 FROM space_permissions permission
             WHERE permission.user_id = $1 AND permission.space_slug = p.space
         )) AND ((p.draft = FALSE
                    AND (p.visibility = 'public' OR
                         (p.visibility = 'unlisted' AND EXISTS (
                             SELECT 1 FROM space_permissions membership
                             WHERE membership.user_id = $2
                               AND membership.space_slug = p.space
                         )))
                    AND {publication_due})
             OR p.author_id = $3 OR EXISTS (
                 SELECT 1 FROM post_shares share
                 WHERE share.user_id = $4 AND share.space_slug = p.space
                   AND share.category_slug = p.category AND share.post_slug = p.slug
             ))
         ORDER BY p.date_sort_seconds DESC NULLS LAST, p.date_sort_nanos DESC,
                  p.space, p.category, p.slug
         LIMIT $5 OFFSET $6"
    );
    Ok(sqlx::query_as::<_, PostRow>(crate::sq(&sql))
    .bind(user_id)
    .bind(user_id)
    .bind(user_id)
    .bind(user_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?)
}

/// Page posts in one readable space after applying per-post discovery. The
/// caller must enforce the space-read gate. Hidden rows never consume an offset
/// or reveal their position through an empty management page.
pub async fn list_discoverable_in_space(
    pool: &Pool,
    space: &str,
    user_id: i64,
    limit: i64,
    offset: i64,
) -> Result<Vec<PostRow>> {
    #[cfg(feature = "sqlite")]
    let publication_due = "(p.publish_at IS NULL OR julianday(p.publish_at) <= julianday('now'))";
    #[cfg(feature = "postgres")]
    let publication_due = "(p.publish_at IS NULL OR p.publish_at::timestamptz <= NOW())";
    let sql = format!(
        "SELECT p.* FROM posts p
         WHERE p.space = $1
           AND ((p.draft = FALSE
                 AND (p.visibility = 'public' OR
                      (p.visibility = 'unlisted' AND EXISTS (
                          SELECT 1 FROM space_permissions membership
                          WHERE membership.user_id = $2
                            AND membership.space_slug = p.space
                      )))
                 AND {publication_due})
                OR p.author_id = $3 OR EXISTS (
                    SELECT 1 FROM post_shares share
                    WHERE share.user_id = $4 AND share.space_slug = p.space
                      AND share.category_slug = p.category AND share.post_slug = p.slug
                ))
         ORDER BY p.date DESC
         LIMIT $5 OFFSET $6"
    );
    let rows = sqlx::query_as::<_, PostRow>(crate::sq(&sql))
    .bind(space)
    .bind(user_id)
    .bind(user_id)
    .bind(user_id)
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
    let row: Option<(Option<i64>,)> = sqlx::query_as(crate::sq(
        "SELECT author_id FROM posts WHERE space = $1 AND category = $2 AND slug = $3",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_optional(pool)
    .await?;

    Ok(row.and_then(|(id,)| id))
}

mod author_queries;
pub use author_queries::find_author_id_in;

/// Return the recorded first Git revision of this post incarnation.
/// Legacy posts and posts whose first commit failed have no boundary.
pub async fn history_start_oid(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<String>> {
    let row: Option<(Option<String>,)> = sqlx::query_as(crate::sq(
        "SELECT history_start_oid FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_optional(pool)
    .await?;
    Ok(row.and_then(|(oid,)| oid))
}

/// Set a trustworthy history boundary after the first committed write.
/// Ordinary edits preserve an existing boundary.
pub async fn record_history_start(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
    oid: &str,
    author_id: i64,
) -> Result<()> {
    sqlx::query(crate::sq(
        "UPDATE posts SET history_start_oid=$1 WHERE space=$2 AND category=$3 AND slug=$4 AND author_id=$5 AND history_start_oid IS NULL",
    ))
    .bind(oid)
    .bind(space)
    .bind(category)
    .bind(slug)
    .bind(author_id)
    .execute(pool)
    .await?;
    Ok(())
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
    let row: Option<(String,)> = sqlx::query_as(crate::sq(
        "SELECT title FROM posts WHERE space = $1 AND category = $2 AND slug = $3",
    ))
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
    pub visibility: PostVisibility,
    pub draft: bool,
    pub author_id: Option<i64>,
    pub publish_at: Option<String>,
}

/// Look up the RBAC-relevant metadata for a post.  Returns `Ok(None)` when
/// no row matches.  Used by handlers (e.g. the user-profile endpoint) that
/// need to project a contributor row onto `access::PostMeta` without paying
/// the cost of fetching the full `PostRow`.
pub async fn find_post_metadata(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<PostMetaRow>> {
    let row: Option<(String, bool, Option<i64>, Option<String>)> = sqlx::query_as(crate::sq(
        "SELECT visibility, draft, author_id, publish_at FROM posts
             WHERE space = $1 AND category = $2 AND slug = $3",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|(v, d, a, publish_at)| PostMetaRow {
        visibility: PostVisibility::from_stored(&v),
        draft: d,
        author_id: a,
        publish_at,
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
            "SELECT space, category, slug, visibility, draft, author_id, publish_at FROM posts WHERE {}",
            clauses.join(" OR "),
        );
        let sql = q(&raw);
        let mut query = sqlx::query_as::<_, (String, String, String, String, bool, Option<i64>, Option<String>)>(
            sqlx::AssertSqlSafe(sql),
        );
        for (space, category, slug) in chunk {
            query = query.bind(space).bind(category).bind(slug);
        }
        for (space, category, slug, visibility, draft, author_id, publish_at) in query.fetch_all(pool).await? {
            out.insert(
                (space, category, slug),
                PostMetaRow {
                    visibility: PostVisibility::from_stored(&visibility),
                    draft,
                    author_id,
                    publish_at,
                },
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

/// Like `list_tags` but restricted to listed spaces: tags of published public
/// posts in public spaces. Unlisted spaces and posts are left out, as from
/// the built site's feeds, sitemap and search.
/// A post with no matching space row is excluded because the public
/// visibility of its space cannot be established.
/// Used by the unauthenticated `GET /tags` endpoint.
pub async fn list_tags_public(pool: &Pool) -> Result<Vec<(String, i64)>> {
    #[cfg(feature = "sqlite")]
    let sql = q("SELECT t.value, COUNT(*) as cnt \
                 FROM posts p \
                 JOIN spaces s ON s.slug = p.space, \
                      json_each(p.tags) AS t \
                 WHERE p.visibility = 'public' \
                   AND p.draft = FALSE \
                   AND (p.publish_at IS NULL OR julianday(p.publish_at) <= julianday('now')) \
                   AND s.visibility = 'public' \
                 GROUP BY t.value \
                 ORDER BY t.value");

    #[cfg(feature = "postgres")]
    let sql = q("SELECT t.tag, COUNT(*) as cnt \
                 FROM posts p \
                 JOIN spaces s ON s.slug = p.space, \
                      unnest(p.tags) AS t(tag) \
                 WHERE p.visibility = 'public' \
                   AND p.draft = FALSE \
                   AND (p.publish_at IS NULL OR p.publish_at::timestamptz <= NOW()) \
                   AND s.visibility = 'public' \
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
    pool: &Pool,
    project_dir: &Path,
    codename: &str,
    space: &str,
    category: &str,
    slug: &str,
) {
    let repo_path = project_dir.join(".repos").join(codename);
    let rel = format!("{}/{}/{}.typ", space, category, slug);
    let commits = match sakka_git::log_for_path(&repo_path, &rel) {
        Ok(c) => c,
        Err(e) => {
            eprintln!(
                "log_for_path failed for {}/{}/{} in repo {}: {}",
                space, category, slug, codename, e
            );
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
        first_seen: i64,
        last_seen: i64,
        count: i64,
        display_name: Option<String>,
    }
    let mut by_identity: HashMap<String, ContribAgg> = HashMap::new();
    for c in commits {
        if c.email == "sakka@localhost" {
            continue;
        }
        let entry = by_identity.entry(c.email.clone()).or_insert(ContribAgg {
            first_seen: c.timestamp,
            last_seen: c.timestamp,
            count: 0,
            display_name: None,
        });
        if c.timestamp < entry.first_seen {
            entry.first_seen = c.timestamp;
        }
        if c.timestamp > entry.last_seen {
            entry.last_seen = c.timestamp;
        }
        entry.count += 1;
        if entry.display_name.is_none() && !c.author_name.is_empty() {
            entry.display_name = Some(c.author_name.clone());
        }
    }

    for (identity, agg) in by_identity {
        if let Err(e) = crate::post_contributors::record_edit_from_git(
            pool,
            space,
            category,
            slug,
            &identity,
            agg.display_name.as_deref(),
            agg.first_seen,
            agg.last_seen,
            agg.count,
        )
        .await
        {
            eprintln!(
                "post_contributors write failed for {}/{}/{} identity={}: {}",
                space, category, slug, identity, e
            );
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

    // Hold the same writer as address changes before observing filesystem paths.
    let mut tx = crate::content_references::begin_write(pool).await?;
    let mut contributor_updates = Vec::new();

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
        let rows: Vec<(String, String, String, i64, String)> = sqlx::query_as(crate::sq(
            "SELECT space, category, slug, file_mtime, date FROM posts",
        ))
        .fetch_all(&mut *tx)
        .await?;

        rows.into_iter()
            // Reindex old raw timestamps once, even when source files are unchanged.
            .filter(|(_, _, _, _, date)| {
                sakka_content::publication_date::index_value(date) == *date
            })
            .map(|(sp, cat, sl, mt, _)| ((sp, cat, sl), mt))
            .collect()
    };

    // Precompute space → codename lookup so we can find each post's git mirror
    // without an N+1 query inside the loop.
    let space_codenames: HashMap<String, Option<String>> = {
        let rows: Vec<(String, Option<String>)> =
            sqlx::query_as(crate::sq("SELECT slug, git_remote FROM spaces"))
                .fetch_all(&mut *tx)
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
        let (fm, _) = match parse_frontmatter_file(&raw, path) {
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

        mutations::upsert_in(&mut tx, &row).await?;

        // Reconcile wiki contributors from git history.  Local-only spaces
        // (no codename) have no git mirror, so they skip this step — web
        // edits write rows directly via the API handler.
        if let Some(project_dir) = content_dir.parent()
            && let Some(Some(codename)) = space_codenames.get(space)
        {
            contributor_updates.push((
                project_dir.to_owned(),
                codename.clone(),
                space.clone(),
                category.clone(),
                slug.clone(),
            ));
        }
    }

    // Delete DB rows for slugs no longer on disk.
    let on_disk_keys: HashSet<(String, String, String)> = on_disk
        .iter()
        .map(|(sp, cat, sl, _)| (sp.clone(), cat.clone(), sl.clone()))
        .collect();

    for key in db_mtimes.keys() {
        if !on_disk_keys.contains(key) {
            mutations::remove_in(
                &mut tx,
                &key.0,
                &key.1,
                &key.2,
                crate::content_references::ReferenceState::Deleted,
            )
            .await?;
        }
    }

    tx.commit().await?;
    for (project_dir, codename, space, category, slug) in contributor_updates {
        reconcile_contributors_from_git(pool, &project_dir, &codename, &space, &category, &slug)
            .await;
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
        visibility: fm.visibility,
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
        let row = sqlx::query_as::<_, (Option<String>, Option<String>)>(crate::sq(
            "SELECT parent_category, parent_slug
                  FROM posts
                 WHERE space = $1 AND category = $2 AND slug = $3",
        ))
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
/// routes. The frontend derives this client-side from the posts cache.
/// This helper exists for parity and future consumers.
pub async fn children_of(
    pool: &Pool,
    space: &str,
    parent_category: &str,
    parent_slug: &str,
) -> Result<Vec<PostRow>> {
    let rows = sqlx::query_as::<_, PostRow>(crate::sq(
        "SELECT * FROM posts
             WHERE space = $1
               AND parent_category = $2
               AND parent_slug = $3",
    ))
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
    sqlx::query(crate::sq(
        "UPDATE posts
              SET parent_slug = $1
            WHERE space = $2
              AND parent_category = $3
              AND parent_slug = $4",
    ))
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
    sqlx::query(crate::sq(
        "UPDATE posts
              SET parent_category = NULL,
                  parent_slug     = NULL
            WHERE space = $1
              AND parent_category = $2
              AND parent_slug = $3",
    ))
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
    sqlx::query(crate::sq(
        "UPDATE posts
              SET parent_category = $1
            WHERE space = $2
              AND parent_category = $3",
    ))
    .bind(new_category)
    .bind(space)
    .bind(old_category)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod row_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod visibility_tests;
