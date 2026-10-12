use std::path::Path;

use anyhow::Result;

use crate::builder;
use sakka_db as db;

pub fn watch_and_rebuild(
    project_dir: &Path,
    queue: std::sync::Arc<builder::BuildQueue>,
    pool: db::Pool,
    handle: tokio::runtime::Handle,
) -> Result<()> {
    use notify::{Event, EventKind, RecursiveMode, Watcher};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let (tx, rx) = mpsc::channel();

    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        if let Ok(event) = res {
            match event.kind {
                EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) => {
                    let _ = tx.send(());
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

    let mut last_build = Instant::now();
    let debounce = Duration::from_millis(500);

    loop {
        if rx.recv().is_ok() {
            // Debounce: drain any additional events
            while rx.recv_timeout(debounce).is_ok() {}

            if last_build.elapsed() < debounce {
                continue;
            }

            tracing::info!("Change detected, rebuilding...");
            let result = handle.block_on(async {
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
            last_build = Instant::now();
        }
    }
}

/// Walk `content/` for scheduled posts that are due. Clear their `publish_at`
/// and return the number of posts updated, or `None` if no changes were made.
pub fn clear_due_publish_at(project_dir: &Path) -> Option<usize> {
    use chrono::Utc;
    use sakka_content::content::frontmatter::parse_frontmatter;

    let content_dir = project_dir.join("content");
    if !content_dir.exists() {
        return None;
    }

    let now = Utc::now();
    let mut count = 0;

    for entry in walkdir::WalkDir::new(&content_dir)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("typ") {
            continue;
        }

        let raw = match std::fs::read_to_string(path) {
            Ok(r) => r,
            Err(_) => continue,
        };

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
            && std::fs::write(path, content).is_ok() {
                count += 1;
            }
    }

    if count > 0 {
        Some(count)
    } else {
        None
    }
}
