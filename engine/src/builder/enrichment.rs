//! Loads database build settings and enriches rendered output asynchronously.

mod components;
mod media;
pub(super) use components::append_component_vars;

use crate::builder::BuildReport;
use crate::builder::PageData;
use crate::builder::ThemeExclusion;
use crate::builder::assets::refresh_appended_static_variants;
use crate::builder::assets::refresh_precompressed_variants;
use crate::builder::pipeline;
use crate::builder::render::render_with_portals;
use crate::publication::BuildGeneration;
use anyhow::Result;
use sakka_content::compiler::typst_compiler::default_spoiler_labels_json;
use sakka_content::render::library_media::MediaAddresses;
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;

#[derive(Debug)]
pub(super) struct ActivatedBuildError(anyhow::Error);
impl ActivatedBuildError {
    pub(super) fn new(error: anyhow::Error) -> Self {
        Self(error)
    }
}
impl std::fmt::Display for ActivatedBuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Published generation needs export recovery: {}", self.0)
    }
}
impl std::error::Error for ActivatedBuildError {}

/// Resolve one scope's effective theme from `theme_assignments`, falling
/// back to `default_theme` when the assigned slug has no directory under
/// `themes/` (e.g. the theme was deleted after being assigned) — and, from
/// that EFFECTIVE theme, its default card style (`[components.cards]
/// image_style`, DB override wins over the theme's own manifest).
///
/// Extracted out of `build_async`'s preload loop so both halves of what a
/// dangling assignment breaks are independently testable. The directory
/// check is what stops the space's theme from being a bare dangling slug at
/// all — `TemplateEngine::load_lenient` would also catch it one layer later
/// via its own exclusion mechanism, so a regression here doesn't fail the
/// build or even change which template renders. But `theme_card_default` has
/// no such backstop: a regression here silently drops the space's card style
/// with no error, no warning, and no test failure unless something asserts
/// on it directly — which is exactly what this function exists to let a test
/// do without standing up a full `build_async` + rendered-HTML round trip.
///
/// Returns `(effective theme, that theme's default card style, an exclusion
/// notice if the assignment was dangling)`.
pub(super) async fn resolve_space_theme(
    pool: &sakka_db::Pool,
    themes_dir: &Path,
    scope: &str,
    default_theme: &str,
    card_default_by_theme: &mut std::collections::HashMap<String, Option<String>>,
) -> Result<(Option<String>, Option<String>, Option<ThemeExclusion>)> {
    let assigned = sakka_db::theme_assignments::get(pool, scope)
        .await?
        .unwrap_or_else(|| default_theme.to_string());
    let assigned_exists = crate::site_themes::theme_exists(themes_dir, &assigned).await;
    let (space_theme, notice) = match assigned {
        slug if assigned_exists => (Some(slug), None),
        slug => {
            let reason = format!(
                "theme assignment for scope '{scope}' points to missing theme '{slug}'; falling back to default theme '{default_theme}'"
            );
            tracing::warn!("{reason}");
            let notice = ThemeExclusion {
                theme: slug.clone(),
                reason,
            };
            (Some(default_theme.to_string()), Some(notice))
        }
    };

    // The effective theme's default card style — the theme-default card
    // structure: the DB cards config, else the theme's manifest
    // [components.cards] declaration.
    let eff_theme = space_theme
        .clone()
        .unwrap_or_else(|| "vanilla-base".to_string());
    let theme_card_default = match card_default_by_theme.get(&eff_theme) {
        Some(v) => v.clone(),
        None => {
            let stored = sakka_db::theme_configs::get(pool, &eff_theme, "component", "cards")
                .await?
                .and_then(|cfg| {
                    cfg.get("image_style")
                        .and_then(|s| s.as_str())
                        .map(String::from)
                });
            let v = match stored {
                Some(style) => Some(style),
                None => {
                    let theme_dir = themes_dir.join(&eff_theme);
                    tokio::task::spawn_blocking(move || {
                        sakka_content::render::manifest::ThemeManifest::load(&theme_dir)
                    })
                    .await?
                    .ok()
                    .flatten()
                    .and_then(|m| {
                        m.components
                            .get("cards")
                            .and_then(|c| c.get("image_style"))
                            .cloned()
                    })
                }
            };
            card_default_by_theme.insert(eff_theme, v.clone());
            v
        }
    };

    Ok((space_theme, theme_card_default, notice))
}

