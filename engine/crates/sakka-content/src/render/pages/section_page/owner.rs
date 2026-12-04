//! Server-controlled identity, public paths and sidebar audience for a document.
//! URL paths are never used as unvalidated CSS IDs or filesystem components.

use super::*;

#[derive(Clone, Copy)]
pub(super) enum Owner<'a> {
    Page(&'a str),
    SpacePortal(SpaceId),
    SpacePage(SpaceId, &'a crate::space_page::SpacePageSnapshot),
    /// The instance home Portal at the site root.
    Home,
}

impl<'a> Owner<'a> {
    pub fn slug(self, graph: &'a ContentGraph) -> &'a str {
        match self {
            Self::Page(slug) => slug,
            Self::SpacePortal(id) => &graph.space(id).slug,
            Self::SpacePage(_, page) => &page.draft.slug,
            Self::Home => crate::home_portal::VALIDATION_SLUG,
        }
    }
    pub fn public_base(self, graph: &ContentGraph) -> String {
        let base = graph.config().base_url.trim_end_matches('/');
        match self {
            Self::Page(slug) => format!("{base}/{slug}"),
            Self::SpacePortal(id) => format!(
                "{base}/{}/{}",
                type_prefix(&graph.space(id).config.space_type),
                graph.space(id).slug
            ),
            Self::SpacePage(id, page) => format!(
                "{base}/{}/{}/{}",
                type_prefix(&graph.space(id).config.space_type),
                graph.space(id).slug,
                page.draft.slug
            ),
            Self::Home => base.to_owned(),
        }
    }
    pub fn root(self, graph: &ContentGraph) -> String {
        match self {
            Self::Page(slug) => format!("page-{slug}"),
            Self::SpacePortal(id) => format!("portal-{}", graph.space(id).slug),
            Self::SpacePage(_, page) => format!("owned-{}", page.key.as_str()),
            Self::Home => "home-portal".into(),
        }
    }
    pub fn section_prefix(self, graph: &ContentGraph) -> String {
        match self {
            Self::Page(_) => "section-".into(),
            Self::SpacePortal(_) | Self::SpacePage(..) | Self::Home => {
                format!("{}-section-", self.root(graph))
            }
        }
    }
    pub fn script_path(self, graph: &ContentGraph) -> String {
        match self {
            Self::Page(slug) => format!("pages/{slug}.js"),
            Self::SpacePortal(id) => format!("portals/{}.js", graph.space(id).slug),
            Self::SpacePage(_, page) => format!("space-pages/{}.js", page.key.as_str()),
            Self::Home => "home-portal.js".into(),
        }
    }
    pub fn space(self) -> Option<SpaceId> {
        match self {
            Self::SpacePortal(id) | Self::SpacePage(id, _) => Some(id),
            Self::Page(_) | Self::Home => None,
        }
    }
    /// Theme used when neither the document nor its space names one.
    pub fn default_theme(self, graph: &'a ContentGraph) -> &'a str {
        match self {
            Self::Home => graph.config().home_theme(),
            Self::Page(_) | Self::SpacePortal(_) | Self::SpacePage(..) => graph.config().theme(),
        }
    }
    /// Token scope of a document that has no space.
    pub fn default_scope(self) -> &'static str {
        match self {
            Self::Home => "homepage",
            Self::Page(_) | Self::SpacePortal(_) | Self::SpacePage(..) => "default",
        }
    }
    pub fn check(self, graph: &ContentGraph, document: &PageDocument) -> Result<()> {
        if let Self::Home = self {
            return crate::home_portal::validate_document(document);
        }
        document.validate(self.slug(graph))?;
        if let Some(id) = self.space() {
            let space = graph.space(id);
            if space.config.space_type != "blog" {
                bail!("Only blog spaces have authored Portals and supporting pages");
            }
            if document.theme.is_some()
                || document
                    .space
                    .as_deref()
                    .is_some_and(|slug| slug != space.slug)
            {
                bail!("Theme and ownership are inherited from the space");
            }
        }
        if let Self::SpacePage(id, page) = self {
            anyhow::ensure!(
                page.space == graph.space(id).slug,
                "Page does not belong to the requested space"
            );
            page.draft.validate(&page.space)?;
        }
        Ok(())
    }
    pub fn check_routes(self, graph: &ContentGraph, count: usize) -> Result<()> {
        let Self::SpacePortal(space) = self else {
            return Ok(());
        };
        if count <= 1 {
            return Ok(());
        }
        let routes: std::collections::HashSet<_> = graph
            .categories_of(space)
            .iter()
            .flat_map(|(id, category)| {
                let mut routes = vec![format!("{}/{}/", self.public_base(graph), category.slug)];
                routes.extend(
                    graph
                        .contents_of(*id)
                        .into_iter()
                        .map(|(id, _)| graph.url_path(id, &graph.config().base_url)),
                );
                routes
            })
            .collect();
        for page in 2..=count {
            let url = pagination::url(&self.public_base(graph), page);
            if routes.contains(&url) {
                bail!("Portal archive conflicts with existing route {url}");
            }
        }
        Ok(())
    }
}
