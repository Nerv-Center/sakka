//! Capture changed sources before requesting a build, without holding source
//! coordination while waiting for the output-generation writer.

use std::path::Path;

use anyhow::Result;

use crate::builder;
use sakka_db as db;

#[cfg(test)]
#[cfg(target_os = "linux")]
mod held_sync_tests;
#[cfg(test)]
mod recovery_tests;

pub(crate) async fn synchronize(pool: &db::Pool, project: &Path) -> Result<()> {
    let _sources = crate::mutation_store::recovery::read(project, pool)
        .await
        .map_err(|error| anyhow::anyhow!("Cannot capture project sources ({})", error.status()))?;
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("watcher-capture", &project.to_string_lossy())
        .await;
    db::posts::sync_from_dir(pool, &project.join("content")).await
}

pub fn watch_and_rebuild(
    project_dir: &Path,
    queue: std::sync::Arc<builder::BuildQueue>,
    pool: db::Pool,
    handle: tokio::runtime::Handle,
) -> Result<()> {
    use notify::{Event, EventKind, RecursiveMode, Watcher};
    use std::sync::mpsc;
    use std::time::Duration;

    let (tx, rx) = mpsc::channel();

    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        if let Ok(event) = res {
            match event.kind {
                EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) => {
                    let _ = tx.send(event);
                }
                _ => {}
            }
        }
    })?;

    let content_dir = project_dir.join("content");
    let themes_dir = project_dir.join("themes");
    let lib_dir = project_dir.join("lib");

    if content_dir.exists() {
        watcher.watch(&content_dir, RecursiveMode::Recursive)?;
    }
    if themes_dir.exists() {
        watcher.watch(&themes_dir, RecursiveMode::Recursive)?;
    }
    if lib_dir.exists() {
        watcher.watch(&lib_dir, RecursiveMode::Recursive)?;
    }

    let debounce = Duration::from_millis(500);

    loop {
        if rx.recv().is_ok() {
            while rx.recv_timeout(debounce).is_ok() {}

            tracing::info!("Change detected, rebuilding...");
            let result = handle.block_on(async {
                synchronize(&pool, project_dir).await?;
                queue.build().await
            });
            match result {
                Ok(report) => {
                    tracing::info!("Rebuild complete.");
                    for ex in &report.theme_exclusions {
                        tracing::warn!("Rebuild: theme '{}' excluded ({})", ex.theme, ex.reason);
                    }
                    for post in &report.invalid_publish_times {
                        tracing::warn!(
                            "Rebuild: post {} hidden, publish_at {:?} is not an RFC 3339 time with a timezone",
                            post.post,
                            post.publish_at
                        );
                    }
                }
                Err(e) => tracing::error!("Rebuild failed: {}", e),
            }
        }
    }
}