pub(super) async fn build_in_generation(
    project_dir: PathBuf,
    generation: BuildGeneration,
    include_drafts: bool,
    pool: sakka_db::Pool,
    local_media_backends: Option<std::collections::HashSet<String>>,
    input: Option<sakka_db::publications::Input>,
) -> Result<BuildReport> {
    let sources = std::sync::Arc::new(
        crate::mutation_store::recovery::read(&project_dir, &pool)
            .await
            .map_err(crate::builder::publications::mutation_error)?,
    );
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause(
        "build-source-capture",
        &project_dir.to_string_lossy(),
    )
    .await;
    // Initialize persistent defaults before capturing public inputs. The reads
    // below must still invalidate the build if another writer changes them.
    prepare_build_settings(&pool).await?;
    let public_revision = sakka_db::build_revision::read(&pool).await?;
    let output_dir = generation.path().to_path_buf();
    let mut post_override = None;
    let mut post_removal = None;
    let mut home_override = None;
    let (page_override, sidebar_override, portal_override, owned_override, navigation_override) =
        match input {
            Some(sakka_db::publications::Input::Page(page)) => (Some(page), None, None, None, None),
            Some(sakka_db::publications::Input::Sidebar(sidebar)) => {
                (None, Some(sidebar), None, None, None)
            }
            Some(sakka_db::publications::Input::SpacePortal(portal)) => {
                (None, None, Some(portal), None, None)
            }
            Some(sakka_db::publications::Input::SpacePage(page)) => {
                (None, None, None, Some(page), None)
            }
            Some(sakka_db::publications::Input::SpaceNavigation(navigation)) => {
                (None, None, None, None, Some(navigation))
            }
            Some(sakka_db::publications::Input::PostRemoval(removal)) => {
                post_removal = Some(removal.post_id);
                (None, None, None, None, None)
            }
            Some(sakka_db::publications::Input::Post(post)) => {
                post_override = Some(post);
                (None, None, None, None, None)
            }
            Some(sakka_db::publications::Input::HomePortal(home)) => {
                home_override = Some(home);
                (None, None, None, None, None)
            }
            None => (None, None, None, None, None),
        };
    let active_post = post_override.as_ref().map(|input| input.post_id.clone());
    let mut selected_posts =
        sakka_db::publications::posts::list_published_inputs(&pool, post_override.as_ref()).await?;
    if let Some(post) = post_removal {
        selected_posts.posts.retain(|input| input.post_id != post);
    }
    let post_inputs = std::sync::Arc::new(selected_posts);
    let mut owned = sakka_content::navigation::identity::OwnedSnapshots {
        portals: vec![],
        pages: sakka_db::space_pages::list_published(&pool).await?,
        navigation: sakka_db::space_navigation::list_published(&pool).await?,
        references: sakka_db::space_exports::references(&pool).await?,
    };
    if let Some(page) = owned_override {
        owned.pages.retain(|p| p.key != page.key);
        owned.pages.push(page);
    }
    for page in &owned.pages {
        let reference = owned
            .references
            .iter_mut()
            .find(|r| r.key == page.key)
            .ok_or_else(|| anyhow::anyhow!("Published page identity is missing"))?;
        reference.slug = page.draft.slug.clone();
    }
    if let Some(navigation) = navigation_override {
        owned.navigation.retain(|n| n.space != navigation.space);
        owned.navigation.push(navigation);
    }
    let mut portals = sakka_db::space_portals::list_published(&pool).await?;
    if let Some(portal) = portal_override {
        portals.retain(|existing| existing.space != portal.space);
        portals.push(portal);
    }
    owned.portals = portals.clone();
    let mut sidebar_snapshots = sakka_db::sidebars::list_published(&pool).await?;
    if let Some(sidebar) = sidebar_override {
        sidebar_snapshots.retain(|s| s.slug != sidebar.slug);
        sidebar_snapshots.push(sidebar);
    }
    let snippets: Vec<sakka_content::page_document::ManagedSnippet> =
        serde_json::from_str(&sakka_db::settings::build::custom_snippets_migrated(&pool).await?)?;
    let config = crate::site_config::load(&project_dir).await?;
    // The server passes the list it computed at boot from the configuration
    // its media backends were created from; other callers take it from the
    // configuration this build loads.
    let local_media_backends =
        local_media_backends.unwrap_or_else(|| sakka_media::local_backend_names(&config.media));
    let shared_sidebars = std::sync::Arc::new(
        crate::builder::shared_sidebars(
            sidebar_snapshots,
            snippets.clone(),
            config.security.allow_custom_js,
            false,
            None,
        )
        .await?,
    );
    let minify = true;
    let mut overrides = sakka_db::settings::get_site_overrides(&pool).await?;
    // The site and homepage themes, from the same sakka.toml and overrides
    // the render uses.
    let site = crate::site_themes::SiteThemes::from(&config, &overrides)
        .with_rendered_homepage(&project_dir.join("themes"))
        .await;
    let spoiler_labels_json = build_spoiler_labels_json(&pool, &site.default).await?;
    // The home is the published home Portal, or this operation's revision.
    // Until startup has moved the legacy setting, convert it in memory.
    let home = match home_override {
        Some(home) => home.draft.document,
        None => match sakka_db::home_portal::published(&pool).await? {
            Some(home) => home.draft.document,
            None => {
                tracing::warn!(
                    "The home Portal has no published version; rendering the home from the home.sections setting"
                );
                sakka_db::home_portal::legacy_document(&pool).await?
            }
        },
    };
    // Read canary secret + policy to decide whether to inject canary tokens
    let policy_str = sakka_db::settings::build::crawler_policy(&pool).await?;
    let policy = mamori::crawlers::CrawlerPolicy::from_str_lossy(&policy_str);
    let flags = if policy == mamori::crawlers::CrawlerPolicy::Custom {
        let settings = sakka_db::settings::build::crawler_custom_flags(&pool).await?;
        mamori::crawlers::CrawlerFlags::from_db_settings(&settings)
    } else {
        mamori::crawlers::CrawlerFlags::from_policy(policy)
    };
    let canary = if mamori::crawlers::canary_active(&flags) {
        Some(sakka_db::settings::build::canary_secret(&pool).await?)
    } else {
        None
    };
    // Custom nav links — instance data (settings), not theme data.
    if let Some(json) = sakka_db::settings::get(&pool, sakka_db::settings::NAV_LINKS).await?
        && !json.is_empty()
        && json != "[]"
        && let Ok(links) = serde_json::from_str::<Vec<sakka_content::config::NavLink>>(&json)
    {
        overrides.nav_links = Some(links);
    }

    // Standalone pages
    let standalone_pages: Vec<PageData> = {
        let mut rows = sakka_db::pages::list_full(&pool).await?;
        if let Some(page) = page_override {
            let mut row = sakka_db::pages::get_by_slug(&pool, &page.slug)
                .await?
                .ok_or_else(|| anyhow::anyhow!("Requested page no longer exists"))?;
            row.title = page.draft.title;
            row.in_nav = page.draft.in_nav;
            row.nav_order = page.draft.nav_order;
            row.body = serde_json::to_string(&page.draft.document)?;
            rows.retain(|existing| existing.slug != page.slug);
            rows.push(row);
            rows.sort_by(|a, b| {
                a.nav_order
                    .cmp(&b.nav_order)
                    .then_with(|| a.title.cmp(&b.title))
            });
        }
        let snippets = std::sync::Arc::new(snippets.clone());
        rows.into_iter()
            .map(|r| PageData {
                slug: r.slug,
                title: r.title,
                mode: r.mode,
                body: r.body,
                layout: r.layout,
                in_nav: r.in_nav,
                snippets: std::sync::Arc::clone(&snippets),
            })
            .collect()
    };

    // Resolve each on-disk theme's structural-variant values (manifest defaults
    // ⊕ its `"structure"` default-scope override) so per-scope structure
    // overrides reach the rendered site as `<body data-<key>="<value>">`.
    let structure_by_theme = resolve_structure_by_theme(&project_dir, &pool).await?;

    let themes_dir = project_dir.join("themes");
    // A dangling space assignment (below) falls back onto the exact theme
    // the build uses as its anchor.
    let default_theme = site.default.clone();

    // Theme assignments that turned out to be dangling (a scope's assigned
    // slug has no directory under themes/) — collected during preload below,
    // merged into the returned BuildReport alongside any theme
    // `TemplateEngine::load_lenient` itself excludes during `build()`.
    let mut dangling_notices: Vec<ThemeExclusion> = Vec::new();

    // Pre-load space/category metadata from DB for the content graph
    let preloaded = {
        use sakka_content::content::category::CategoryConfig;
        use sakka_content::content::graph::PreloadedConfig;
        use sakka_content::content::space::SpaceConfig;

        let space_rows = sakka_db::spaces::list(&pool).await?;
        let mut spaces = std::collections::HashMap::new();
        let mut categories = std::collections::HashMap::new();
        // theme -> its cards `image_style` (the theme-default card style),
        // cached so N spaces on one theme cost one config lookup.
        let mut card_default_by_theme: std::collections::HashMap<String, Option<String>> =
            std::collections::HashMap::new();
        let covers: Vec<String> = space_rows
            .iter()
            .filter_map(|row| row.cover.clone())
            .collect();
        let library_focal = crate::media_read::library_focals(&pool, &covers).await?;

        for sr in &space_rows {
            let sections = sr
                .sections_json
                .as_deref()
                .and_then(|json| serde_json::from_str(json).ok());
            // Prefer a linked remix focal point, then the library value.
            let remix_focal = if let Some(rid) = sr.cover_remix_id {
                sakka_db::media_remixes::get(&pool, rid)
                    .await?
                    .and_then(|r| {
                        let t: serde_json::Value = serde_json::from_str(&r.transforms).ok()?;
                        t.get("focal")?.as_str().map(|s| s.to_string())
                    })
            } else {
                None
            };
            let cover_focal = remix_focal.or_else(|| {
                sr.cover
                    .as_ref()
                    .and_then(|cover| library_focal.get(cover).cloned())
            });

            // Resolve theme from theme_assignments (single source of truth),
            // falling back to the site default when the assignment is
            // dangling — see `resolve_space_theme`'s own doc comment.
            let scope = format!("space.{}", sr.slug);
            let (space_theme, theme_card_default, notice) = resolve_space_theme(
                &pool,
                &themes_dir,
                &scope,
                &default_theme,
                &mut card_default_by_theme,
            )
            .await?;
            if let Some(notice) = notice {
                dangling_notices.push(notice);
            }

            spaces.insert(
                sr.slug.clone(),
                SpaceConfig {
                    name: sr.name.clone(),
                    description: sr.description.clone(),
                    theme: space_theme,
                    space_type: sr.space_type.clone(),
                    layout: sr.layout.clone(),
                    sections,
                    cover: sr.cover.clone(),
                    cover_focal,
                    cover_video: sr.cover_video.clone(),
                    theme_card_default,
                    card_label: sr.card_label.clone(),
                    accent_color: sr.accent_color.clone(),
                    card_source: sr.card_source.clone(),
                    card_animation: sr.card_animation.clone(),
                    visibility: sr.visibility,
                    default_visibility: sr.default_visibility.clone(),
                    default_license: sr.default_license.clone(),
                    backend_name: sr.backend_name.clone(),
                },
            );

            let cat_rows = sakka_db::categories::list(&pool, &sr.slug).await?;
            for cr in cat_rows {
                categories.insert(
                    (sr.slug.clone(), cr.slug.clone()),
                    CategoryConfig {
                        name: cr.name,
                        description: cr.description,
                        icon: cr.icon,
                        color: cr.color,
                    },
                );
            }
        }

        PreloadedConfig {
            spaces,
            categories,
            structure_by_theme,
            refused_schedules: sakka_db::post_schedules::refused_schedules(&pool).await?,
            post_inputs: Some(std::sync::Arc::clone(&post_inputs)),
        }
    };

    // Which videos have baitai-encoded variants (filename -> av1 exists). Read
    // from durable current-source selection, independent of job history retention.
    let video_variants = sakka_db::baitai_jobs::video_variant_manifest(&pool).await?;

    // Run the build on a dedicated thread (not tokio's blocking pool) so
    // preview compilations and other spawn_blocking tasks aren't starved.
    let proj_for_build = project_dir.clone();
    let out = output_dir.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let capture = sources.clone();
    let addresses = MediaAddresses::new(&config.base_url, &config.media);
    let cover_rows = crate::media_read::DbMediaRows {
        handle: tokio::runtime::Handle::current(),
        pool: pool.clone(),
        local_backends: local_media_backends,
        every_file: addresses.has_remote(),
    };
    std::thread::Builder::new()
        .name("sakka-build".into())
        .spawn(move || {
            let _sources = capture;
            let result = render_with_portals(
                &proj_for_build,
                &out,
                include_drafts,
                &overrides,
                &spoiler_labels_json,
                &home,
                &standalone_pages,
                canary.as_deref(),
                minify,
                Some(&preloaded),
                &video_variants,
                &cover_rows,
                shared_sidebars,
                Some(&portals),
                &snippets,
                Some(owned),
            );
            let _ = tx.send((generation, result));
        })
        .map_err(|e| anyhow::anyhow!("Failed to spawn build thread: {e}"))?;
    let (generation, result) = rx
        .await
        .map_err(|_| anyhow::anyhow!("Build thread panicked"))?;
    let (mut report, owned_exports) = result?;
    // Dangling-assignment notices, discovered during preload above, come
    // first — chronologically earlier than any exclusion `build()`'s own
    // `load_lenient` pass finds while actually loading templates.
    report.theme_exclusions.splice(0..0, dangling_notices);

    // Append component CSS vars to output/static/style.css so they override
    // any hardcoded vars without requiring a template change.
    append_component_vars(&output_dir, &themes_dir, &pool, &default_theme).await?;

    // Resolve custom code snippets (CSS + JS) from DB.
    let config = crate::site_config::load(&project_dir).await?;
    let (css_block, js_block) =
        resolve_custom_snippets(&pool, config.security.allow_custom_js).await?;
    if !css_block.is_empty() {
        append_custom_css(&output_dir, &css_block).await?;
    }
    write_custom_js(&output_dir, &js_block).await?;
    // Component + custom CSS/JS are appended after the build's precompression
    // pass, so their precompressed variants would otherwise be served stale.
    refresh_appended_static_variants(&output_dir).await?;

    // Inject per-scope background effect and decoration layer config into
    // all HTML pages. The homepage scope follows the homepage theme setting.
    inject_bg_effect(&output_dir, &pool, &themes_dir, &site, &addresses).await?;
    inject_deco_layers(&output_dir, &pool, &themes_dir, &site, &addresses).await?;

    // Inject analytics script into all HTML pages (only if feature enabled).
    // It reads sakka.toml and rewrites every page, so it runs off the runtime.
    #[cfg(feature = "analytics")]
    tokio::task::spawn_blocking({
        let (project_dir, output_dir) = (project_dir.clone(), output_dir.clone());
        move || inject_analytics(&project_dir, &output_dir)
    })
    .await??;

    let export_project = project_dir.clone();
    let check_exports = owned_exports.clone();
    tokio::task::spawn_blocking(move || {
        crate::builder::publications::owned_exports::validate(&export_project, &check_exports)
    })
    .await??;
    let exported_posts = crate::builder::publications::post_exports::exported_ids(
        &pool,
        &post_inputs,
        active_post.as_deref(),
    )
    .await?;
    let post_plan = crate::builder::publications::post_exports::plan(
        &pool,
        &project_dir,
        std::sync::Arc::clone(&post_inputs),
        &exported_posts,
    )
    .await?;
    let mut receipt_tx = sakka_db::content_references::begin_write(&pool).await?;
    sakka_db::post_exports::record_in(
        &mut receipt_tx,
        generation.id(),
        &post_inputs,
        &exported_posts,
    )
    .await?;
    receipt_tx.commit().await?;
    let post_generation = generation.id().to_owned();
    sakka_db::space_exports::capture(&pool, generation.id(), &owned_exports).await?;
    let generation = tokio::task::spawn_blocking(move || {
        pipeline::prepare(&project_dir, &generation, minify)?;
        Ok::<_, anyhow::Error>((project_dir, generation.prepare_publication()?))
    })
    .await??;
    // Keep the database guard only through the final activation/export step,
    // after compilation, hooks and compression have finished.
    // Release shared admission before waiting for exclusive finalization.
    // The output-generation writer remains owned throughout this transition.
    drop(sources);
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause(
        "build-before-public-guard",
        &generation.0.to_string_lossy(),
    )
    .await;
    let gate = crate::mutation_store::recovery::acquire(&generation.0, &pool)
        .await
        .map_err(crate::builder::publications::mutation_error)?;
    let finalize_pool = pool.clone();
    crate::builder::publications::coordinate(
        generation.0.clone(),
        pool,
        gate,
        move |operation| async move {
            use crate::builder::publications::{mutation_error, owned_exports, post_exports};
            let mut guard =
                sakka_db::build_revision::guard(&finalize_pool, public_revision).await?;
            operation
                .enlist(sakka_db::filesystem_mutations::record(&mut guard, operation.id()).await?)
                .await
                .map_err(mutation_error)?;
            let (project, prepared_generation) = generation;
            let published =
                tokio::task::spawn_blocking(move || pipeline::activate(prepared_generation))
                    .await??;
            let finalize = async {
                owned_exports::apply_snapshot(&operation, &project, owned_exports).await?;
                post_exports::apply_plan(&operation, &project, post_plan).await?;
                sakka_db::build_revision::mark_published_in(&mut guard, public_revision).await?;
                sakka_db::post_exports::finish_in(&mut guard, &post_generation).await?;
                operation
                    .finish(guard.commit().await)
                    .await
                    .map_err(mutation_error)?;
                tokio::task::spawn_blocking(move || published.cleanup()).await?;
                Ok::<_, anyhow::Error>(report)
            }
            .await;
            finalize.map_err(|error| anyhow::Error::new(ActivatedBuildError(error)))
        },
    )
    .await
}

