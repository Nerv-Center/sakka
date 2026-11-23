//! Public space directories and space, category and tag archives.
use super::*;

/// Render the /blogs/ directory page listing all blog spaces.
pub fn render_blogs_directory(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
) -> Result<String> {
    let theme = graph.config().theme();
    let spaces: Vec<SpaceView> = graph
        .public_spaces()
        .iter()
        .filter(|(_, data)| data.config.space_type != "wiki" && data.config.space_type != "notes")
        .map(|(sub_id, data)| {
            let base_path = format!("/blogs/{}", data.slug);
            SpaceView {
                name: data.config.name.clone(),
                base_path: base_path.clone(),
                slug: data.slug.clone(),
                description: data.config.description.clone().unwrap_or_default(),
                post_count: graph.post_count_for_space(*sub_id),
                space_type: "blog".to_string(),
                latest_post: latest_post_preview(graph, *sub_id),
                cover: data.config.cover.clone().unwrap_or_default(),
                cover_video: data.config.cover_video.clone().unwrap_or_default(),
                cover_focal: data.config.cover_focal.clone().unwrap_or_default(),
                theme: data.config.theme.clone().unwrap_or_default(),
                card_label: data.config.card_label.clone().unwrap_or_default(),
                accent_color: data.config.accent_color.clone().unwrap_or_default(),
                card_visual: resolve_card_visual(&data.config, &base_path),
            }
        })
        .collect();

    if spaces.is_empty() {
        return Err(anyhow::anyhow!("no blog spaces"));
    }

    let mut ctx = Context::new();
    insert_site(&mut ctx, graph, theme);
    insert_nav(&mut ctx, graph);
    ctx.insert("spaces", &spaces);
    ctx.insert("card_specs", &build_card_specs(themes_dir, graph));
    ctx.insert("catalog", &build_card_catalog(themes_dir, theme));
    ctx.insert(
        "card_style_default",
        &theme_default_card_style(themes_dir, theme),
    );
    engine.render(theme, "blogs_directory.html", &ctx)
}

/// Render the /wikis/ directory page listing all wiki spaces.
pub fn render_wikis_directory(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
) -> Result<String> {
    let theme = graph.config().theme();
    let spaces: Vec<SpaceView> = graph
        .public_spaces()
        .iter()
        .filter(|(_, data)| data.config.space_type == "wiki")
        .map(|(sub_id, data)| {
            let base_path = format!("/wikis/{}", data.slug);
            SpaceView {
                name: data.config.name.clone(),
                base_path: base_path.clone(),
                slug: data.slug.clone(),
                description: data.config.description.clone().unwrap_or_default(),
                post_count: graph.post_count_for_space(*sub_id),
                space_type: "wiki".to_string(),
                latest_post: latest_post_preview(graph, *sub_id),
                cover: data.config.cover.clone().unwrap_or_default(),
                cover_video: data.config.cover_video.clone().unwrap_or_default(),
                cover_focal: data.config.cover_focal.clone().unwrap_or_default(),
                theme: data.config.theme.clone().unwrap_or_default(),
                card_label: data.config.card_label.clone().unwrap_or_default(),
                accent_color: data.config.accent_color.clone().unwrap_or_default(),
                card_visual: resolve_card_visual(&data.config, &base_path),
            }
        })
        .collect();

    if spaces.is_empty() {
        return Err(anyhow::anyhow!("no wiki spaces"));
    }

    let mut ctx = Context::new();
    insert_site(&mut ctx, graph, theme);
    insert_nav(&mut ctx, graph);
    ctx.insert("spaces", &spaces);
    ctx.insert("card_specs", &build_card_specs(themes_dir, graph));
    ctx.insert("catalog", &build_card_catalog(themes_dir, theme));
    ctx.insert(
        "card_style_default",
        &theme_default_card_style(themes_dir, theme),
    );
    engine.render(theme, "wikis_directory.html", &ctx)
}

