//! Resolve typed destinations against one validated public content snapshot.
use crate::navigation::{ContentKey, Destination, LinkDestination, NavigationDraft, SpaceSelector};
use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{Arc, Mutex},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DestinationKind {
    Portal,
    Page,
    Category,
    Post,
}

#[derive(Debug, Clone)]
pub struct PublishedDestination {
    pub key: ContentKey,
    pub owner_key: ContentKey,
    pub kind: DestinationKind,
    pub url: String,
    pub sections: BTreeMap<String, String>,
}

#[derive(Debug, Default, Clone)]
pub struct PublishedDestinationIndex {
    entries: HashMap<ContentKey, PublishedDestination>,
    /// Content the build left out because its stored names break the
    /// identifier rule, by key, with its address.
    left_out: HashMap<ContentKey, String>,
    /// Addresses of left-out content that links pointed at. Clones share it,
    /// so links resolved while rendering are recorded once for the build.
    unlinked: Arc<Mutex<BTreeSet<String>>>,
}
#[derive(Debug, Clone, Serialize)]
pub struct ResolvedLink {
    pub id: String,
    pub label: String,
    pub href: String,
    pub active: bool,
    pub new_tab: bool,
    pub icon: Option<String>,
}
pub type ResolvedMenus = BTreeMap<String, Vec<ResolvedLink>>;

impl PublishedDestinationIndex {
    pub fn insert(&mut self, entry: PublishedDestination) -> Result<()> {
        ensure!(
            !self.entries.contains_key(&entry.key),
            "Duplicate public content identity"
        );
        let path = public_path(&entry.url)?;
        super::routes::output_file(&path)?;
        for (id, anchor) in &entry.sections {
            ensure!(
                crate::page_document::valid_identifier(id)
                    && crate::page_document::valid_identifier(anchor),
                "Invalid section anchor"
            );
        }
        if entry.kind == DestinationKind::Portal {
            ensure!(
                entry.owner_key == entry.key,
                "Portal identity must match its owner"
            );
        }
        self.entries.insert(entry.key.clone(), entry);
        Ok(())
    }

    pub fn get(&self, key: &ContentKey) -> Option<&PublishedDestination> {
        self.entries.get(key)
    }
    pub fn entries(&self) -> impl Iterator<Item = &PublishedDestination> {
        self.entries.values()
    }

    /// Record the content the build left out, by key, with its address.
    pub fn set_left_out(&mut self, left_out: HashMap<ContentKey, String>) {
        self.left_out = left_out;
    }

    /// Keys of the content the build left out.
    pub fn left_out_keys(&self) -> std::collections::HashSet<ContentKey> {
        self.left_out.keys().cloned().collect()
    }

    /// Addresses of left-out content that links pointed at, sorted.
    pub fn unlinked(&self) -> Vec<String> {
        self.unlinked
            .lock()
            .expect("left-out link lock")
            .iter()
            .cloned()
            .collect()
    }

    /// [`Self::resolve`], except that a destination the build left out, or
    /// one in a left-out space, gives `None` instead of an error and its
    /// address is recorded, so the link is dropped and the build goes on.
    pub fn resolve_published(
        &self,
        target: &Destination,
        current: Option<&ContentKey>,
        section: Option<&str>,
    ) -> Result<Option<String>> {
        let (scope, key) = match target {
            Destination::Url { .. } => return self.resolve(target, current, section).map(Some),
            Destination::Portal { scope } => (scope, None),
            Destination::Page { scope, key }
            | Destination::Category { scope, key }
            | Destination::Post { scope, key } => (scope, Some(key)),
        };
        let owner = match scope {
            SpaceSelector::ThisSpace {} => current,
            SpaceSelector::Space { key } => Some(key),
        };
        let left_out = owner
            .and_then(|owner| self.left_out.get(owner))
            .or_else(|| key.and_then(|key| self.left_out.get(key)));
        if let Some(address) = left_out {
            self.unlinked
                .lock()
                .map_err(|_| anyhow::anyhow!("Left-out link list lock is poisoned"))?
                .insert(address.clone());
            return Ok(None);
        }
        self.resolve(target, current, section).map(Some)
    }

    pub fn resolve(
        &self,
        target: &Destination,
        current: Option<&ContentKey>,
        section: Option<&str>,
    ) -> Result<String> {
        target.validate(section)?;
        let (scope, key, kind) = match target {
            Destination::Url { url } => return Ok(url.clone()),
            Destination::Portal { scope } => (scope, None, DestinationKind::Portal),
            Destination::Page { scope, key } => (scope, Some(key), DestinationKind::Page),
            Destination::Category { scope, key } => (scope, Some(key), DestinationKind::Category),
            Destination::Post { scope, key } => (scope, Some(key), DestinationKind::Post),
        };
        let owner = match scope {
            SpaceSelector::ThisSpace {} => {
                current.ok_or_else(|| anyhow::anyhow!("This link requires an owning space"))?
            }
            SpaceSelector::Space { key } => key,
        };
        let space = self
            .entries
            .get(owner)
            .ok_or_else(|| anyhow::anyhow!("Destination space is unavailable"))?;
        ensure!(
            space.kind == DestinationKind::Portal,
            "Destination space is unavailable"
        );
        let target = self
            .entries
            .get(key.unwrap_or(owner))
            .ok_or_else(|| anyhow::anyhow!("Destination is unpublished or unavailable"))?;
        ensure!(
            &target.owner_key == owner && target.kind == kind,
            "Destination does not belong to the selected space"
        );
        let mut url = target.url.clone();
        if let Some(section) = section {
            let anchor = target
                .sections
                .get(section)
                .ok_or_else(|| anyhow::anyhow!("Destination section is unavailable"))?;
            url.push('#');
            url.push_str(anchor);
        }
        Ok(url)
    }

