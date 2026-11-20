//! Capture changed sources before requesting a build, without holding source
//! coordination while waiting for the output-generation writer.

use std::path::Path;

use anyhow::Result;

use crate::builder;
use sakka_db as db;
mod managed_events;

#[cfg(test)]
#[cfg(target_os = "linux")]
mod held_sync_tests;
#[cfg(test)]
mod recovery_tests;

async fn synchronize(
    renames: &mut managed_events::ManagedRenames,
    pool: &db::Pool,
    project: &Path,
    events: &[notify::Event],
) -> Result<()> {
    let _sources = crate::mutation_store::recovery::read(project, pool)
        .await
        .map_err(|error| anyhow::anyhow!("Cannot capture project sources ({})", error.status()))?;
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("watcher-capture", &project.to_string_lossy())
        .await;
    renames.process(pool, project, events).await?;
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

    let mut renames = managed_events::ManagedRenames::default();
    let debounce = Duration::from_millis(500);

    loop {
        if let Ok(first) = rx.recv() {
            let mut events = vec![first];
            while let Ok(event) = rx.recv_timeout(debounce) {
                events.push(event);
            }

            tracing::info!("Change detected, rebuilding...");
            let result = handle.block_on(async {
                synchronize(&mut renames, &pool, project_dir, &events).await?;
                queue.build().await
            });
            match result {
                Ok(report) => {
                    tracing::info!("Rebuild complete.");
                    for ex in &report.theme_exclusions {
                        tracing::warn!("Rebuild: theme '{}' excluded ({})", ex.theme, ex.reason);
                    }
                }
                Err(e) => tracing::error!("Rebuild failed: {}", e),
            }
        }
    }
}
