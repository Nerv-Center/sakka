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
            // Home sections are instance data (settings), not theme data.
            let home_sections = handle.block_on(sakka_db::settings::home_sections(&pool));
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
            // Pre-load space/category metadata from DB
            let preloaded = {
                use sakka_content::content::graph::PreloadedConfig;
                use sakka_content::content::space::SpaceConfig;
                use sakka_content::content::category::CategoryConfig;

                let space_rows = handle.block_on(db::spaces::list(&pool)).unwrap_or_default();
                let mut spaces = std::collections::HashMap::new();
                let mut categories = std::collections::HashMap::new();
                // theme -> its cards `image_style` (the theme-default card
                // style), cached per rebuild — mirrors the builder.
                let mut card_default_by_theme: std::collections::HashMap<String, Option<String>> =
                    std::collections::HashMap::new();

                for sr in &space_rows {
                    let sections = sr.sections_json.as_deref()
                        .and_then(|json| serde_json::from_str(json).ok());
                    // `resolve` falls back to the default-scope assignment, so
                    // this is the space's EFFECTIVE theme.
                    let space_theme = handle.block_on(
                        db::theme_assignments::resolve(&pool, &format!("space.{}", sr.slug))
                    ).ok();
                    let cover_focal = sr.cover_remix_id.and_then(|rid| {
                        handle.block_on(db::media_remixes::get(&pool, rid)).ok().flatten()
                            .and_then(|r| {
                                let t: serde_json::Value = serde_json::from_str(&r.transforms).ok()?;
                                t.get("focal")?.as_str().map(|s| s.to_string())
                            })
                    });
                    let eff_theme = space_theme.clone().unwrap_or_else(|| "vanilla-base".to_string());
                    let theme_card_default = match card_default_by_theme.get(&eff_theme) {
                        Some(v) => v.clone(),
                        None => {
                            let v = handle.block_on(
                                db::theme_configs::get(&pool, &eff_theme, "component", "cards")
                            ).ok().flatten()
                                .and_then(|cfg| cfg.get("image_style").and_then(|s| s.as_str()).map(String::from))
                                .or_else(|| {
                                    sakka_content::render::manifest::ThemeManifest::load(
                                        &project_dir.join("themes").join(&eff_theme),
                                    )
                                    .ok().flatten()
                                    .and_then(|m| m.components.get("cards").and_then(|c| c.get("image_style")).cloned())
                                });
                            card_default_by_theme.insert(eff_theme, v.clone());
                            v
                        }
                    };
                    spaces.insert(sr.slug.clone(), SpaceConfig {
                        name: sr.name.clone(), description: sr.description.clone(),
                        theme: space_theme, space_type: sr.space_type.clone(),
                        layout: sr.layout.clone(), sections, cover: sr.cover.clone(),
                        cover_focal,
                        cover_video: sr.cover_video.clone(),
                        theme_card_default,
                        card_label: sr.card_label.clone(),
                        accent_color: sr.accent_color.clone(),
                        card_source: sr.card_source.clone(),
                        card_animation: sr.card_animation.clone(),
                        visibility: sr.visibility.clone(),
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
                let structure_by_theme =
                    handle.block_on(builder::resolve_structure_by_theme(project_dir, &pool));
                PreloadedConfig { spaces, categories, structure_by_theme }
            };
            // Load standalone pages from DB for watcher rebuilds.
            let standalone_pages: Vec<builder::PageData> = {
                let rows = handle.block_on(db::pages::list_full(&pool)).unwrap_or_default();
                rows.into_iter().map(|r| builder::PageData {
                    slug: r.slug, title: r.title, mode: r.mode,
                    body: r.body, layout: r.layout, in_nav: r.in_nav,
                }).collect()
            };
            match builder::build(project_dir, output_dir, false, &overrides, &spoiler_labels_json, &home_sections, &standalone_pages, canary.as_deref(), false, Some(&preloaded), &std::collections::HashMap::new()) {
                Ok(report) => {
                    tracing::info!("Rebuild complete.");
                    for ex in &report.theme_exclusions {
                        tracing::warn!("Rebuild: theme '{}' excluded ({})", ex.theme, ex.reason);
                    }
                    let content_dir = project_dir.join("content");
                    if let Err(e) = handle.block_on(db::posts::sync_from_dir(&pool, &content_dir)) {
                        tracing::warn!("DB sync after rebuild failed: {}", e);
                    }
                    if let Err(e) = handle.block_on(
                        builder::append_component_vars_pub(output_dir, &project_dir.join("themes"), &pool)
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
