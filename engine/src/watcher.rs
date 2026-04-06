use std::path::Path;

use anyhow::Result;

use crate::builder;
use sakka_security::crawlers::CrawlerPolicy;
use sakka_db as db;

pub fn watch_and_rebuild(
    project_dir: &Path,
    output_dir: &Path,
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
            let overrides = handle.block_on(
                sakka_db::settings::get_site_overrides(&pool)
            ).unwrap_or_default();
            let spoiler_labels_json = {
                use sakka_db::settings as s;
                let translations = handle.block_on(s::get(&pool, s::SP_REVEAL_TRANSLATIONS))
                    .ok().flatten().filter(|s| !s.is_empty() && s != "{}");
                let single_label = handle.block_on(s::get(&pool, s::SP_REVEAL_LABEL))
                    .ok().flatten().filter(|s| !s.is_empty());
                match (translations, single_label) {
                    (Some(json), _) => json,
                    (None, Some(label)) => serde_json::json!({"en": label}).to_string(),
                    _ => sakka_content::compiler::typst_compiler::default_spoiler_labels_json(),
                }
            };
            let home_sections = {
                let ht = handle.block_on(sakka_db::theme_assignments::resolve(&pool, "homepage"))
                    .unwrap_or_else(|_| "vanilla-base".to_string());
                handle.block_on(sakka_db::theme_configs::get(&pool, &ht, "portal", "sections"))
                    .ok()
                    .flatten()
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| r#"[{"type":"spaces"}]"#.to_string())
            };
            let canary = {
                let ps = handle.block_on(db::settings::crawler_policy(&pool));
                let policy = CrawlerPolicy::from_str_lossy(&ps);
                let flags = if policy == CrawlerPolicy::Custom {
                    let settings = handle.block_on(db::settings::crawler_custom_flags(&pool));
                    sakka_security::crawlers::CrawlerFlags::from_db_settings(&settings)
                } else {
                    sakka_security::crawlers::CrawlerFlags::from_policy(policy)
                };
                if sakka_security::crawlers::canary_active(&flags) {
                    Some(handle.block_on(db::settings::canary_secret(&pool)))
                } else {
                    None
                }
            };
            // Read contacts page data for watcher rebuilds
            let contacts_data = {
                use sakka_db::settings as s;
                let links = handle.block_on(s::get(&pool, s::CONTACTS_LINKS)).unwrap_or(None);
                let path = handle.block_on(s::get(&pool, s::CONTACTS_PATH)).unwrap_or(None);
                match links {
                    Some(links_json) if !links_json.is_empty() && links_json != "[]" => {
                        Some(builder::ContactsPageData {
                            path: path.unwrap_or_else(|| "contact".into()),
                            title: handle.block_on(s::get(&pool, s::CONTACTS_TITLE)).unwrap_or(None).unwrap_or_else(|| "Contact".into()),
                            bio: handle.block_on(s::get(&pool, s::CONTACTS_BIO)).unwrap_or(None).unwrap_or_default(),
                            links_json,
                            in_nav: handle.block_on(s::get(&pool, s::CONTACTS_IN_NAV)).unwrap_or(None).map(|v| v == "true").unwrap_or(false),
                        })
                    }
                    _ => None,
                }
            };
            // Pre-load space/category metadata from DB
            let preloaded = {
                use sakka_content::content::graph::PreloadedConfig;
                use sakka_content::content::space::SpaceConfig;
                use sakka_content::content::category::CategoryConfig;

                let space_rows = handle.block_on(db::spaces::list(&pool)).unwrap_or_default();
                let mut spaces = std::collections::HashMap::new();
                let mut categories = std::collections::HashMap::new();

                for sr in &space_rows {
                    let sections = sr.sections_json.as_deref()
                        .and_then(|json| serde_json::from_str(json).ok());
                    spaces.insert(sr.slug.clone(), SpaceConfig {
                        name: sr.name.clone(), description: sr.description.clone(),
                        theme: sr.theme.clone(), space_type: sr.space_type.clone(),
                        layout: sr.layout.clone(), sections, cover: sr.cover.clone(),
                        cover_display: sr.cover_display.clone(), visibility: sr.visibility.clone(),
                        default_visibility: sr.default_visibility.clone(),
                        default_license: sr.default_license.clone(),
                        backend_name: sr.backend_name.clone(),
                    });
                    let cat_rows = handle.block_on(db::categories::list(&pool, &sr.slug)).unwrap_or_default();
                    for cr in cat_rows {
                        categories.insert((sr.slug.clone(), cr.slug.clone()), CategoryConfig {
                            name: cr.name, description: cr.description, icon: cr.icon, color: cr.color,
                        });
                    }
                }
                PreloadedConfig { spaces, categories }
            };
            match builder::build(project_dir, output_dir, false, &overrides, &spoiler_labels_json, &home_sections, contacts_data.as_ref(), &[], canary.as_deref(), false, Some(&preloaded)) {
                Ok(()) => {
                    tracing::info!("Rebuild complete.");
                    let content_dir = project_dir.join("content");
                    if let Err(e) = handle.block_on(db::posts::sync_from_dir(&pool, &content_dir)) {
                        tracing::warn!("DB sync after rebuild failed: {}", e);
                    }
                    if let Err(e) = handle.block_on(
                        builder::append_component_vars_pub(output_dir, &pool)
                    ) {
                        tracing::warn!("Component CSS generation failed: {}", e);
                    }
                    if let Err(e) = handle.block_on(
                        builder::write_custom_snippets_pub(output_dir, &pool, project_dir)
                    ) {
                        tracing::warn!("Custom snippets generation failed: {}", e);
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