async fn prepare_build_settings(pool: &sakka_db::Pool) -> Result<()> {
    sakka_db::settings::build::custom_snippets_migrated(pool).await?;
    let policy = sakka_db::settings::build::crawler_policy(pool).await?;
    let policy = mamori::crawlers::CrawlerPolicy::from_str_lossy(&policy);
    let flags = if policy == mamori::crawlers::CrawlerPolicy::Custom {
        let settings = sakka_db::settings::build::crawler_custom_flags(pool).await?;
        mamori::crawlers::CrawlerFlags::from_db_settings(&settings)
    } else {
        mamori::crawlers::CrawlerFlags::from_policy(policy)
    };
    if mamori::crawlers::canary_active(&flags) {
        sakka_db::settings::build::canary_secret(pool).await?;
    }
    Ok(())
}

/// Read `[analytics]` from sakka.toml and inject the script into all HTML files.
#[cfg(feature = "analytics")]
pub(super) fn inject_analytics(project_dir: &Path, output_dir: &Path) -> Result<()> {
    // Read the raw TOML to extract the [analytics] section
    let toml_path = project_dir.join("sakka.toml");
    let toml_str = std::fs::read_to_string(&toml_path)?;

    #[derive(serde::Deserialize)]
    struct Partial {
        analytics: Option<sakka_analytics::AnalyticsConfig>,
    }
    let parsed: Partial = toml::from_str(&toml_str).unwrap_or(Partial { analytics: None });

    let Some(config) = parsed.analytics else {
        return Ok(());
    };
    let snippet = config.snippet();
    if snippet.is_empty() {
        return Ok(());
    }

    // Walk all .html files in output and inject
    for entry in walkdir::WalkDir::new(output_dir) {
        let entry = entry?;
        if entry.path().extension().is_none_or(|ext| ext != "html") {
            continue;
        }
        let path = entry.path();
        let html = std::fs::read_to_string(path)?;
        if html.contains("</head>") {
            let injected = html.replacen("</head>", &format!("{snippet}\n</head>"), 1);
            std::fs::write(path, injected)?;
        }
    }

    Ok(())
}

