//! Capture the complete graph, helper sources and cache before compiling.
//! Compilation uses only owned source data. Cache persistence belongs to the caller.
use crate::builder::PageData;
use crate::builder::hooks::run_hooks;
use crate::builder::markup::{
    extract_wikilink_targets, resolve_wikilinks_in_html, rewrite_video_variants,
};
use crate::cache::{BuildCache, multi_hash};
use crate::compiler_process::{
    CompileRequest,
    sources::load_modules,
    supervisor::{self, CancelSignal},
};
use anyhow::Result;
use rayon::prelude::*;
use sakka_content::{
    config::SiteConfig,
    content::graph::{ContentGraph, ContentId, PreloadedConfig, SpaceId},
    navigation::identity::OwnedSnapshots,
    space_portal::PortalSnapshot,
};
use std::{collections::HashMap, path::Path};

pub(in crate::builder) struct LoadInputs<'a> {
    pub project_dir: &'a Path,
    pub output_dir: &'a Path,
    pub include_drafts: bool,
    pub config: SiteConfig,
    pub standalone_pages: &'a [PageData],
    pub preloaded: Option<&'a PreloadedConfig>,
    pub portals: Option<&'a [PortalSnapshot]>,
    pub owned: Option<OwnedSnapshots>,
    #[cfg(all(test, feature = "serve"))]
    pub runtime: Option<&'a tokio::runtime::Handle>,
}

pub(in crate::builder) struct Loaded {
    graph: ContentGraph,
    cache: BuildCache,
    lib_sources: Vec<(String, String)>,
    #[cfg(all(test, feature = "serve"))]
    pause: Option<(tokio::runtime::Handle, String)>,
}

pub(in crate::builder) struct PageMetadata {
    pub themes: Vec<String>,
    pub links_to_private_spaces: Vec<sakka_content::navigation::private_links::PrivateSpaceLink>,
}

impl Loaded {
    /// Resolve page themes and private destinations from the same captured
    /// documents. Both the CLI and the server use this graph for rendering.
    pub(in crate::builder) fn page_metadata(
        &self,
        home: &sakka_content::page_document::PageDocument,
        standalone_pages: &[PageData],
        shared_sidebars: &sakka_content::render::pages::SharedSidebars,
    ) -> Result<PageMetadata> {
        use sakka_content::sidebar_document::SidebarTarget;

        let graph = &self.graph;
        let mut links_to_private_spaces = graph.links_to_private_spaces().to_vec();
        links_to_private_spaces.extend(graph.private_links_in(
            home,
            home.space.as_deref(),
            "home page",
        )?);

        let mut page_themes = Vec::new();
        let mut pages_of_private_spaces = std::collections::HashMap::new();
        for page in standalone_pages
            .iter()
            .filter(|page| page.mode == "sections")
        {
            let document: sakka_content::page_document::PageDocument =
                serde_json::from_str(&page.body)?;
            document.validate(&page.slug)?;
            links_to_private_spaces.extend(graph.private_links_in(
                &document,
                document.space.as_deref(),
                &format!("page {}", page.slug),
            )?);
            if let Some(space) = document.space
                && graph.published_destinations().private().has_space(&space)
            {
                pages_of_private_spaces.insert(page.slug.as_str(), space);
            }
            if let Some(theme) = document.theme {
                page_themes.push(theme);
            }
        }
        for sidebar in shared_sidebars.snapshots() {
            // "This space" is the space of the page the sidebar is on.
            let space = sidebar
                .draft
                .targets
                .iter()
                .find_map(|target| match target {
                    SidebarTarget::Page { slug } => pages_of_private_spaces.get(slug.as_str()),
                    SidebarTarget::Space { .. } => None,
                });
            links_to_private_spaces.extend(graph.private_links_in(
                &sidebar.draft.document,
                space.map(String::as_str),
                &format!("sidebar {}", sidebar.slug),
            )?);
        }
        Ok(PageMetadata {
            themes: page_themes,
            links_to_private_spaces,
        })
    }
}

pub(in crate::builder) struct Compiled {
    pub graph: ContentGraph,
    pub cache: BuildCache,
    pub compiled: usize,
    pub cached_hits: usize,
}

