//! Legacy scheduled source publication excludes managed identities before reads,
//! and publishes a post only while its stored author may still write it. A
//! refused post keeps its `publish_at`. A post whose author is disabled also
//! becomes a draft, so it needs explicit rescheduling.

use crate::api::ApiError;
use sakka_content::content::frontmatter::Frontmatter;
use std::path::{Path, PathBuf};

/// The source files one tick rewrote.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Rewritten {
    pub published: usize,
    /// Posts turned into drafts because their author is disabled.
    pub blocked: usize,
}

pub(super) async fn publish_due(
    project: &Path,
    pool: &sakka_db::Pool,
    now: jiff::Timestamp,
) -> anyhow::Result<Rewritten> {
    let project = project.to_owned();
    let pool = pool.clone();
    crate::mutation_store::operation::run(
        project.clone(),
        pool.clone(),
        move |operation| async move {
            // Address ownership must not change between exclusion and application.
            let mut tx = sakka_db::content_references::begin_write(&pool).await?;
            let locations = sakka_db::post_schedules::managed_locations(&mut *tx).await?;
            let content = project.join("content");
            let mut cursor = tokio::task::spawn_blocking(move || {
                let managed = super::ManagedPostPaths::new(&project, &locations);
                Cursor {
                    entries: walkdir::WalkDir::new(project.join("content"))
                        .follow_links(false)
                        .into_iter(),
                    managed,
                    now,
                }
            })
            .await?;
            let mut rewritten = Rewritten::default();
            loop {
                let (remaining, next) = tokio::task::spawn_blocking(move || {
                    let next = cursor.next();
                    (cursor, next)
                })
                .await?;
                cursor = remaining;
                let Some(DuePost {
                    path,
                    mut frontmatter,
                    body,
                }) = next
                else {
                    break;
                };
                let mut blocked = false;
                if let Some((space, category, slug)) = post_location(&content, &path)
                    && !sakka_db::post_schedules::legacy_publication_allowed(
                        &mut tx, space, category, slug,
                    )
                    .await?
                {
                    tracing::warn!(
                        path = %path.display(),
                        "scheduled publication refused: the post's author cannot write it"
                    );
                    blocked = sakka_db::post_schedules::block_for_disabled_author(
                        &mut tx, space, category, slug,
                    )
                    .await?;
                    if !blocked {
                        continue;
                    }
                }
                if blocked {
                    frontmatter.draft = true;
                } else {
                    frontmatter.publish_at = None;
                }
                let Ok(raw) = frontmatter.serialize_with_body(&body) else {
                    continue;
                };
                if rewritten == Rewritten::default() {
                    let receipt =
                        sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?;
                    operation.enlist(receipt).await?;
                }
                operation.write(&path, raw.as_bytes()).await?;
                if blocked {
                    rewritten.blocked += 1;
                } else {
                    rewritten.published += 1;
                }
            }
            if rewritten != Rewritten::default() {
                operation.finish(tx.commit().await).await?;
            } else {
                tx.rollback().await?;
            }
            Ok::<_, ApiError>(rewritten)
        },
    )
    .await
    .map_err(|error| anyhow::anyhow!("Scheduled source publication failed ({})", error.status()))
}

/// The `(space, category, slug)` a post file at `content/<space>/<category>/<slug>.typ`
/// is indexed under; `None` for a file at any other depth, which no post row names.
fn post_location<'a>(content: &Path, path: &'a Path) -> Option<(&'a str, &'a str, &'a str)> {
    let relative = path.strip_prefix(content).ok()?;
    let mut parts = relative.iter().map(|part| part.to_str());
    let (Some(Some(space)), Some(Some(category)), Some(Some(_)), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    Some((space, category, relative.file_stem()?.to_str()?))
}

/// A file post whose publish time has passed.
struct DuePost {
    path: PathBuf,
    frontmatter: Frontmatter,
    body: String,
}

struct Cursor {
    entries: walkdir::IntoIter,
    managed: super::ManagedPostPaths,
    now: jiff::Timestamp,
}

impl Iterator for Cursor {
    type Item = DuePost;

    fn next(&mut self) -> Option<Self::Item> {
        use std::io::Read;
        for entry in self.entries.by_ref().filter_map(Result::ok) {
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("typ")
                || self.managed.contains_path(path)
                || !crate::project_lock::ordinary(path)
                    .ok()
                    .flatten()
                    .is_some_and(|metadata| metadata.is_file())
            {
                continue;
            }
            // Keep the existing writable-object check and physical identity
            // exclusion before reading any managed alias's source contents.
            let Ok(mut file) = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(path)
            else {
                continue;
            };
            if self.managed.contains_file(&file) {
                continue;
            }
            const LIMIT: u64 = 8 * 1024 * 1024;
            let mut raw = String::new();
            if (&mut file)
                .take(LIMIT + 1)
                .read_to_string(&mut raw)
                .is_err()
                || raw.len() as u64 > LIMIT
            {
                continue;
            }
            let Ok((frontmatter, body)) =
                sakka_content::content::frontmatter::parse_frontmatter(&raw)
            else {
                continue;
            };
            if frontmatter.draft {
                continue;
            }
            let Some(due) = frontmatter
                .publish_at
                .as_deref()
                .and_then(|value| sakka_content::dates::parse_rfc3339(value).ok())
            else {
                continue;
            };
            if due.is_after(self.now) {
                continue;
            }
            return Some(DuePost {
                path: path.to_owned(),
                frontmatter,
                body,
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn legacy_schedule_commit_failure_restores_its_source() {
        let project = tempfile::tempdir().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let source = project.path().join("content/news/general/scheduled.typ");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        let raw = "---\ntitle='Scheduled'\ndate='2026-01-01'\npublish_at='2020-01-01T00:00:00Z'\n---\nBody";
        std::fs::write(&source, raw).unwrap();
        crate::mutation_store::test_support::fail_file_commits(&pool).await;
        let result = super::publish_due(project.path(), &pool, sakka_content::dates::now()).await;
        assert!(
            result.is_err(),
            "legacy scheduler bypassed the filesystem receipt transaction"
        );
        assert_eq!(std::fs::read_to_string(source).unwrap(), raw);
    }
}
