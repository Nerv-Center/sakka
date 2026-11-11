use std::path::Path;

use anyhow::Result;

use crate::builder;
use sakka_db as db;
mod managed_events;

#[cfg(all(test, target_os = "linux"))]
mod held_sync_tests;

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
                renames.process(&pool, project_dir, &events).await?;
                db::posts::sync_from_dir(&pool, &project_dir.join("content")).await?;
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

/// Walk `content/` for scheduled posts that are due. Clear their `publish_at`
/// and return the number of posts updated, or `None` if no changes were made.
pub fn clear_due_publish_at(
    project_dir: &Path,
    managed: &crate::post_schedules::ManagedPostPaths,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<usize> {
    use sakka_content::content::frontmatter::parse_frontmatter;
    use std::io::{Read, Seek, Write};

    let content_dir = project_dir.join("content");
    if !content_dir.exists() {
        return None;
    }

    let mut count = 0;

    for entry in walkdir::WalkDir::new(&content_dir)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("typ") {
            continue;
        }

        if managed.contains_path(path) {
            continue;
        }
        // Inspect the opened object before reading bytes. Holding this handle
        // also prevents a later path replacement from redirecting the write.
        let mut file = match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
        {
            Ok(file) => file,
            Err(_) => continue,
        };
        if managed.contains_file(&file) {
            continue;
        }
        let mut raw = String::new();
        if file.read_to_string(&mut raw).is_err() {
            continue;
        }

        let (mut fm, body) = match parse_frontmatter(&raw) {
            Ok(r) => r,
            Err(_) => continue,
        };

        // Only process non-draft posts with a past/current publish_at
        if fm.draft {
            continue;
        }

        let publish_at = match &fm.publish_at {
            Some(s) => s,
            None => continue,
        };

        let dt = match chrono::DateTime::parse_from_rfc3339(publish_at) {
            Ok(dt) => dt,
            Err(_) => continue,
        };

        if dt > now {
            continue;
        }

        // Due — clear publish_at and rewrite the file
        fm.publish_at = None;
        if let Ok(content) = fm.serialize_with_body(&body)
            && file.rewind().is_ok()
            && file.set_len(0).is_ok()
            && file.write_all(content.as_bytes()).is_ok()
        {
            count += 1;
        }
    }

    if count > 0 { Some(count) } else { None }
}