/// Render the /notes/ directory page listing all notes spaces.
pub fn render_notes_directory(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
) -> Result<String> {
    let theme = graph.config().theme();
    let spaces: Vec<SpaceView> = graph
        .public_spaces()
        .iter()
        .filter(|(_, data)| data.config.space_type == "notes")
        .map(|(sub_id, data)| {
            let base_path = format!("/notes/{}", data.slug);
            SpaceView {
                name: data.config.name.clone(),
                base_path: base_path.clone(),
                slug: data.slug.clone(),
                description: data.config.description.clone().unwrap_or_default(),
                post_count: graph.post_count_for_space(*sub_id),
                space_type: "notes".to_string(),
                latest_post: latest_post_preview(graph, *sub_id),
                cover: data.config.cover.clone().unwrap_or_default(),
                cover_video: data.config.cover_video.clone().unwrap_or_default(),
                cover_focal: data.config.cover_focal.clone().unwrap_or_default(),
                theme: data.config.theme.clone().unwrap_or_default(),
                card_label: data.config.card_label.clone().unwrap_or_default(),
                accent_color: data.config.accent_color.clone().unwrap_or_default(),
                card_visual: resolve_card_visual(&data.config, &base_path),
            }
        })
        .collect();

    if spaces.is_empty() {
        return Err(anyhow::anyhow!("no notes spaces"));
    }

    let mut ctx = Context::new();
    insert_site(&mut ctx, graph, theme);
    insert_nav(&mut ctx, graph);
    ctx.insert("spaces", &spaces);
    ctx.insert("card_specs", &build_card_specs(themes_dir, graph));
    ctx.insert("catalog", &build_card_catalog(themes_dir, theme));
    ctx.insert(
        "card_style_default",
        &theme_default_card_style(themes_dir, theme),
    );
    engine.render(theme, "notes_directory.html", &ctx)
}

pub fn render_space_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
    space: SpaceId,
) -> Result<String> {
    let space_type = graph.space(space).config.space_type.clone();
    match space_type.as_str() {
        "wiki" if engine.has_template(theme_for_space(graph, space), "wiki_index.html") => {
            render_wiki_index(engine, graph, space)
        }
        "notes" if engine.has_template(theme_for_space(graph, space), "notes_index.html") => {
            render_notes_index(engine, graph, space)
        }
        _ => render_blog_space_index(engine, graph, themes_dir, space),
    }
}

pub(super) fn render_blog_space_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
    space: SpaceId,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let space_data = graph.space(space);

    // Resolve sections from config (sections > layout preset > "cards")
    let sections = resolve_sections(&space_data.config);

    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&space_data.slug));
    insert_nav(&mut ctx, graph);
    navigation::insert(
        &mut ctx,
        engine,
        graph,
        space,
        theme,
        &format!(
            "{}/{}/{}/",
            graph.config().base_url.trim_end_matches('/'),
            type_prefix(&graph.space(space).config.space_type),
            graph.space(space).slug
        ),
    )?;
    let prefix = type_prefix(&space_data.config.space_type);
    let base_path = format!("/{}/{}", prefix, space_data.slug);
    ctx.insert(
        "space",
        &SpaceView {
            name: space_data.config.name.clone(),
            base_path: base_path.clone(),
            slug: space_data.slug.clone(),
            description: space_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_space(space),
            space_type: space_data.config.space_type.clone(),
            latest_post: latest_post_preview(graph, space),
            cover: space_data.config.cover.clone().unwrap_or_default(),
            cover_video: space_data.config.cover_video.clone().unwrap_or_default(),
            cover_focal: space_data.config.cover_focal.clone().unwrap_or_default(),
            theme: space_data.config.theme.clone().unwrap_or_default(),
            card_label: space_data.config.card_label.clone().unwrap_or_default(),
            accent_color: space_data.config.accent_color.clone().unwrap_or_default(),
            card_visual: resolve_card_visual(&space_data.config, &base_path),
        },
    );
    ctx.insert(
        "categories",
        &graph
            .categories_of(space)
            .iter()
            .map(|(cat_id, data)| CategoryView {
                name: data.config.name.clone(),
                slug: data.slug.clone(),
                description: data.config.description.clone().unwrap_or_default(),
                post_count: graph.post_count_for_category(*cat_id),
            })
            .collect::<Vec<_>>(),
    );

    // All public posts, sticky first then by date
    let mut posts: Vec<PostView> = graph
        .categories_of(space)
        .iter()
        .flat_map(|(cat_id, _)| {
            graph
                .contents_of(*cat_id)
                .into_iter()
                .filter(|(_, data)| data.frontmatter.visibility.is_listed())
                .map(|(cid, _)| post_view_from_content(graph, cid))
        })
        .collect();
    sort_sticky_then_date(&mut posts);

    // Allocate posts across sections, resolving each post-collection section's
    // display style + item slots from the theme's [sections.*] catalog so they
    // render through the generic partials/section.html.
    let section_catalog = build_section_catalog(themes_dir, theme);
    let hero_catalog = build_hero_catalog(themes_dir, theme);
    let section_views =
        allocate_posts_to_sections(&sections, posts, &section_catalog, &hero_catalog);
    ctx.insert("sections", &section_views);

    // Admin bar: link to space editor
    ctx.insert("admin_path", &format!("spaces/{}", space_data.slug));

    sidebars::render(
        engine,
        graph,
        theme,
        "space_index.html",
        &ctx,
        SidebarRoute::Archive(&graph.space(space).slug),
    )
}

