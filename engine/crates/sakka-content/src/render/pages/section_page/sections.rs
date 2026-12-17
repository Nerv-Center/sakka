//! Recursive authored-section rendering after document validation.
//! Theme partials receive normalized media and sanitized text, never raw scripts.
use super::*;
use crate::page_document::{PageSection, video_source};
use crate::render::library_media::placement_alt;
use std::collections::HashSet;

pub(super) struct Sections<'a> {
    pub engine: &'a TemplateEngine,
    pub graph: &'a ContentGraph,
    pub themes_dir: &'a Path,
    pub theme: &'a str,
    pub posts: &'a [ContentId],
    pub spaces: &'a [SpaceView],
    pub public_urls: &'a HashSet<String>,
    pub collections: &'a std::collections::HashMap<String, Vec<ContentId>>,
    pub ctx: &'a mut Context,
    pub css: &'a mut String,
    pub scripts: &'a mut String,
    pub snippets: &'a [ManagedSnippet],
    pub run_scripts: bool,
    pub preview: bool,
    pub page: usize,
    pub public_base: &'a str,
    pub root_prefix: &'a str,
    pub owner_key: Option<&'a crate::navigation::ContentKey>,
}

impl Sections<'_> {
    pub fn render(&mut self, sections: &[PageSection], top: bool) -> Result<String> {
        let mut content = String::new();
        for (index, section) in sections.iter().enumerate() {
            let root = format!("{}{}", self.root_prefix, section.id);
            let mut data = serde_json::to_value(section)?;
            super::links::resolve(
                section,
                &mut data,
                self.graph.published_destinations(),
                self.owner_key,
            )?;
            let kind = data["type"]
                .as_str()
                .expect("a serialized section has a type tag")
                .to_owned();
            let mut navigation = None;
            match &section.props {
                PageSectionProps::FeaturedPosts { feature } => {
                    data = super::catalog::featured(
                        self.graph,
                        self.themes_dir,
                        self.theme,
                        feature,
                        &self.collections[&section.id],
                        self.spaces,
                    )?;
                }
                PageSectionProps::Masthead {} => {}
                PageSectionProps::Posts { .. } | PageSectionProps::Spaces { .. } => {
                    if let Some(fields) = data.as_object_mut()
                        && fields.get("space").and_then(|v| v.as_str()) == Some("")
                    {
                        fields.remove("space");
                    }
                    // Resolve presentation fields without constructing a feed that
                    // would immediately be replaced by this archive page's slice.
                    if matches!(section.props, PageSectionProps::Posts { .. }) {
                        data["count"] = 0.into();
                        data["slugs"] = serde_json::json!([]);
                    }
                    if let PageSectionProps::Posts {
                        presentation: crate::page_document::PostsPresentation::Cards { layout },
                        ..
                    } = &section.props
                    {
                        data["layout"] = layout.clone().into();
                    }
                    let mut resolved = resolve_home_sections(
                        self.graph,
                        &serde_json::to_string(&vec![data])?,
                        self.themes_dir,
                        self.theme,
                        self.posts,
                        self.spaces,
                    );
                    let view = resolved.first_mut().expect("validated collection resolves");
                    if let PageSectionProps::Posts {
                        pagination, count, ..
                    } = &section.props
                    {
                        let selected = &self.collections[&section.id];
                        let count = count.map(|n| n as usize).unwrap_or(selected.len());
                        let start = if *pagination {
                            (self.page - 1) * count
                        } else {
                            0
                        };
                        if *pagination {
                            navigation = Some(super::pagination::navigation(
                                self.public_base,
                                self.page,
                                selected.len().div_ceil(count).max(1),
                            ));
                        }
                        view.posts = selected
                            .iter()
                            .copied()
                            .skip(start)
                            .take(count)
                            .map(|id| post_card(self.graph, id))
                            .collect();
                    }
                    view.posts
                        .retain(|post| self.public_urls.contains(&post.url));
                    if let PageSectionProps::Spaces {
                        count: Some(count), ..
                    } = &section.props
                    {
                        view.spaces.truncate(*count as usize);
                    }
                    data = serde_json::to_value(view)?;
                    if let PageSectionProps::Posts {
                        presentation: crate::page_document::PostsPresentation::Section { style },
                        ..
                    } = &section.props
                    {
                        data = super::catalog::posts(
                            self.graph,
                            self.themes_dir,
                            self.theme,
                            style,
                            &self.collections[&section.id],
                            &section.props,
                            self.page,
                        )?;
                    }
                }
                PageSectionProps::Text { .. } | PageSectionProps::Buttons { .. } => {
                    if let PageSectionProps::Buttons { items, .. } = &section.props {
                        for (i, item) in items.iter().enumerate() {
                            data["items"][i]["image"] = normalize_media_src(&item.image).into();
                        }
                    }
                }
                PageSectionProps::Hero {
                    hero_image,
                    background_video,
                    video_poster,
                    video_autoplay,
                    layers,
                    buttons,
                    ..
                } => {
                    data["hero_image"] = normalize_media_src(hero_image).into();
                    data["background_video"] = normalize_media_src(background_video).into();
                    data["video_poster"] = normalize_media_src(video_poster).into();
                    data["video_autoplay"] = (*video_autoplay && !self.preview).into();
                    for (i, layer) in layers.iter().enumerate() {
                        data["layers"][i]["src"] = normalize_media_src(&layer.src).into();
                        data["layers"][i]["mobile_src"] =
                            normalize_media_src(&layer.mobile_src).into();
                        let alt = placement_alt(
                            data["layers"][i]["alt"].as_str().unwrap_or(""),
                            data["layers"][i]["alt_decorative"]
                                .as_bool()
                                .unwrap_or(false),
                        )
                        .to_owned();
                        data["layers"][i]["alt"] = alt.into();
                    }
                    for (i, button) in buttons.iter().enumerate() {
                        data["buttons"][i]["image"] = normalize_media_src(&button.image).into();
                    }
                }
                PageSectionProps::Gallery { images, .. } => {
                    for (i, image) in images.iter().enumerate() {
                        data["images"][i]["src"] = normalize_media_src(&image.src).into();
                        let alt = placement_alt(
                            data["images"][i]["alt"].as_str().unwrap_or(""),
                            data["images"][i]["alt_decorative"]
                                .as_bool()
                                .unwrap_or(false),
                        )
                        .to_owned();
                        data["images"][i]["alt"] = alt.into();
                    }
                }
                PageSectionProps::Carousel { slides, .. } => {
                    for (i, slide) in slides.iter().enumerate() {
                        data["slides"][i]["heading_image"] =
                            normalize_media_src(&slide.heading_image).into();
                        data["slides"][i]["image"] = normalize_media_src(&slide.image).into();
                        data["slides"][i]["mobile_image"] =
                            normalize_media_src(&slide.mobile_image).into();
                        data["slides"][i]["thumbnail"] =
                            normalize_media_src(&slide.thumbnail).into();
                        let alt = placement_alt(
                            data["slides"][i]["alt"].as_str().unwrap_or(""),
                            data["slides"][i]["alt_decorative"]
                                .as_bool()
                                .unwrap_or(false),
                        )
                        .to_owned();
                        data["slides"][i]["alt"] = alt.into();
                    }
                }
                PageSectionProps::Video { url, poster, .. } => {
                    let mut player = video_source(url)?;
                    if !player.remote {
                        player.url = normalize_media_src(&player.url);
                    }
                    data["player"] = serde_json::to_value(player)?;
                    data["poster"] = normalize_media_src(poster).into();
                }
                PageSectionProps::Tabs { tabs, .. } => {
                    for (i, tab) in tabs.iter().enumerate() {
                        data["tabs"][i]["content"] = self.render(&tab.sections, false)?.into();
                    }
                }
                PageSectionProps::Group { sections } => {
                    data["content"] = self.render(sections, top && index == 0)?.into();
                }
            }
            data["id"] = if self.root_prefix == "section-" {
                section.id.clone()
            } else {
                root.clone()
            }
            .into();
            let catalog_presentation = matches!(
                &section.props,
                PageSectionProps::FeaturedPosts { .. }
                    | PageSectionProps::Posts {
                        presentation: crate::page_document::PostsPresentation::Section { .. },
                        ..
                    }
            );
            if !catalog_presentation {
                data["style"] = section.style.clone().into();
            }
            self.ctx.insert("section", &data);
            self.ctx.insert("first_section", &(top && index == 0));
            let override_template = format!("partials/page_{kind}.html");
            let mut body = if self.engine.has_template(self.theme, &override_template) {
                self.engine
                    .render(self.theme, &override_template, self.ctx)?
            } else {
                match &section.props {
                    PageSectionProps::FeaturedPosts { .. } => {
                        self.engine
                            .render(self.theme, "partials/hero.html", self.ctx)?
                    }
                    PageSectionProps::Masthead {} => self.engine.render(
                        self.theme,
                        "partials/section_masthead.html",
                        self.ctx,
                    )?,
                    PageSectionProps::Posts {
                        presentation: crate::page_document::PostsPresentation::Section { .. },
                        ..
                    } => self
                        .engine
                        .render(self.theme, "partials/section.html", self.ctx)?,
                    PageSectionProps::Posts { .. } => {
                        self.engine
                            .render(self.theme, "partials/home_posts.html", self.ctx)?
                    }
                    PageSectionProps::Spaces { .. } => {
                        self.engine
                            .render(self.theme, "partials/home_spaces.html", self.ctx)?
                    }
                    _ => authored_sections().render("section.html", self.ctx)?,
                }
            };
            if let PageSectionProps::Spaces { title, .. } = &section.props
                && !title.is_empty()
            {
                body = format!("<h2>{}</h2>{body}", escape_attr(title));
            }
            if let Some(navigation) = navigation {
                self.ctx.insert("pagination", &navigation);
                body.push_str(&self.engine.render(
                    self.theme,
                    "partials/pagination.html",
                    self.ctx,
                )?);
                self.ctx.remove("pagination");
            }
            let reveal = serde_json::to_value(section.reveal)?;
            let reveal = reveal
                .as_str()
                .filter(|s| *s != "none")
                .map(|s| format!(" data-sakka-reveal=\"{s}\""))
                .unwrap_or_default();
            let band_class = if section.band.full_bleed {
                " section-full-bleed"
            } else {
                ""
            };
            let sticky_class = if section.band.sticky {
                " section-sticky"
            } else {
                ""
            };
            if section.band.sticky {
                body = format!("<div class=\"section-sticky-content\">{body}</div>");
            }
            super::catalog::band_css(self.css, &root, &section.band);
            content.push_str(&format!("<section id=\"{root}\" data-page-section=\"{}\" data-section-style=\"{}\" class=\"page-section page-section--{kind} section-wrap{band_class}{sticky_class}\"{reveal}>{body}</section>", section.id, section.style));
            if section.css_enabled {
                self.css.push_str(&scoped_css(&section.css, &root)?);
            }
            if self.preview && self.run_scripts && section.script_enabled {
                append_script(
                    self.scripts,
                    self.snippets,
                    section.script.as_deref(),
                    &root,
                    true,
                )?;
            }
        }
        Ok(content)
    }
}