/// Resolve per-scope background configs (theme-aware) and inject into all HTML
/// pages. Each scope resolves against the theme assigned to it. The client JS
/// dispatches off `<body data-scope>` at runtime.
pub(super) async fn inject_bg_effect(
    output_dir: &Path,
    pool: &sakka_db::Pool,
    themes_dir: &Path,
    site: &crate::site_themes::SiteThemes,
    addresses: &MediaAddresses,
) -> Result<()> {
    use crate::api::themes::appearance::{BACKGROUND_KEY, resolve_scope_map};

    let mut map: serde_json::Map<String, serde_json::Value> =
        resolve_scope_map(pool, themes_dir, site, BACKGROUND_KEY).await?;
    if map.is_empty() {
        return Ok(());
    }
    media::correct_addresses(&mut map, pool, addresses).await?;

    let js_content = format!(
        "window.__sakka_bg_scopes={};",
        serde_json::to_string(&serde_json::Value::Object(map)).unwrap_or_default(),
    );

    // Write one combined config file (CSP-safe external script)
    let static_dir = output_dir.join("static");
    tokio::fs::create_dir_all(&static_dir).await?;
    tokio::fs::write(static_dir.join("bg-config.js"), &js_content).await?;

    // Inject into every HTML file in the output tree
    let script_tag = r#"<script src="/static/bg-config.js"></script>"#;
    inject_script_into_all_html(output_dir, script_tag, "bg-config.js").await
}

