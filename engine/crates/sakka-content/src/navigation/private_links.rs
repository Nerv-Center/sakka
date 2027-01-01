//! Takes links into private spaces out of a public document.
//!
//! The export files of a public space hold its published documents, and
//! people without a role in a private space can read them. A link into the
//! private space would give them its key, and a list of its posts would give
//! them its slug, so the exports are written from documents without those.
//! What stays is what the site shows: a menu item or a button goes, an image,
//! a slide or the text of a link stays without its link, and a list of a
//! private space's posts stays empty. The stored document is not changed.
//!
//! An address that an author typed into a URL field or a text stays: the site
//! shows it too.

use super::{
    ContentKey, Destination, LinkDestination, NavigationDraft,
    identity::{ContentKind, OwnedSnapshots},
    private_spaces::PrivateSpaces,
    resolve::unlink_rich_text,
};
use crate::page_document::{
    PageButton, PageDocument, PageSection, PageSectionProps, PostsAllocation, PostsSource,
};
use anyhow::Result;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The longest label a report repeats, in characters.
const LABEL_LIMIT: usize = 120;
/// How many links a log line names.
const NAMED: usize = 3;

/// A link left out of the site because it leads into a private space. People
/// without a role in that space read the report, so this names the public
/// document and the link's own text, and nothing of the private space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct PrivateSpaceLink {
    /// The public document with the link, such as "header menu of news".
    pub document: String,
    /// The link's text. A link without text has the name of its image, slide
    /// or section, and a list of posts has its title.
    pub label: String,
}

/// The first links with their documents, for a log line. Labels are quoted and
/// escaped, because an author chose their text.
pub fn named(links: &[PrivateSpaceLink]) -> String {
    let mut named = links
        .iter()
        .take(NAMED)
        .map(|link| format!("{:?} in {}", link.label, link.document))
        .collect::<Vec<_>>()
        .join(", ");
    if links.len() > NAMED {
        named.push_str(&format!(" (and {} more)", links.len() - NAMED));
    }
    named
}

/// Take the links into `private` spaces out of the published documents of the
/// other spaces. Documents of private spaces stay as they are
/// and are not reported.
pub fn take_from_snapshots(
    snapshots: &mut OwnedSnapshots,
    private: &PrivateSpaces,
) -> Result<Vec<PrivateSpaceLink>> {
    let mut taken = Vec::new();
    if private.is_empty() {
        return Ok(taken);
    }
    let OwnedSnapshots {
        portals,
        pages,
        navigation,
        references,
    } = snapshots;
    let owners: HashMap<&str, &ContentKey> = references
        .iter()
        .filter(|r| r.kind == ContentKind::Space && !private.has_key(&r.key))
        .map(|r| (r.slug.as_str(), &r.key))
        .collect();
    for menus in navigation {
        if let Some(owner) = owners.get(menus.space.as_str()) {
            taken.extend(take_from_menus(
                &mut menus.draft,
                private,
                &menus.space,
                owner,
            ));
        }
    }
    for portal in portals {
        if let Some(owner) = owners.get(portal.space.as_str()) {
            taken.extend(take_from_document(
                &mut portal.draft.document,
                private,
                Some(owner),
                &format!("Portal of {}", portal.space),
            )?);
        }
    }
    for page in pages {
        if let Some(owner) = owners.get(page.space.as_str()) {
            taken.extend(take_from_document(
                &mut page.draft.document,
                private,
                Some(owner),
                &format!("page {}/{}", page.space, page.draft.slug),
            )?);
        }
    }
    Ok(taken)
}

/// Take the items that lead into `private` spaces out of the menus of `space`,
/// whose key is `owner`.
fn take_from_menus(
    draft: &mut NavigationDraft,
    private: &PrivateSpaces,
    space: &str,
    owner: &ContentKey,
) -> Vec<PrivateSpaceLink> {
    let mut taken = Vec::new();
    for (slot, items) in &mut draft.menus {
        items.retain(|item| {
            let keep = !private.is_reached_by(&item.target, Some(owner));
            if !keep {
                taken.push(PrivateSpaceLink {
                    document: format!("{slot} menu of {space}"),
                    label: shortened(&item.label),
                });
            }
            keep
        });
    }
    taken
}

/// Take the links into `private` spaces out of `document`, which the report
/// calls `name`. `owner` is the key of the space the document belongs to.
pub fn take_from_document(
    document: &mut PageDocument,
    private: &PrivateSpaces,
    owner: Option<&ContentKey>,
    name: &str,
) -> Result<Vec<PrivateSpaceLink>> {
    let mut links = Links {
        private,
        owner,
        labels: Vec::new(),
    };
    links.take_from_sections(&mut document.sections)?;
    Ok(links
        .labels
        .into_iter()
        .map(|label| PrivateSpaceLink {
            document: name.to_owned(),
            label,
        })
        .collect())
}

struct Links<'a> {
    private: &'a PrivateSpaces,
    owner: Option<&'a ContentKey>,
    /// The labels of the links taken so far, in document order.
    labels: Vec<String>,
}

