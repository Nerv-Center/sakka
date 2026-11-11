//! Filesystem indexing of legacy post sources. One unreadable or refused managed file
//! is logged and skipped; only a database failure stops a sync.
use super::*;

#[cfg(test)]
mod tests;

fn read_managed_source(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(
        bytes.len() <= 8 * 1024 * 1024,
        "External managed source exceeds 8 MiB"
    );
    Ok(String::from_utf8(bytes)?)
}

/// Walk `content_dir`, upsert changed posts, delete removed posts.
///
/// Files unchanged since the last sync (same `file_mtime`) are skipped.
pub async fn sync_from_dir(pool: &Pool, content_dir: &Path) -> Result<()> {
    let content = content_dir.to_path_buf();
    if !tokio::task::spawn_blocking(move || content.exists()).await? {
        return Ok(());
    }

    // Hold the same writer as address changes before observing filesystem paths.
    let mut tx = crate::content_references::begin_write(pool).await?;
    let mut contributor_updates = Vec::new();

    // Collect (space, category, slug, path) for all .typ files on disk, off
    // the runtime.
    let content = content_dir.to_path_buf();
    let on_disk = tokio::task::spawn_blocking(move || list_sources(&content)).await??;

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

    // Which sources belong to managed posts.
    let mut managed = Vec::with_capacity(on_disk.len());
    for (space, category, slug, _) in &on_disk {
        managed.push(super::managed::managed_at_in(&mut tx, space, category, slug).await?);
    }
    // Read what each source needs off the runtime, in the same order.
    let sources = on_disk
        .iter()
        .zip(&managed)
        .map(|((space, category, slug, path), post)| {
            let key = (space.clone(), category.clone(), slug.clone());
            (path.clone(), post.is_some(), db_mtimes.get(&key).copied())
        })
        .collect();
    let mut observations = observe_sources(sources);

    // Read and process one source at a time so source text never accumulates
    // across the corpus. The cursor owns only paths and stored metadata.
    for ((space, category, slug, path), post) in on_disk.iter().zip(managed) {
        let (remaining, observed) = tokio::task::spawn_blocking(move || {
            let observed = observations.next().expect("one observation per source");
            (observations, observed)
        })
        .await?;
        observations = remaining;
        let (mtime, raw) = match (post, observed) {
            (Some(post), Ok(Observed::Managed(raw))) => {
                let observed = crate::post_documents::proposals::observe_in(
                    &mut tx,
                    &post,
                    &crate::post_documents::PostLocation {
                        space: space.clone(),
                        category: category.clone(),
                        slug: slug.clone(),
                    },
                    &raw,
                )
                .await;
                match observed {
                    Err(error) if error.is_database_failure() => return Err(error.into()),
                    Err(error) => eprintln!(
                        "WARNING: managed source skipped by sync: {}: {}",
                        path.display(),
                        error.cause()
                    ),
                    Ok(()) => {}
                }
                continue;
            }
            (
                None,
                Ok(Observed::Changed {
                    mtime,
                    raw: Some(raw),
                }),
            ) => (mtime, raw),
            (Some(_), Err(error)) => {
                eprintln!(
                    "WARNING: managed source skipped by sync: {}: {error:#}",
                    path.display()
                );
                continue;
            }
            (None, Err(error)) => return Err(error),
            // Unchanged since the last sync, or unreadable.
            _ => continue,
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
        if !on_disk_keys.contains(key)
            && super::managed::managed_at_in(&mut tx, &key.0, &key.1, &key.2)
                .await?
                .is_none()
        {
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

/// One `.typ` source on disk: `(space, category, slug, path)`.
type Source = (String, String, String, std::path::PathBuf);

/// Every `.typ` source under `content_dir`, in directory order.
fn list_sources(content_dir: &Path) -> Result<Vec<Source>> {
    let mut on_disk: Vec<Source> = Vec::new();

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
    Ok(on_disk)
}

/// What the sync read from one source.
enum Observed {
    /// A managed post's external source text.
    Managed(String),
    /// A legacy source whose mtime matches the stored one.
    Unchanged,
    /// A legacy source whose mtime differs, with its text unless unreadable.
    Changed { mtime: i64, raw: Option<String> },
}

/// Lazily read each `(path, managed, stored mtime)` source in order: a managed
/// post's text (at most 8 MiB), or a legacy source's mtime and, when it
/// differs from the stored one, its text.
fn observe_sources(
    sources: Vec<(std::path::PathBuf, bool, Option<i64>)>,
) -> impl Iterator<Item = Result<Observed>> {
    sources.into_iter().map(|(path, managed, stored)| {
        if managed {
            return read_managed_source(&path).map(Observed::Managed);
        }
        let mtime = file_mtime_ms(&path)?;
        if stored == Some(mtime) {
            return Ok(Observed::Unchanged);
        }
        let raw = std::fs::read_to_string(&path).ok();
        Ok(Observed::Changed { mtime, raw })
    })
}
