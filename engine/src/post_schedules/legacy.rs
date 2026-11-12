//! Legacy scheduled source publication excludes managed identities before reads.

use crate::api::ApiError;
use std::path::{Path, PathBuf};

pub(super) async fn publish_due(
    project: &Path,
    pool: &sakka_db::Pool,
    now: chrono::DateTime<chrono::Utc>,
) -> anyhow::Result<usize> {
    let project = project.to_owned();
    let pool = pool.clone();
    crate::mutation_store::operation::run(
        project.clone(),
        pool.clone(),
        move |operation| async move {
            // Address ownership must not change between exclusion and application.
            let mut tx = sakka_db::content_references::begin_write(&pool).await?;
            let locations = sakka_db::post_schedules::managed_locations(&mut *tx).await?;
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
            let mut changed = 0;
            loop {
                let (remaining, next) = tokio::task::spawn_blocking(move || {
                    let next = cursor.next();
                    (cursor, next)
                })
                .await?;
                cursor = remaining;
                let Some((path, raw)) = next else { break };
                if changed == 0 {
                    let receipt =
                        sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?;
                    operation.enlist(receipt).await?;
                }
                operation.write(&path, raw.as_bytes()).await?;
                changed += 1;
            }
            if changed != 0 {
                operation.finish(tx.commit().await).await?;
            } else {
                tx.rollback().await?;
            }
            Ok::<_, ApiError>(changed)
        },
    )
    .await
    .map_err(|error| anyhow::anyhow!("Scheduled source publication failed ({})", error.status()))
}

struct Cursor {
    entries: walkdir::IntoIter,
    managed: super::ManagedPostPaths,
    now: chrono::DateTime<chrono::Utc>,
}

impl Iterator for Cursor {
    type Item = (PathBuf, String);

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
            let Ok((mut frontmatter, body)) =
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
                .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
            else {
                continue;
            };
            if due > self.now {
                continue;
            }
            frontmatter.publish_at = None;
            if let Ok(raw) = frontmatter.serialize_with_body(&body) {
                return Some((path.to_owned(), raw));
            }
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
        let result = super::publish_due(project.path(), &pool, chrono::Utc::now()).await;
        assert!(
            result.is_err(),
            "legacy scheduler bypassed the filesystem receipt transaction"
        );
        assert_eq!(std::fs::read_to_string(source).unwrap(), raw);
    }
}