/// Recursively inject a `<script>` tag before `</body>` in every `.html` file
/// under `dir` (skipping `static/` and dotdirs). Idempotent per `marker`: a
/// page already containing `marker` is left untouched, so repeated builds and
/// the back-to-back background/decoration passes never duplicate a tag. After
/// rewriting a page, its stale precompressed variants are refreshed so
/// `ServeDir` does not keep serving the pre-injection HTML to compressed clients.
pub(super) async fn inject_script_into_all_html(
    dir: &Path,
    script_tag: &str,
    marker: &str,
) -> Result<()> {
    let mut rewritten: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let mut entries = tokio::fs::read_dir(&current).await?;
        while let Some(entry) = entries.next_entry().await? {
            let path = entry.path();
            // The listing usually carries the entry type. A link, or an entry
            // without one, is followed with a stat off the runtime.
            let is_dir = match entry.file_type().await {
                Ok(kind) if !kind.is_symlink() => kind.is_dir(),
                _ => tokio::fs::metadata(&path)
                    .await
                    .is_ok_and(|meta| meta.is_dir()),
            };
            if is_dir {
                // Skip dotfiles and static directory
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if !name.starts_with('.') && name != "static" {
                    stack.push(path);
                }
            } else if path.extension().and_then(|e| e.to_str()) == Some("html") {
                let html = tokio::fs::read_to_string(&path).await?;
                if html.contains("</body>") && !html.contains(marker) {
                    let injected = html.replace("</body>", &format!("{script_tag}\n</body>"));
                    tokio::fs::write(&path, &injected).await?;
                    rewritten.push((path, injected.into_bytes()));
                }
            }
        }
    }

    // Regenerate stale precompressed variants off the async executor
    // (Brotli/Gzip encoding is CPU-bound).
    if !rewritten.is_empty() {
        tokio::task::spawn_blocking(move || -> Result<()> {
            for (path, bytes) in &rewritten {
                refresh_precompressed_variants(path, bytes)?;
            }
            Ok(())
        })
        .await
        .map_err(|e| anyhow::anyhow!("precompress refresh task failed: {e}"))??;
    }

    Ok(())
}

