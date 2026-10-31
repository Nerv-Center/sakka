//! Preserve managed identity when the filesystem reports an external source rename.
use notify::{
    Event, EventKind,
    event::{ModifyKind, RenameMode},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
#[derive(Default)]
pub(super) struct ManagedRenames {
    pending: HashMap<Option<usize>, PathBuf>,
}
impl ManagedRenames {
    pub(super) async fn process(
        &mut self,
        pool: &sakka_db::Pool,
        project: &Path,
        events: &[Event],
    ) -> anyhow::Result<()> {
        for event in events {
            match event.kind {
                EventKind::Modify(ModifyKind::Name(RenameMode::Both)) if event.paths.len() == 2 => {
                    self.capture(pool, project, &event.paths[0], &event.paths[1])
                        .await?
                }
                EventKind::Modify(ModifyKind::Name(RenameMode::From)) if event.paths.len() == 1 => {
                    anyhow::ensure!(
                        self.pending.len() < 256,
                        "Too many incomplete source renames"
                    );
                    self.pending
                        .insert(event.attrs.tracker(), event.paths[0].clone());
                }
                EventKind::Modify(ModifyKind::Name(RenameMode::To)) if event.paths.len() == 1 => {
                    if let Some(from) = self.pending.remove(&event.attrs.tracker()) {
                        self.capture(pool, project, &from, &event.paths[0]).await?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    async fn capture(
        &self,
        pool: &sakka_db::Pool,
        project: &Path,
        from: &Path,
        to: &Path,
    ) -> anyhow::Result<()> {
        let Some(old) = location(project, from) else {
            return Ok(());
        };
        let Some(new) = location(project, to) else {
            return Ok(());
        };
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(to)?
            .take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        anyhow::ensure!(
            bytes.len() <= 8 * 1024 * 1024,
            "Renamed source exceeds 8 MiB; file retained"
        );
        let raw = String::from_utf8(bytes)?;
        sakka_db::post_documents::observe_external_rename(
            pool,
            sakka_db::grant_authority::BackgroundWork::file_watcher(),
            &old,
            &new,
            &raw,
        )
        .await?;
        Ok(())
    }
}
fn location(project: &Path, path: &Path) -> Option<sakka_db::post_documents::PostLocation> {
    let relative = path.strip_prefix(project.join("content")).ok()?;
    let parts: Vec<_> = relative.components().collect();
    if parts.len() != 3 {
        return None;
    }
    let space = parts[0].as_os_str().to_str()?.to_string();
    let category = parts[1].as_os_str().to_str()?.to_string();
    let file = Path::new(parts[2].as_os_str());
    if file.extension()?.to_str()? != "typ" {
        return None;
    }
    let location = sakka_db::post_documents::PostLocation {
        space,
        category,
        slug: file.file_stem()?.to_str()?.into(),
    };
    location.validate().ok()?;
    Some(location)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn managed_real_file_rename_event_preserves_uuid_and_suppresses_private_destination() {
        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let dir = tmp.path().join("content/news/articles");
        std::fs::create_dir_all(&dir).unwrap();
        sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
            .execute(&pool)
            .await
            .unwrap();
        let uid =
            sakka_db::users::create(&pool, "rename-owner", "test", sakka_db::users::Role::User)
                .await
                .unwrap();
        sakka_db::permissions::set(&pool, uid, "news", "author")
            .await
            .unwrap();
        let raw = "---\ntitle = \"Original\"\ndate = \"2026-10-27\"\n---\nPublic A".to_string();
        let from = dir.join("original.typ");
        std::fs::write(&from, &raw).unwrap();
        let fm = sakka_content::content::frontmatter::parse_frontmatter(&raw)
            .unwrap()
            .0;
        sakka_db::posts::upsert(
            &pool,
            &sakka_db::posts::row_from_fm("news", "articles", "original", &fm, &from, Some(uid)),
        )
        .await
        .unwrap();
        let actor = sakka_db::test_support::writer(&pool, uid).await;
        let old = location(tmp.path(), &from).unwrap();
        let document = sakka_db::post_documents::adopt_legacy_post(
            &pool,
            actor.grant(),
            &old,
            &raw,
            chrono::Utc::now(),
        )
        .await
        .unwrap();
        let to = dir.join("external.typ");
        std::fs::rename(&from, &to).unwrap();
        let private = raw
            .replace("Original", "PRIVATE EXTERNAL")
            .replace("Public A", "Private B");
        std::fs::write(&to, &private).unwrap();
        let event = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(from)
            .add_path(to.clone());
        ManagedRenames::default()
            .process(&pool, tmp.path(), &[event])
            .await
            .unwrap();
        sakka_db::posts::sync_from_dir(&pool, &tmp.path().join("content"))
            .await
            .unwrap();
        let overlay = sakka_db::publications::posts::list_published_inputs(&pool, None)
            .await
            .unwrap();
        let target = location(tmp.path(), &to).unwrap();
        assert!(overlay.suppressed.contains(&target));
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = \"Rename fixture\"\nbase_url = \"\"\n",
        )
        .unwrap();
        let config = sakka_content::config::SiteConfig::load(tmp.path()).unwrap();
        let pre = sakka_content::content::graph::PreloadedConfig {
            spaces: Default::default(),
            categories: Default::default(),
            structure_by_theme: Default::default(),
            post_inputs: Some(std::sync::Arc::new(overlay.clone())),
        };
        let graph = sakka_content::content::graph::ContentGraph::load(
            &tmp.path().join("content"),
            config,
            false,
            Some(&pre),
        )
        .unwrap();
        assert_eq!(graph.all_content().len(), 1);
        assert_eq!(
            graph.content(graph.all_content()[0].0).frontmatter.title,
            "Original"
        );

        assert_eq!(overlay.posts.len(), 1);
        assert!(overlay.posts[0].envelope.raw().contains("Public A"));
        assert!(
            sakka_db::posts::find_title(&pool, "news", "articles", "external")
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            sakka_db::post_documents::get_document(&pool, &actor.reader(), &document.post_id)
                .await
                .unwrap(),
            document
        );
        let proposals = sakka_db::post_documents::list_external_proposals(
            &pool,
            &actor.reader(),
            &document.post_id,
        )
        .await
        .unwrap();
        assert_eq!(proposals.len(), 1);
        assert_eq!(proposals[0].location, target);
        assert_eq!(std::fs::read_to_string(to).unwrap(), private);
        sakka_db::test_support::cleanup(pool).await;
    }
}
