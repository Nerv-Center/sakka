//! CLI builds select frozen database publication inputs when configured. They
//! never admit operations, export source mirrors, or promote publication heads.
use anyhow::Result;
use std::path::Path;

fn database_evidence(project: &Path) -> Result<bool> {
    let local = match std::fs::symlink_metadata(project.join("sakka.sqlite")) {
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e.into()),
    };
    // A previous database-enabled server may have used PostgreSQL even when
    // this shell no longer has its DATABASE_URL. Never fall back to drafts.
    let runtime_journal = project
        .join(crate::project_lock::STORE)
        .join("format")
        .try_exists()?;
    Ok(local || runtime_journal || std::env::var_os("DATABASE_URL").is_some())
}
/// Print what the build left out once. A CLI build writes no export files,
/// so its report is complete when rendering ends.
fn print_left_out(report: &super::BuildReport) {
    if let Some(summary) = report.left_out_summary() {
        println!("{summary}");
    }
}
pub(crate) fn build(project: &Path, output: &Path, drafts: bool) -> Result<()> {
    let generation = crate::publication::BuildGeneration::begin(output)?;
    let _sources = crate::project_lock::source(project)?;
    if database_evidence(project)? {
        #[cfg(feature = "serve")]
        {
            return managed(project, generation, drafts);
        }
        #[cfg(not(feature = "serve"))]
        {
            anyhow::bail!(
                "This build cannot read the configured publication database. Use a database-enabled Sakka build."
            );
        }
    }
    let report = super::render::render_into(
        project,
        generation.path(),
        drafts,
        &Default::default(),
        &sakka_content::compiler::typst_compiler::default_spoiler_labels_json(),
        &sakka_content::home_portal::default_document(),
        &[],
        None,
        true,
        None,
        &Default::default(),
        &crate::media_read::NoMediaRows,
        Default::default(),
    )?;
    print_left_out(&report);
    super::pipeline::finish(project, generation, true)
}
#[cfg(feature = "serve")]
fn managed(
    project: &Path,
    generation: crate::publication::BuildGeneration,
    drafts: bool,
) -> Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    let pool = runtime
        .block_on(sakka_db::existing::connect(project))
        .map_err(|_| {
            anyhow::anyhow!(
                "Cannot open the configured publication database. No site output was changed."
            )
        })?;
    let recovery_pending = runtime.block_on(async {
        Ok::<_, anyhow::Error>(!sakka_db::publications::building(&pool).await?.is_empty()
            || !sakka_db::post_exports::unfinished_generations(&pool).await?.is_empty())
    }).map_err(|_|anyhow::anyhow!("Frozen publication inputs are unavailable or need recovery. Start the server and retry."))?;
    anyhow::ensure!(
        !recovery_pending,
        "Publication recovery is pending. Start the server to reconcile it before building."
    );
    let config = sakka_content::config::SiteConfig::load(project)?;
    let rows = crate::media_read::DbMediaRows {
        handle: runtime.handle().clone(),
        pool: pool.clone(),
        local_backends: sakka_media::local_backend_names(&config.media),
        every_file: sakka_content::render::library_media::MediaAddresses::new(
            &config.base_url,
            &config.media,
        )
        .has_remote(),
    };
    let (revision,preloaded)=runtime.block_on(async {
        crate::builder::publications::file_edits::record_changed_files(&pool, project).await?;
        let revision=sakka_db::build_revision::read(&pool).await?;
        Ok::<_,anyhow::Error>((revision,preloaded(&pool,project).await?))
    }).map_err(|_|anyhow::anyhow!("Frozen publication inputs are unavailable or need recovery. Start the server and retry."))?;
    let report = super::render::render_into(
        project,
        generation.path(),
        drafts,
        &Default::default(),
        &sakka_content::compiler::typst_compiler::default_spoiler_labels_json(),
        &sakka_content::home_portal::default_document(),
        &[],
        None,
        true,
        Some(&preloaded),
        &Default::default(),
        &rows,
        Default::default(),
    )?;
    print_left_out(&report);
    super::pipeline::prepare(project, &generation, true)?;
    let prepared = generation.prepare_publication()?;
    let guard = runtime.block_on(sakka_db::build_revision::guard(&pool, revision))?;
    let published = super::pipeline::activate(prepared)?;
    runtime.block_on(guard.commit()).map_err(|_|anyhow::anyhow!("Site output was activated but database validation failed. Check server recovery before rebuilding."))?;
    published.cleanup();
    runtime.block_on(pool.close());
    Ok(())
}
#[cfg(feature = "serve")]
pub(super) async fn preloaded(
    pool: &sakka_db::Pool,
    project: &Path,
) -> Result<sakka_content::content::graph::PreloadedConfig> {
    use sakka_content::content::{category::CategoryConfig, space::SpaceConfig};
    let mut spaces = std::collections::HashMap::new();
    let mut categories = std::collections::HashMap::new();
    let content = project.join("content");
    if content.is_dir() {
        for entry in std::fs::read_dir(&content)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let slug = entry.file_name().to_string_lossy().into_owned();
            if slug.starts_with(['.', '_']) {
                continue;
            }
            let path = entry.path().join("_space.toml");
            let config = if path.exists() {
                SpaceConfig::from_toml_file(&std::fs::read_to_string(&path)?, &path)?
            } else {
                let mut config: SpaceConfig = toml::from_str("name=''\n")?;
                config.name = slug.clone();
                config
            };
            spaces.insert(slug.clone(), config);
            for category in std::fs::read_dir(entry.path())? {
                let category = category?;
                if !category.file_type()?.is_dir() {
                    continue;
                }
                let name = category.file_name().to_string_lossy().into_owned();
                let path = category.path().join("_category.toml");
                let config = if path.exists() {
                    toml::from_str(&std::fs::read_to_string(path)?)?
                } else {
                    CategoryConfig {
                        name: name.clone(),
                        description: None,
                        icon: None,
                        color: None,
                    }
                };
                categories.insert((slug.clone(), name), config);
            }
        }
    }
    for row in sakka_db::spaces::list(pool).await? {
        spaces.insert(
            row.slug.clone(),
            SpaceConfig {
                name: row.name,
                description: row.description,
                theme: row.theme,
                space_type: row.space_type,
                layout: row.layout,
                sections: row
                    .sections_json
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()?,
                cover: row.cover,
                cover_focal: None,
                cover_video: row.cover_video,
                theme_card_default: None,
                card_label: row.card_label,
                accent_color: row.accent_color,
                card_source: row.card_source,
                card_animation: row.card_animation,
                visibility: row.visibility,
                default_visibility: row.default_visibility,
                default_license: row.default_license,
                backend_name: row.backend_name,
            },
        );
        for category in sakka_db::categories::list(pool, &row.slug).await? {
            categories.insert(
                (row.slug.clone(), category.slug),
                CategoryConfig {
                    name: category.name,
                    description: category.description,
                    icon: category.icon,
                    color: category.color,
                },
            );
        }
    }
    Ok(sakka_content::content::graph::PreloadedConfig {
        post_inputs: Some(std::sync::Arc::new(
            sakka_db::publications::posts::list_published_inputs(pool, None).await?,
        )),
        spaces,
        categories,
        structure_by_theme: Default::default(),
        refused_schedules: sakka_db::post_schedules::refused_schedules(pool).await?,
    })
}
#[cfg(all(test, not(feature = "postgres")))]
mod tests;