/// Resolve per-scope decoration layer configs (theme-aware) and inject into all
/// HTML pages. The client JS dispatches off `<body data-scope>` at runtime.
/// `window.__sakka_deco_layers` is now a scope-keyed object (`{ scope: [layers…] }`)
/// rather than a flat array.
pub(super) async fn inject_deco_layers(
    output_dir: &Path,
    pool: &sakka_db::Pool,
    themes_dir: &Path,
    site: &crate::site_themes::SiteThemes,
    addresses: &MediaAddresses,
) -> Result<()> {
    use crate::api::themes::appearance::{DECORATION_KEY, resolve_scope_map};

    let mut map: serde_json::Map<String, serde_json::Value> =
        resolve_scope_map(pool, themes_dir, site, DECORATION_KEY).await?;
    if map.is_empty() {
        return Ok(());
    }
    media::correct_addresses(&mut map, pool, addresses).await?;

    let js_content = format!(
        "window.__sakka_deco_layers={};",
        serde_json::to_string(&serde_json::Value::Object(map)).unwrap_or_default(),
    );

    // Write to external JS file (avoids CSP inline-script violations)
    let static_dir = output_dir.join("static");
    tokio::fs::create_dir_all(&static_dir).await?;
    tokio::fs::write(static_dir.join("deco-config.js"), &js_content).await?;

    let script_tag = r#"<script src="/static/deco-config.js"></script>"#;
    inject_script_into_all_html(output_dir, script_tag, "deco-config.js").await
}