pub(in crate::builder) fn load(input: LoadInputs<'_>) -> Result<Loaded> {
    let LoadInputs {
        project_dir,
        output_dir,
        include_drafts,
        mut config,
        standalone_pages,
        preloaded,
        portals,
        owned,
        #[cfg(all(test, feature = "serve"))]
        runtime,
    } = input;
    // Set standalone pages nav entries on config
    for p in standalone_pages {
        if p.in_nav {
            config.nav_pages.push(sakka_content::config::NavLink {
                label: p.title.clone(),
                url: p.slug.clone(),
                icon: String::new(),
            });
        }
    }
    let content_dir = project_dir.join("content");
    let lib_sources = load_modules(project_dir, 0)?;
    // Pre-build hooks
    run_hooks(
        &config.hooks.pre_build,
        "pre_build",
        project_dir,
        output_dir,
    )?;

    println!("Loading content...");
    let mut graph = ContentGraph::load(&content_dir, config, include_drafts, preloaded)?;
    if let Some(portals) = portals {
        graph.set_portals(portals)?;
    }
    if let Some(owned) = owned {
        graph.set_owned_snapshots(owned)?;
    }

    Ok(Loaded {
        graph,
        lib_sources,
        cache: BuildCache::load(project_dir),
        #[cfg(all(test, feature = "serve"))]
        pause: runtime.map(|handle| (handle.clone(), project_dir.to_string_lossy().into_owned())),
    })
}

