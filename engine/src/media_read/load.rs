use std::collections::HashSet;

use sakka_content::content::space_visibility::SpaceVisibility;

use super::{MediaFacts, RowFacts};

/// What `/media` and the cover save check load about one name.
pub(crate) struct NameFacts<'a> {
    local_backends: &'a HashSet<String>,
    space: Option<(String, Option<SpaceVisibility>)>,
    blocked: HashSet<String>,
    row: Option<sakka_db::media::MediaRow>,
}

impl<'a> NameFacts<'a> {
    pub(crate) fn new(local_backends: &'a HashSet<String>) -> Self {
        Self {
            local_backends,
            space: None,
            blocked: HashSet::new(),
            row: None,
        }
    }

    pub(crate) async fn load_space(
        &mut self,
        pool: &sakka_db::Pool,
        name: &str,
    ) -> anyhow::Result<()> {
        if let Some(slug) = sakka_content::media_scope::scoped_prefix(name) {
            let visibility = sakka_db::spaces::get(pool, slug)
                .await?
                .map(|row| row.visibility);
            self.space = Some((slug.to_owned(), visibility));
        }
        Ok(())
    }

    pub(crate) async fn load_rows(
        &mut self,
        pool: &sakka_db::Pool,
        name: &str,
    ) -> anyhow::Result<()> {
        for candidate in sakka_content::media_scope::canonical_filename_for_variant(name) {
            if sakka_db::media::uploads::read_blocked(pool, &candidate).await? {
                self.blocked.insert(candidate);
                break;
            }
            if let Some(row) = sakka_db::media::find(pool, &candidate).await? {
                self.row = Some(row);
                break;
            }
        }
        Ok(())
    }

    pub(crate) fn media_row(&self, name: &str) -> Option<&sakka_db::media::MediaRow> {
        self.row.as_ref().filter(|row| row.filename == name)
    }

    /// The first stored row selected by the candidate lookup, if any.
    pub(crate) fn selected_row(&self) -> Option<&sakka_db::media::MediaRow> {
        self.row.as_ref()
    }
}

impl MediaFacts for NameFacts<'_> {
    fn space_visibility(&self, slug: &str) -> Option<SpaceVisibility> {
        self.space
            .as_ref()
            .filter(|(loaded, _)| loaded == slug)
            .and_then(|(_, visibility)| *visibility)
    }

    fn read_blocked(&self, name: &str) -> bool {
        self.blocked.contains(name)
    }

    fn row(&self, name: &str) -> Option<RowFacts> {
        self.media_row(name).map(|row| RowFacts {
            is_private: row.is_private,
            on_this_disk: self.local_backends.contains(&row.backend),
        })
    }
}