pub(super) fn render_wiki_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let space_data = graph.space(space);

    // All public pages, sorted alphabetically (kept for backward compat)
    let mut pages: Vec<PostView> = graph
        .categories_of(space)
        .iter()
        .flat_map(|(cat_id, _)| {
            graph
                .contents_of(*cat_id)
                .into_iter()
                .filter(|(_, data)| data.frontmatter.visibility.is_listed())
                .map(|(cid, _)| post_view_from_content(graph, cid))
        })
        .collect();
    pages.sort_by(|a, b| a.title.cmp(&b.title));

    // Recent pages sorted by date descending (for "Recent changes" feed)
    let mut recent_pages: Vec<&PostView> = pages.iter().collect();
    recent_pages.sort_by_cached_key(|post| {
        std::cmp::Reverse(crate::publication_date::sort_key(&post.date))
    });
    let recent_pages: Vec<&PostView> = recent_pages.into_iter().take(5).collect();

    let categories = wiki_category_cards(graph, space);
    let category_count = categories.len();

    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&space_data.slug));
    insert_nav(&mut ctx, graph);
    navigation::insert(
        &mut ctx,
        engine,
        graph,
        space,
        theme,
        &format!(
            "{}/{}/{}/",
            graph.config().base_url.trim_end_matches('/'),
            type_prefix(&graph.space(space).config.space_type),
            graph.space(space).slug
        ),
    )?;
    let base_path = format!("/wikis/{}", space_data.slug);
    ctx.insert(
        "space",
        &SpaceView {
            name: space_data.config.name.clone(),
            base_path: base_path.clone(),
            slug: space_data.slug.clone(),
            description: space_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_space(space),
            space_type: space_data.config.space_type.clone(),
            latest_post: latest_post_preview(graph, space),
            cover: space_data.config.cover.clone().unwrap_or_default(),
            cover_video: space_data.config.cover_video.clone().unwrap_or_default(),
            cover_focal: space_data.config.cover_focal.clone().unwrap_or_default(),
            theme: space_data.config.theme.clone().unwrap_or_default(),
            card_label: space_data.config.card_label.clone().unwrap_or_default(),
            accent_color: space_data.config.accent_color.clone().unwrap_or_default(),
            card_visual: resolve_card_visual(&space_data.config, &base_path),
        },
    );
    ctx.insert("pages", &pages);
    ctx.insert("sidebar", &wiki_sidebar(graph, space, None));
    ctx.insert("categories", &categories);
    ctx.insert("category_count", &category_count);
    ctx.insert("recent_pages", &recent_pages);
    ctx.insert("admin_path", &format!("spaces/{}", space_data.slug));

    sidebars::render(
        engine,
        graph,
        theme,
        "wiki_index.html",
        &ctx,
        SidebarRoute::Archive(&graph.space(space).slug),
    )
}

