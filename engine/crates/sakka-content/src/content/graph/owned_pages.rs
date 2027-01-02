//! Published owned resources and their public destination index. Private drafts
//! never enter this graph; export loading and database preload use one contract.
use super::*;
use crate::{
    navigation::{
        ContentKey, NavigationSnapshot,
        identity::{self, ContentKind, OwnedSnapshots, ReferenceAddress},
        private_links::{self, PrivateSpaceLink},
        resolve::{DestinationKind, PublishedDestination, PublishedDestinationIndex},
    },
    space_page::SpacePageSnapshot,
};

mod exports;
#[cfg(test)]
mod tests;

#[derive(Debug, Default)]
pub(super) struct OwnedContent {
    snapshots: OwnedSnapshots,
    /// References the build left out (see [`identity::left_out`]). They
    /// match nothing in the build, but exports carry them for links to
    /// that content. Those of private spaces are not kept.
    left_out_references: Vec<ReferenceAddress>,
    /// The links taken out of `snapshots` because they lead into a private
    /// space.
    private_links: Vec<PrivateSpaceLink>,
    index: PublishedDestinationIndex,
    owners: HashMap<String, ContentKey>,
    navigation_lookup: HashMap<String, usize>,
}

impl ContentGraph {
    pub fn owned_pages(&self) -> &[SpacePageSnapshot] {
        &self.owned.snapshots.pages
    }
    pub fn owned_navigation(&self) -> &[NavigationSnapshot] {
        &self.owned.snapshots.navigation
    }
    pub fn navigation_for(&self, space: &str) -> Option<&NavigationSnapshot> {
        self.owned
            .navigation_lookup
            .get(space)
            .map(|&i| &self.owned.snapshots.navigation[i])
    }
    pub fn published_destinations(&self) -> &PublishedDestinationIndex {
        &self.owned.index
    }
    pub fn owner_key(&self, space: &str) -> Option<&ContentKey> {
        self.owned.owners.get(space)
    }
    /// The key that "this space" stands for in a document of `space`, which
    /// can be private: a page outside every space's folder can belong to one.
    pub fn link_owner(&self, space: &str) -> Option<&ContentKey> {
        self.owner_key(space)
            .or_else(|| self.owned.index.private().space_key(space))
    }
    /// Addresses of left-out content that published links pointed at. The
    /// links were dropped; the list grows as pages render.
    pub fn links_to_left_out(&self) -> Vec<String> {
        self.owned.index.unlinked()
    }
    /// Links that were taken out of the published menus, Portals and pages
    /// of public spaces because they lead into a private space.
    pub fn links_to_private_spaces(&self) -> &[PrivateSpaceLink] {
        &self.owned.private_links
    }
    /// The links of another public document, called `name`, into private
    /// spaces. Rendering leaves them out. `space` is the space the document
    /// belongs to.
    pub fn private_links_in(
        &self,
        document: &crate::page_document::PageDocument,
        space: Option<&str>,
        name: &str,
    ) -> Result<Vec<PrivateSpaceLink>> {
        let private = self.owned.index.private();
        if private.is_empty() {
            return Ok(Vec::new());
        }
        let owner = space.and_then(|slug| self.link_owner(slug));
        private_links::take_from_document(&mut document.clone(), private, owner, name)
    }
    pub fn reference_addresses(&self) -> &[ReferenceAddress] {
        &self.owned.snapshots.references
    }

    pub fn public_owned_snapshots(&self) -> OwnedSnapshots {
        OwnedSnapshots {
            portals: self
                .owned
                .snapshots
                .portals
                .iter()
                .filter(|p| self.owned.owners.contains_key(&p.space))
                .cloned()
                .collect(),
            pages: self
                .owned
                .snapshots
                .pages
                .iter()
                .filter(|p| self.owned.index.get(&p.key).is_some())
                .cloned()
                .collect(),
            navigation: self
                .owned
                .snapshots
                .navigation
                .iter()
                .filter(|n| self.owned.owners.contains_key(&n.space))
                .cloned()
                .collect(),
            references: self
                .owned
                .snapshots
                .references
                .iter()
                .filter(|r| self.owned.index.get(&r.key).is_some())
                .chain(&self.owned.left_out_references)
                .cloned()
                .collect(),
        }
    }

