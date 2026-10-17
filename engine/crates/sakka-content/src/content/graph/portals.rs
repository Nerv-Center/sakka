//! Published Portal documents loaded from fixed exports for filesystem builds,
//! or supplied in one batch by database builds. Private drafts never enter here.

use super::*;
use crate::{page_document::PageDocument, space_portal::PortalSnapshot};
use std::io::Read;

impl ContentGraph {
    pub fn portal(&self, space: SpaceId) -> Option<&PageDocument> {
        self.portals.get(&self.space(space).slug)
    }

    pub fn set_portals(&mut self, snapshots: &[PortalSnapshot]) -> Result<()> {
        let mut portals = HashMap::new();
        for snapshot in snapshots {
            if let Some((_, space)) = self
                .spaces()
                .into_iter()
                .find(|(_, space)| space.slug == snapshot.space)
            {
                snapshot.draft.validate(&space.slug)?;
                anyhow::ensure!(
                    space.config.space_type == "blog",
                    "Portal owner must remain a blog space"
                );
                portals.insert(snapshot.space.clone(), snapshot.draft.document.clone());
            }
        }
        self.portals = portals;
        Ok(())
    }

    pub(super) fn load_portal_exports(&mut self, content_dir: &Path) -> Result<()> {
        let mut portals = HashMap::new();
        let content = content_dir.canonicalize()?;
        for (_, space) in self.spaces() {
            let path = content_dir.join(&space.slug).join("_portal.json");
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            let owner = path.parent().expect("fixed export has a parent");
            anyhow::ensure!(
                !std::fs::symlink_metadata(owner)?.file_type().is_symlink()
                    && owner.canonicalize()?.parent() == Some(content.as_path()),
                "Portal export escaped its content directory"
            );
            anyhow::ensure!(
                metadata.is_file() && !metadata.file_type().is_symlink(),
                "Portal export must be a regular file"
            );
            let mut bytes = Vec::new();
            std::fs::File::open(&path)?
                .take(1024 * 1024 + 1)
                .read_to_end(&mut bytes)?;
            anyhow::ensure!(bytes.len() <= 1024 * 1024, "Portal export exceeds 1 MiB");
            let (document, _) =
                crate::navigation::identity::read_portal_export(&bytes, &space.slug)
                    .with_context(|| format!("Invalid Portal export for {}", space.slug))?;
            crate::space_portal::SpacePortalDraft {
                document: document.clone(),
            }
            .validate(&space.slug)?;
            anyhow::ensure!(
                space.config.space_type == "blog",
                "Only blog spaces can load Portal exports"
            );
            portals.insert(space.slug.clone(), document);
        }
        self.portals = portals;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn published_export_is_loaded_and_invalid_versions_fail_closed() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("sakka.toml"), "title='Test'\nbase_url=''\n").unwrap();
        let space = tmp.path().join("content/news");
        std::fs::create_dir_all(&space).unwrap();
        std::fs::write(space.join("_space.toml"), "name='News'\n").unwrap();
        std::fs::write(space.join("_portal.json"),r#"{"version":2,"sections":[{"id":"copy","name":"Copy","type":"text","body":"Published text"}]}"#).unwrap();
        let config = SiteConfig::load(tmp.path()).unwrap();
        let graph =
            ContentGraph::load(&tmp.path().join("content"), config.clone(), false, None).unwrap();
        assert_eq!(
            graph.portal(graph.spaces()[0].0).unwrap().sections[0].name,
            "Copy"
        );
        std::fs::write(
            space.join("_portal.json"),
            r#"{"version":99,"sections":[]}"#,
        )
        .unwrap();
        assert!(ContentGraph::load(&tmp.path().join("content"), config, false, None).is_err());
    }
}