pub(super) fn render_notes_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let space_data = graph.space(space);
    let base_url = &graph.config().base_url;

    // Collect all public notes with their content IDs (needed for backlink lookup)
    let mut note_ids: Vec<(ContentId, PostView)> = graph
        .categories_of(space)
        .iter()
        .flat_map(|(cat_id, _)| {
            graph
                .contents_of(*cat_id)
                .into_iter()
                .filter(|(_, data)| data.frontmatter.visibility.is_listed())
                .map(|(cid, _)| (cid, post_view_from_content(graph, cid)))
        })
        .collect();
    note_ids.sort_by_cached_key(|(_, post)| {
        std::cmp::Reverse(crate::publication_date::sort_key(&post.date))
    });

    // Build NoteViews with backlinks
    let notes: Vec<NoteView> = note_ids
        .iter()
        .map(|(cid, pv)| {
            let backlinks: Vec<BacklinkView> = graph
                .backlinks_to(*cid)
                .iter()
                .map(|(bcid, data)| BacklinkView {
                    title: data.frontmatter.title.clone(),
                    url: graph.url_path(*bcid, base_url),
                })
                .collect();
            let backlink_count = backlinks.len();
            NoteView {
                title: pv.title.clone(),
                date: pv.date.clone(),
                tags: pv.tags.clone(),
                summary: pv.summary.clone(),
                url: pv.url.clone(),
                backlinks,
                backlink_count,
            }
        })
        .collect();

    // Most connected notes (sorted by backlink count descending, top 10)
    // Reuse backlink_count from the notes we already built — avoids a second
    // graph.backlinks_to() call per note.
    let mut most_connected: Vec<NoteConnectionView> = notes
        .iter()
        .filter(|n| n.backlink_count > 0)
        .map(|n| NoteConnectionView {
            title: n.title.clone(),
            url: n.url.clone(),
            count: n.backlink_count,
        })
        .collect();
    most_connected.sort_by_key(|entry| std::cmp::Reverse(entry.count));
    most_connected.truncate(10);

    // Recently edited notes (sorted by date descending, top 5)
    let recent_notes: Vec<NoteConnectionView> = note_ids
        .iter()
        .take(5)
        .map(|(_, pv)| NoteConnectionView {
            title: pv.title.clone(),
            url: pv.url.clone(),
            count: 0,
        })
        .collect();

    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&space_data.slug));
    insert_nav(&mut ctx, graph);
    navigation::insert(
        &mut ctx,
        engine,
        graph,
        space,
        theme,
        &format!(
            "{}/{}/{}/",
            graph.config().base_url.trim_end_matches('/'),
            type_prefix(&graph.space(space).config.space_type),
            graph.space(space).slug
        ),
    )?;
    let base_path = format!("/notes/{}", space_data.slug);
    ctx.insert(
        "space",
        &SpaceView {
            name: space_data.config.name.clone(),
            base_path: base_path.clone(),
            slug: space_data.slug.clone(),
            description: space_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_space(space),
            space_type: space_data.config.space_type.clone(),
            latest_post: latest_post_preview(graph, space),
            cover: space_data.config.cover.clone().unwrap_or_default(),
            cover_video: space_data.config.cover_video.clone().unwrap_or_default(),
            cover_focal: space_data.config.cover_focal.clone().unwrap_or_default(),
            theme: space_data.config.theme.clone().unwrap_or_default(),
            card_label: space_data.config.card_label.clone().unwrap_or_default(),
            accent_color: space_data.config.accent_color.clone().unwrap_or_default(),
            card_visual: resolve_card_visual(&space_data.config, &base_path),
        },
    );

    // Collect tags with counts for the filter bar chips
    let mut tag_counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for note in &notes {
        for tag in &note.tags {
            *tag_counts.entry(tag.clone()).or_default() += 1;
        }
    }
    let mut all_tags: Vec<TagWithCount> = tag_counts
        .into_iter()
        .map(|(name, count)| TagWithCount { name, count })
        .collect();
    all_tags.sort_by(|a, b| a.name.cmp(&b.name));

    // Group notes by month for date-grouped display
    let note_groups = group_notes_by_month(notes);

    ctx.insert("note_groups", &note_groups);
    ctx.insert("all_tags", &all_tags);
    ctx.insert("most_connected", &most_connected);
    ctx.insert("recent_notes", &recent_notes);
    ctx.insert("admin_path", &format!("spaces/{}", space_data.slug));

    sidebars::render(
        engine,
        graph,
        theme,
        "notes_index.html",
        &ctx,
        SidebarRoute::Archive(&graph.space(space).slug),
    )
}