    pub fn menus(
        &self,
        draft: &NavigationDraft,
        owner: &ContentKey,
        current_url: &str,
    ) -> Result<ResolvedMenus> {
        draft.validate()?;
        draft
            .menus
            .iter()
            .map(|(slot, items)| {
                let links = items
                    .iter()
                    .filter_map(|item| {
                        let href = match self.resolve_published(
                            &item.target,
                            Some(owner),
                            item.section_id.as_deref(),
                        ) {
                            Ok(Some(href)) => href,
                            Ok(None) => return None,
                            Err(error) => return Some(Err(error)),
                        };
                        let active = href
                            .split('#')
                            .next()
                            .unwrap_or(&href)
                            .trim_end_matches('/')
                            == current_url
                                .split('#')
                                .next()
                                .unwrap_or(current_url)
                                .trim_end_matches('/');
                        Some(Ok(ResolvedLink {
                            id: item.id.clone(),
                            label: item.label.clone(),
                            href,
                            active,
                            new_tab: item.new_tab,
                            icon: item.icon.clone(),
                        }))
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok((slot.clone(), links))
            })
            .collect()
    }
}

fn public_path(value: &str) -> Result<String> {
    if value.starts_with('/') {
        return Ok(value.into());
    }
    let url = url::Url::parse(value)?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "Invalid public destination URL"
    );
    Ok(url.path().into())
}

const MARKER: &str = "#sakka-link-";

/// Inert fragment markers live in authored HTML; sidecars carry their authority.
/// A link to content the build left out keeps its text and loses its href.
/// The HTML parser decodes attributes before the resolver sees them. Sanitizing
/// and escaping happen before serialization, including new-tab rel protection.
pub fn resolve_rich_text(
    body: &str,
    links: &BTreeMap<String, LinkDestination>,
    index: &PublishedDestinationIndex,
    owner: Option<&ContentKey>,
) -> Result<String> {
    let resolved = links
        .iter()
        .map(|(id, link)| {
            (
                id.clone(),
                index
                    .resolve_published(&link.target, owner, link.section_id.as_deref())
                    .map_err(|e| e.to_string()),
            )
        })
        .collect();
    rewrite_rich_text(body, resolved)
}

/// Save validates marker/sidecar correspondence without rewriting legacy text.
pub fn validate_rich_text_markers(
    body: &str,
    links: &BTreeMap<String, LinkDestination>,
) -> Result<()> {
    let resolved = links
        .iter()
        .map(|(id, link)| {
            (
                id.clone(),
                link.validate()
                    .map(|_| Some("#".into()))
                    .map_err(|e| e.to_string()),
            )
        })
        .collect();
    rewrite_rich_text(body, resolved)?;
    Ok(())
}

fn rewrite_rich_text(
    body: &str,
    resolved: BTreeMap<String, std::result::Result<Option<String>, String>>,
) -> Result<String> {
    let error = Arc::new(Mutex::new(None));
    let callback_error = Arc::clone(&error);
    let cleaned = ammonia::Builder::default()
        .add_generic_attributes(&["class"])
        .add_tag_attributes("a", &["target"])
        .link_rel(Some("noopener noreferrer"))
        .attribute_filter(move |element, attribute, value| {
            if element == "a"
                && attribute == "href"
                && let Some(id) = value.strip_prefix(MARKER)
            {
                let result = if crate::page_document::valid_identifier(id) {
                    resolved.get(id).cloned().unwrap_or_else(|| {
                        Err("Link destination is missing; choose it again".into())
                    })
                } else {
                    Err("Invalid link marker".into())
                };
                return match result {
                    Ok(Some(url)) => Some(Cow::Owned(url)),
                    // A link to left-out content keeps its text and loses its href.
                    Ok(None) => None,
                    Err(e) => {
                        *callback_error.lock().expect("link validation lock") = Some(e);
                        None
                    }
                };
            }
            if attribute == "target" && !matches!(value, "_blank" | "_self") {
                return None;
            }
            Some(Cow::Borrowed(value))
        })
        .clean(body)
        .to_string();
    #[allow(
        clippy::unwrap_in_result,
        reason = "a poisoned lock means another thread panicked mid-update"
    )]
    if let Some(error) = error.lock().expect("link validation lock").take() {
        bail!("{error}");
    }
    Ok(cleaned)
}

#[cfg(test)]
mod tests;