impl Links<'_> {
    fn take_from_sections(&mut self, sections: &mut [PageSection]) -> Result<()> {
        for section in sections {
            self.take_from_section(section)?;
        }
        Ok(())
    }

    fn take_from_section(&mut self, section: &mut PageSection) -> Result<()> {
        let PageSection {
            id,
            name,
            links,
            props,
            ..
        } = section;
        let fallback: &str = if name.trim().is_empty() { id } else { name };
        let hidden: BTreeSet<String> = links
            .iter()
            .filter(|(_, link)| self.is_private(&link.target))
            .map(|(marker, _)| marker.clone())
            .collect();
        match props {
            PageSectionProps::Hero {
                title,
                cta_text,
                cta_target,
                cta_section_id,
                buttons,
                ..
            } => {
                if self.take_target(cta_target, cta_section_id) {
                    self.label(&[cta_text, title, fallback]);
                    cta_text.clear();
                }
                self.take_buttons(buttons, fallback);
            }
            PageSectionProps::Buttons { body, items, .. } => {
                self.take_text_links(body, links, &hidden, fallback)?;
                self.take_buttons(items, fallback);
            }
            PageSectionProps::Text { body, .. } => {
                self.take_text_links(body, links, &hidden, fallback)?;
            }
            PageSectionProps::Gallery { images, .. } => {
                for image in images {
                    if self.take_target(&mut image.target, &mut image.section_id) {
                        self.label(&[&image.caption, &image.alt, fallback]);
                    }
                }
            }
            PageSectionProps::Carousel { slides, .. } => {
                for slide in slides {
                    self.take_text_links(&mut slide.body, links, &hidden, fallback)?;
                    if self.take_target(&mut slide.target, &mut slide.section_id) {
                        self.label(&[&slide.label, &slide.title, fallback]);
                        slide.label.clear();
                    }
                }
            }
            PageSectionProps::Tabs { tabs, .. } => {
                for tab in tabs {
                    self.take_from_sections(&mut tab.sections)?;
                }
            }
            PageSectionProps::Group { sections } => self.take_from_sections(sections)?,
            PageSectionProps::Posts {
                title,
                source,
                count,
                pagination,
                allocation,
                space,
                category,
                tag,
                byline,
                slugs,
                ..
            } => {
                let picked = self.take_picked_posts(slugs);
                let whole_space = space.as_deref().is_some_and(|s| self.private.has_space(s));
                if whole_space {
                    for filter in [space, category, tag, byline] {
                        *filter = None;
                    }
                    // Without its space the list would show other posts.
                    if matches!(source, PostsSource::Recent) {
                        *count = Some(0);
                        *pagination = false;
                        *allocation = PostsAllocation::Independent;
                    }
                }
                let shown = match source {
                    PostsSource::Featured => picked,
                    PostsSource::Recent => whole_space,
                };
                if shown {
                    self.label(&[title, fallback]);
                }
            }
            PageSectionProps::FeaturedPosts { feature } => {
                if self.take_picked_posts(&mut feature.slugs) && feature.source == "picked" {
                    self.label(&[fallback]);
                }
            }
            PageSectionProps::Masthead {}
            | PageSectionProps::Video { .. }
            | PageSectionProps::Spaces { .. } => {}
        }
        links.retain(|marker, _| !hidden.contains(marker));
        Ok(())
    }

    fn is_private(&self, target: &Destination) -> bool {
        self.private.is_reached_by(target, self.owner)
    }

    /// Clear a destination in a private space. Whether there was one.
    fn take_target(
        &self,
        target: &mut Option<Destination>,
        section_id: &mut Option<String>,
    ) -> bool {
        let private = target
            .as_ref()
            .is_some_and(|target| self.is_private(target));
        if private {
            *target = None;
            *section_id = None;
        }
        private
    }

    fn take_buttons(&mut self, buttons: &mut Vec<PageButton>, fallback: &str) {
        for button in buttons.extract_if(.., |button| {
            button
                .target
                .as_ref()
                .is_some_and(|target| self.private.is_reached_by(target, self.owner))
        }) {
            self.labels.push(first_named(&[&button.label, fallback]));
        }
    }

    /// Take the posts of private spaces out of a list of picked posts, whose
    /// addresses start with the space. Whether there was one.
    fn take_picked_posts(&self, slugs: &mut Vec<String>) -> bool {
        let count = slugs.len();
        slugs.retain(|slug| {
            !slug
                .split('/')
                .next()
                .is_some_and(|space| self.private.has_space(space))
        });
        slugs.len() < count
    }

    fn take_text_links(
        &mut self,
        body: &mut String,
        links: &BTreeMap<String, LinkDestination>,
        hidden: &BTreeSet<String>,
        fallback: &str,
    ) -> Result<()> {
        if hidden.is_empty() {
            return Ok(());
        }
        let (unlinked, texts) = unlink_rich_text(body, links, hidden)?;
        *body = unlinked;
        for text in texts {
            self.label(&[&text, fallback]);
        }
        Ok(())
    }

    fn label(&mut self, names: &[&str]) {
        self.labels.push(first_named(names));
    }
}

/// The first of `names` that is not blank.
fn first_named(names: &[&str]) -> String {
    shortened(
        names
            .iter()
            .find(|name| !name.trim().is_empty())
            .unwrap_or(&""),
    )
}

fn shortened(label: &str) -> String {
    let label = label.trim();
    match label.char_indices().nth(LABEL_LIMIT) {
        Some((end, _)) => format!("{}…", &label[..end]),
        None => label.to_owned(),
    }
}

#[cfg(test)]
mod tests;