pub(in crate::builder) fn compile(
    loaded: Loaded,
    spoiler_labels_json: &str,
    video_variants: &HashMap<String, bool>,
) -> Result<Compiled> {
    let Loaded {
        mut graph,
        mut cache,
        lib_sources,
        #[cfg(all(test, feature = "serve"))]
        pause,
    } = loaded;
    let media_config = &graph.config().media;
    let default_media_base = media_config.base_url();
    let helper_parts: Vec<&str> = lib_sources
        .iter()
        .flat_map(|(name, source)| [name.as_str(), source.as_str()])
        .collect();
    let helper_hash = multi_hash(&helper_parts).to_string();
    // Resolve per-space media base URLs. Spaces with a configured backend_name
    // use that backend's public_url; others fall back to the site default.
    let space_media_base: std::collections::HashMap<SpaceId, String> = graph
        .spaces()
        .iter()
        .map(|(sid, data)| {
            let base = match &data.config.backend_name {
                Some(name) => media_config.backend_base_url(name),
                None => default_media_base.clone(),
            };
            (*sid, base)
        })
        .collect();

    // Collect work list first (immutable), then compile (mutable)
    let work: Vec<_> = graph
        .all_content()
        .into_iter()
        .map(|(cid, sid, _)| {
            let cache_key = graph.cache_key(cid);
            let media_base = space_media_base.get(&sid).unwrap_or(&default_media_base);
            // Include spoiler_labels_json and media_base in the hash so
            // config changes invalidate cached posts and force recompilation.
            let mut captured_parts: Vec<&str> = Vec::new();
            if let Some(input) = graph.captured_input(cid) {
                captured_parts.push(&input.envelope_hash);
                for (path, hash) in &input.virtual_data_hashes {
                    captured_parts.extend([path.as_str(), hash.as_str()]);
                }
            }
            let hash = crate::cache::compile_hash(
                env!("CARGO_PKG_VERSION"),
                &helper_hash,
                spoiler_labels_json,
                media_base,
                &graph.content(cid).typst_body,
                &captured_parts,
            );
            (cid, sid, cache_key, hash)
        })
        .collect();

    // Retain the complete input graph, including cache hits. Deleted or
    // renamed routes must not accumulate compiled HTML.
    let live_posts: std::collections::HashSet<&str> =
        work.iter().map(|(_, _, key, _)| key.as_str()).collect();
    cache
        .posts
        .retain(|key, _| live_posts.contains(key.as_str()));

    // Phase 1: resolve cache hits serially (fast HashMap lookups).
    let mut to_compile = Vec::new();
    let mut cached_hits = 0;

    for (cid, sid, cache_key, hash) in &work {
        if let Some(html) = cache.get(cache_key, *hash) {
            graph.set_compiled_html(*cid, html.to_string());
            cached_hits += 1;
        } else {
            let (body, data) = if let Some(input) = graph.captured_input(*cid) {
                let request =
                    sakka_content::content::source_envelope::compile_inputs(&input.envelope)?;
                (request.body, request.data)
            } else {
                (graph.content(*cid).typst_body.clone(), vec![])
            };
            to_compile.push((*cid, *sid, cache_key.clone(), *hash, body, data));
        }
    }

    // Phase 2: compile cache misses in parallel.
    if !to_compile.is_empty() {
        #[cfg(all(test, feature = "serve"))]
        if let Some((runtime, project)) = pause {
            runtime.block_on(crate::api::auth::credential_race_tests::pause(
                "build-compile",
                &project,
            ));
        }
        println!(
            "Compiling {} post{} ({} cached)...",
            to_compile.len(),
            if to_compile.len() == 1 { "" } else { "s" },
            cached_hits,
        );
    } else {
        println!("All {} posts cached, nothing to compile.", cached_hits);
    }
    let mut results = Vec::with_capacity(to_compile.len());
    // A bounded producer creates at most two jobs, even for a large site.
    // The shared admission budget also covers simultaneous author previews.
    for batch in to_compile.chunks(2) {
        let batch_results = std::thread::scope(|scope| -> Result<Vec<_>> {
            let mut jobs = Vec::new();
            for (cid, sid, cache_key, _hash, body, data) in batch {
                let media_base = space_media_base.get(sid).unwrap_or(&default_media_base);
                let modules = &lib_sources;
                jobs.push(
                    std::thread::Builder::new()
                        .name("build-compiler".into())
                        .spawn_scoped(scope, move || {
                            let request = CompileRequest {
                                data: data.clone(),
                                body: body.clone(),
                                modules: modules.clone(),
                                spoiler_labels_json: spoiler_labels_json.to_owned(),
                                media_base: media_base.to_owned(),
                            };
                            (
                                *cid,
                                cache_key.clone(),
                                supervisor::shared().compile(request, CancelSignal::default()),
                            )
                        })?,
                );
            }
            jobs.into_iter()
                .map(|job| {
                    job.join()
                        .map_err(|_| anyhow::anyhow!("Build compiler supervisor panicked"))
                })
                .collect()
        })?;
        results.extend(batch_results);
    }

    // Phase 3: apply results serially (graph + cache mutations).
    let mut compiled = 0;
    let mut errors = 0;

    for (i, (cid, cache_key, result)) in results.into_iter().enumerate() {
        let hash = to_compile[i].3;
        match result {
            Ok(html) => {
                cache.insert(cache_key.clone(), hash, html.clone());
                graph.set_compiled_html(cid, html);
                compiled += 1;
                println!("  Compiled {cache_key}");
            }
            Err(e) => {
                errors += 1;
                println!("  ERROR {cache_key}: {e}");
            }
        }
    }

    anyhow::ensure!(errors == 0, "Failed to compile {errors} content item(s)");

    // Wikilink resolution pass: replace `href="__wikilink:SLUG"` placeholders
    // with real URLs now that the full content graph is built. Only posts
    // containing the marker are processed — posts without wikilinks are skipped
    // entirely (avoids cloning their HTML in the parallel pass).
    const WL_MARKER: &str = "__wikilink:";
    let wl_ids: Vec<_> = graph
        .all_content()
        .into_iter()
        .filter_map(|(cid, _, _)| {
            let html = graph.content(cid).compiled_html.as_ref()?;
            if html.contains(WL_MARKER) {
                Some(cid)
            } else {
                None
            }
        })
        .collect();
    if !wl_ids.is_empty() {
        println!(
            "Resolving wikilinks in {} post{}...",
            wl_ids.len(),
            if wl_ids.len() == 1 { "" } else { "s" }
        );
    }
    let wl_resolved: Vec<_> = wl_ids
        .par_iter()
        .filter_map(|&cid| {
            let html = graph.content(cid).compiled_html.as_ref()?;
            let resolved = resolve_wikilinks_in_html(html, &graph);
            let targets = extract_wikilink_targets(html, &graph);
            if resolved != *html || !targets.is_empty() {
                Some((cid, resolved, targets))
            } else {
                None
            }
        })
        .collect();
    for (cid, html, targets) in wl_resolved {
        graph.set_compiled_html(cid, html);
        for target_cid in targets {
            graph.add_reference(cid, target_cid);
        }
    }

    // Video variant pass: rewrite `<video src="…">` to AV1/MP4 `<source>` children
    // for videos baitai has encoded. Runs every build (not cached) so a rebuild
    // after an encode finishes picks up new variants; only content with a `<video`
    // is touched, and each page uses its own space's media base.
    if !video_variants.is_empty() {
        let vid_ids: Vec<(ContentId, SpaceId)> = graph
            .all_content()
            .into_iter()
            .filter_map(|(cid, sid, _)| {
                let html = graph.content(cid).compiled_html.as_ref()?;
                if html.contains("<video") {
                    Some((cid, sid))
                } else {
                    None
                }
            })
            .collect();
        let rewritten: Vec<_> = vid_ids
            .par_iter()
            .filter_map(|&(cid, sid)| {
                let html = graph.content(cid).compiled_html.as_ref()?;
                let media_base = space_media_base.get(&sid).unwrap_or(&default_media_base);
                let out = rewrite_video_variants(html, media_base, video_variants);
                (out != *html).then_some((cid, out))
            })
            .collect();
        for (cid, html) in rewritten {
            graph.set_compiled_html(cid, html);
        }
    }

    Ok(Compiled {
        graph,
        cache,
        compiled,
        cached_hits,
    })
}
pub(in crate::builder) fn save(cache: &BuildCache, project: &Path) {
    if let Err(e) = cache.save(project) {
        eprintln!("Warning: failed to save build cache: {e}");
    }
}