    pub fn set_owned_snapshots(&mut self, mut snapshots: OwnedSnapshots) -> Result<()> {
        // `load` leaves out content whose stored names break the identifier
        // rule, so their references match nothing. Set them aside, with those
        // of a left-out space's categories and posts, instead of failing.
        // Links to them are dropped from the site, so keep each one's address
        // for the report, and keep the references for the exports.
        let left_out = identity::left_out(&snapshots.references);
        let private = self.space_access.private_spaces(&snapshots.references);
        let (mut left_out_references, references): (Vec<_>, Vec<_>) =
            std::mem::take(&mut snapshots.references)
                .into_iter()
                .partition(|r| left_out.contains_key(&r.key));
        snapshots.references = references;
        left_out_references.retain(|r| !private.has_key(&r.key));
        let private_links = private_links::take_from_snapshots(&mut snapshots, &private)?;
        let mut refs = HashMap::new();
        let mut addresses = std::collections::HashSet::new();
        for reference in &snapshots.references {
            reference.validate()?;
            anyhow::ensure!(
                refs.insert(reference.key.clone(), reference).is_none(),
                "Duplicate exported identity"
            );
            anyhow::ensure!(
                addresses.insert((
                    reference.kind,
                    reference.owner_key.clone(),
                    reference.category.clone(),
                    reference.slug.clone()
                )),
                "Multiple identities share a content address"
            );
        }
        let spaces: HashMap<_, _> = self
            .spaces()
            .into_iter()
            .filter(|(_, s)| s.config.visibility.is_readable_without_role())
            .map(|(id, s)| (s.slug.as_str(), id))
            .collect();
        let mut owners = HashMap::new();
        let mut index = PublishedDestinationIndex::default();
        index.set_left_out(left_out);
        index.set_private(private);
        for reference in snapshots
            .references
            .iter()
            .filter(|r| r.kind == ContentKind::Space)
        {
            let Some(&space) = spaces.get(reference.slug.as_str()) else {
                continue;
            };
            owners.insert(reference.slug.clone(), reference.key.clone());
            let document = self.portal(space);
            let sections = anchors(document, &format!("portal-{}-section-", reference.slug))?;
            index.insert(PublishedDestination {
                key: reference.key.clone(),
                owner_key: reference.key.clone(),
                kind: DestinationKind::Portal,
                url: space_url(self, space),
                sections,
            })?;
        }
        let mut pages = HashMap::new();
        for page in &snapshots.pages {
            page.draft.validate(&page.space)?;
            anyhow::ensure!(page.revision > 0, "Invalid page revision");
            anyhow::ensure!(
                pages.insert(page.key.clone(), page).is_none(),
                "Duplicate owned page identity"
            );
            let Some(&space) = spaces.get(page.space.as_str()) else {
                continue;
            };
            anyhow::ensure!(
                self.space(space).config.space_type == "blog",
                "Page owner must remain a blog space"
            );
            let owner = owners
                .get(&page.space)
                .ok_or_else(|| anyhow::anyhow!("Page owner has no exported identity"))?;
            let reference = refs
                .get(&page.key)
                .ok_or_else(|| anyhow::anyhow!("Page has no exported identity"))?;
            anyhow::ensure!(
                reference.kind == ContentKind::Page
                    && reference.owner_key.as_ref() == Some(owner)
                    && reference.slug == page.draft.slug,
                "Page identity does not match its published snapshot"
            );
            let sections = anchors(
                Some(&page.draft.document),
                &format!("owned-{}-section-", page.key.as_str()),
            )?;
            index.insert(PublishedDestination {
                key: page.key.clone(),
                owner_key: owner.clone(),
                kind: DestinationKind::Page,
                url: format!("{}{}/", space_url(self, space), page.draft.slug),
                sections,
            })?;
        }
        // Index each address once; scanning a category's articles for every
        // exported reference makes a large imported site quadratic.
        let mut categories = HashMap::new();
        let mut articles = HashMap::new();
        for &space in spaces.values() {
            for (category, data) in self.categories_of(space) {
                categories.insert((space, data.slug.as_str()), category);
                for (id, article) in self.contents_of(category) {
                    articles.insert((category, article.slug.as_str()), (id, article));
                }
            }
        }
        for reference in snapshots
            .references
            .iter()
            .filter(|r| matches!(r.kind, ContentKind::Category | ContentKind::Post))
        {
            let owner = reference.owner_key.as_ref().expect("validated owner");
            let Some(owner_ref) = refs.get(owner) else {
                anyhow::bail!("Reference owner is missing")
            };
            anyhow::ensure!(
                owner_ref.kind == ContentKind::Space,
                "Invalid reference owner kind"
            );
            let Some(&space) = spaces.get(owner_ref.slug.as_str()) else {
                continue;
            };
            let category_slug = if reference.kind == ContentKind::Category {
                &reference.slug
            } else {
                &reference.category
            };
            let Some(&category) = categories.get(&(space, category_slug.as_str())) else {
                continue;
            };
            let (kind, url) = if reference.kind == ContentKind::Category {
                (
                    DestinationKind::Category,
                    format!("{}{category_slug}/", space_url(self, space)),
                )
            } else {
                let Some(&(id, content)) = articles.get(&(category, reference.slug.as_str()))
                else {
                    continue;
                };
                if content.frontmatter.draft
                    || content.frontmatter.deleted_at.is_some()
                    || !content.frontmatter.visibility.is_readable_without_grant()
                    || crate::content::publish_at::hidden_by_publish_at(
                        content.frontmatter.publish_at.as_deref(),
                    )
                {
                    continue;
                }
                (
                    DestinationKind::Post,
                    self.url_path(id, self.config().base_url.trim_end_matches('/')),
                )
            };
            index.insert(PublishedDestination {
                key: reference.key.clone(),
                owner_key: owner.clone(),
                kind,
                url,
                sections: Default::default(),
            })?;
        }
        let mut navigation_lookup = HashMap::new();
        for (i, navigation) in snapshots.navigation.iter().enumerate() {
            navigation.draft.validate()?;
            anyhow::ensure!(
                navigation.revision > 0
                    && navigation_lookup
                        .insert(navigation.space.clone(), i)
                        .is_none(),
                "Invalid or duplicate navigation snapshot"
            );
            if let Some(&space) = spaces.get(navigation.space.as_str()) {
                anyhow::ensure!(
                    self.space(space).config.space_type == "blog",
                    "Navigation owner must remain a blog space"
                );
                let owner = owners
                    .get(&navigation.space)
                    .ok_or_else(|| anyhow::anyhow!("Navigation owner has no exported identity"))?;
                index.menus(&navigation.draft, owner, "")?;
            }
        }
        self.owned = OwnedContent {
            snapshots,
            left_out_references,
            private_links,
            index,
            owners,
            navigation_lookup,
        };
        Ok(())
    }
}

fn space_url(graph: &ContentGraph, space: SpaceId) -> String {
    format!(
        "{}/{}/{}/",
        graph.config().base_url.trim_end_matches('/'),
        type_prefix(&graph.space(space).config.space_type),
        graph.space(space).slug
    )
}
fn anchors(
    document: Option<&crate::page_document::PageDocument>,
    prefix: &str,
) -> Result<BTreeMap<String, String>> {
    let mut result = BTreeMap::new();
    if let Some(document) = document {
        for section in document.all_sections()? {
            result.insert(section.id.clone(), format!("{prefix}{}", section.id));
        }
    }
    Ok(result)
}