pub fn render_category_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
    category: CategoryId,
    page: usize,
    per_page: usize,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let sub_data = graph.space(space);
    let cat_data = graph.category(category);

    let mut all_posts: Vec<PostView> = graph
        .contents_of(category)
        .iter()
        .filter(|(_, data)| data.frontmatter.visibility.is_listed())
        .map(|(cid, _)| post_view_from_content(graph, *cid))
        .collect();
    sort_sticky_then_date(&mut all_posts);

    let total_pages = ((all_posts.len() as f64) / (per_page as f64)).ceil() as usize;
    let total_pages = total_pages.max(1);
    let start = (page - 1) * per_page;
    let posts: Vec<&PostView> = all_posts.iter().skip(start).take(per_page).collect();

    let prefix = type_prefix(&sub_data.config.space_type);
    let space_base = format!("/{}/{}", prefix, sub_data.slug);
    let pagination_base = format!(
        "{}{}/{}/",
        graph.config().base_url,
        space_base,
        cat_data.slug
    );

    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&sub_data.slug));
    insert_nav(&mut ctx, graph);
    navigation::insert(
        &mut ctx,
        engine,
        graph,
        space,
        theme,
        &if page == 1 {
            pagination_base.clone()
        } else {
            format!("{}page/{page}/", pagination_base)
        },
    )?;
    ctx.insert(
        "space",
        &SpaceNav {
            name: sub_data.config.name.clone(),
            base_path: space_base,
            slug: sub_data.slug.clone(),
        },
    );
    ctx.insert(
        "category",
        &CategoryView {
            name: cat_data.config.name.clone(),
            slug: cat_data.slug.clone(),
            description: cat_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_category(category),
        },
    );
    ctx.insert("posts", &posts);
    ctx.insert(
        "pagination",
        &PaginationView {
            current_page: page,
            total_pages,
            has_prev: page > 1,
            has_next: page < total_pages,
            prev_url: if page == 2 {
                pagination_base.clone()
            } else {
                format!("{}page/{}/", pagination_base, page - 1)
            },
            next_url: format!("{}page/{}/", pagination_base, page + 1),
        },
    );
    ctx.insert("admin_path", &format!("spaces/{}", sub_data.slug));

    sidebars::render(
        engine,
        graph,
        theme,
        "category_index.html",
        &ctx,
        SidebarRoute::Archive(&sub_data.slug),
    )
}

pub fn render_tag_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
    tag: &str,
    content_ids: &[(ContentId, &ContentData)],
    page: usize,
    per_page: usize,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let sub_data = graph.space(space);

    let mut all_posts: Vec<PostView> = content_ids
        .iter()
        .filter(|(_, data)| data.frontmatter.visibility.is_listed())
        .map(|(cid, _)| post_view_from_content(graph, *cid))
        .collect();
    sort_sticky_then_date(&mut all_posts);

    let total_pages = ((all_posts.len() as f64) / (per_page as f64)).ceil() as usize;
    let total_pages = total_pages.max(1);
    let start = (page - 1) * per_page;
    let page_posts: Vec<&PostView> = all_posts.iter().skip(start).take(per_page).collect();

    let prefix = type_prefix(&sub_data.config.space_type);
    let space_base = format!("/{}/{}", prefix, sub_data.slug);
    let pagination_base = format!(
        "{}{}/tags/{}/",
        graph.config().base_url,
        space_base,
        crate::navigation::tags::url_segment(tag)
    );

    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&sub_data.slug));
    insert_nav(&mut ctx, graph);
    navigation::insert(
        &mut ctx,
        engine,
        graph,
        space,
        theme,
        &if page == 1 {
            pagination_base.clone()
        } else {
            format!("{}page/{page}/", pagination_base)
        },
    )?;
    ctx.insert(
        "space",
        &SpaceNav {
            name: sub_data.config.name.clone(),
            base_path: space_base,
            slug: sub_data.slug.clone(),
        },
    );
    ctx.insert("tag", tag);
    ctx.insert("posts", &page_posts);
    ctx.insert(
        "pagination",
        &PaginationView {
            current_page: page,
            total_pages,
            has_prev: page > 1,
            has_next: page < total_pages,
            prev_url: if page == 2 {
                pagination_base.clone()
            } else {
                format!("{}page/{}/", pagination_base, page - 1)
            },
            next_url: format!("{}page/{}/", pagination_base, page + 1),
        },
    );

    engine.render(theme, "tag_index.html", &ctx)
}