/// Build the spoiler labels JSON from DB settings.
///
/// Priority: custom translations (reveal_translations) > single reveal_label
/// wrapped in {"en": label} > default translations.
pub(super) async fn build_spoiler_labels_json(
    pool: &sakka_db::Pool,
    theme: &str,
) -> Result<String> {
    let spoiler = sakka_db::theme_configs::get(pool, theme, "component", "spoiler")
        .await?
        .unwrap_or_default();

    if let Some(json) = spoiler.get("reveal_translations").and_then(|v| v.as_str())
        && !json.is_empty()
        && json != "{}"
    {
        return Ok(json.to_string());
    }

    if let Some(label) = spoiler.get("reveal_label").and_then(|v| v.as_str())
        && !label.is_empty()
    {
        return Ok(serde_json::json!({"en": label}).to_string());
    }

    Ok(default_spoiler_labels_json())
}

/// Resolve every on-disk theme's structural-variant values for the build.
///
/// For each theme directory under `<project_dir>/themes`, the resolved values
/// are the manifest's [`structure_defaults`](sakka_content::render::manifest::ThemeManifest::structure_defaults)
/// (each variant's default, absent → `"on"`) overlaid with that theme's
/// `"structure"` override stored at the `"default"` scope in `theme_configs`.
/// This mirrors the per-scope resolution the structure endpoint serves to the
/// editor, baked here so the rendered site reflects the same overrides.
///
/// A theme with no declared structure and no override contributes nothing (an
/// empty map → no `<body>` attributes); a missing or malformed manifest /
/// override degrades to the defaults rather than aborting the build.
pub(super) async fn resolve_structure_by_theme(
    project_dir: &Path,
    pool: &sakka_db::Pool,
) -> Result<HashMap<String, std::collections::BTreeMap<String, String>>> {
    use sakka_content::render::manifest::ThemeManifest;

    let themes_dir = project_dir.join("themes");
    // The theme folders and their manifests are read off the runtime. A
    // missing / malformed manifest → no editable surface → no structure.
    let manifests = tokio::task::spawn_blocking(move || -> Result<Vec<(String, ThemeManifest)>> {
        let mut manifests = Vec::new();
        for entry in std::fs::read_dir(&themes_dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir()
                && let Ok(name) = entry.file_name().into_string()
                && let Ok(Some(manifest)) = ThemeManifest::load(&themes_dir.join(&name))
            {
                manifests.push((name, manifest));
            }
        }
        Ok(manifests)
    })
    .await??;

    let mut out = HashMap::new();
    for (theme, manifest) in manifests {
        let mut values = manifest.structure_defaults();

        // Overlay the site-wide ("default" scope) override; absent / malformed
        // → keep the manifest defaults.
        if let Some(v) = sakka_db::theme_configs::get(pool, &theme, "default", "structure").await?
            && let Ok(delta) =
                serde_json::from_value::<std::collections::BTreeMap<String, String>>(v)
        {
            for (k, val) in delta {
                values.insert(k, val);
            }
        }

        if !values.is_empty() {
            out.insert(theme, values);
        }
    }
    Ok(out)
}

/// Layer a theme's manifest component defaults UNDER its DB config: DB keys
/// win; manifest fills the gaps. The hardcoded defaults inside
/// `generate_component_css` remain the final fallback. (Manifest values are
/// not validated here — a bogus enum value falls into the CSS generator's
/// `_ =>` arms and only affects the authoring theme itself.)
pub(super) fn merge_component_cfg(
    db: &serde_json::Value,
    manifest: Option<&std::collections::BTreeMap<String, String>>,
) -> serde_json::Value {
    let mut obj = serde_json::Map::new();
    if let Some(m) = manifest {
        for (k, v) in m {
            obj.insert(k.clone(), serde_json::Value::String(v.clone()));
        }
    }
    if let serde_json::Value::Object(dbm) = db {
        for (k, v) in dbm {
            obj.insert(k.clone(), v.clone());
        }
    }
    serde_json::Value::Object(obj)
}

/// Append `text` to an existing file. Returns once the write has finished:
/// tokio's `write_all` only queues it, and a file dropped before a flush may
/// still have it in flight, with any error lost.
pub(super) async fn append_to_file(path: &Path, text: &str) -> Result<()> {
    use tokio::io::AsyncWriteExt;

    let mut file = tokio::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .await?;
    file.write_all(text.as_bytes()).await?;
    file.flush().await?;
    Ok(())
}

/// Append user-supplied custom CSS to all output style.css files.
/// It sits outside every layer, so it beats all the layered sheets of a page.
pub(super) async fn append_custom_css(output_dir: &Path, custom_css: &str) -> Result<()> {
    use std::io::Write;
    let block = format!("\n/* custom css */\n{}\n", custom_css);
    let static_dir = output_dir.join("static");
    tokio::task::spawn_blocking(move || -> Result<()> {
        let append = |path: &Path| {
            std::fs::OpenOptions::new()
                .append(true)
                .open(path)?
                .write_all(block.as_bytes())
        };
        let style_path = static_dir.join("style.css");
        if style_path.exists() {
            append(&style_path)?;
        }
        let themes_static = static_dir.join("themes");
        if themes_static.try_exists()? {
            for entry in std::fs::read_dir(&themes_static)? {
                let theme_style = entry?.path().join("style.css");
                if theme_style.exists() {
                    append(&theme_style)?;
                }
            }
        }
        Ok(())
    })
    .await?
}

/// Parse the snippets JSON, filter enabled ones, sort, and separate CSS from JS.
/// Returns `(css_block, js_block)`. JS block is empty if `allow_js` is false.
pub(super) async fn resolve_custom_snippets(
    pool: &sakka_db::Pool,
    allow_js: bool,
) -> Result<(String, String)> {
    let json = sakka_db::settings::build::custom_snippets_migrated(pool).await?;
    let snippets: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap_or_default();

    let mut css_parts = Vec::new();
    let mut js_parts = Vec::new();

    // Sort by sort_order
    let mut sorted: Vec<&serde_json::Value> = snippets.iter().collect();
    sorted.sort_by_key(|s| s["sort_order"].as_i64().unwrap_or(0));

    for s in sorted {
        if s["enabled"].as_bool() != Some(true) {
            continue;
        }
        // Missing placement is the historical site-wide behavior. A page-only
        // attachment must never also enter the global bundle.
        if s["placement"]
            .as_str()
            .is_some_and(|placement| placement != "site")
        {
            continue;
        }
        // Text pasted from a file can start with a byte order mark.
        let code = s["code"]
            .as_str()
            .unwrap_or("")
            .trim_start_matches('\u{feff}');
        if code.is_empty() {
            continue;
        }
        let name = s["name"].as_str().unwrap_or("untitled");
        match s["type"].as_str() {
            Some("css") => css_parts.push(format!("/* snippet: {} */\n{}", name, code)),
            Some("js") if allow_js => js_parts.push(format!("// snippet: {}\n{}", name, code)),
            _ => {}
        }
    }

    Ok((css_parts.join("\n\n"), js_parts.join("\n\n")))
}

/// Write custom JS to output/static/custom.js.
pub(super) async fn write_custom_js(output_dir: &Path, custom_js: &str) -> Result<()> {
    let js_path = output_dir.join("static").join("custom.js");
    tokio::fs::write(&js_path, custom_js).await?;
    Ok(())
}
