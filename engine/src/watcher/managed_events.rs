//! Preserve managed identity when the filesystem reports an external source rename.
use notify::{
    Event, EventKind,
    event::{ModifyKind, RenameMode},
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};
/// Unmatched rename starts kept for a later end event. A file moved out of the tree
/// never gets one, so the oldest is dropped past this count.
const MAX_PENDING_RENAMES: usize = 256;
#[derive(Default)]
pub(super) struct ManagedRenames {
    pending: VecDeque<(Option<usize>, PathBuf)>,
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
                    self.remember_start(event.attrs.tracker(), event.paths[0].clone());
                }
                EventKind::Modify(ModifyKind::Name(RenameMode::To)) if event.paths.len() == 1 => {
                    if let Some(from) = self.take_start(event.attrs.tracker()) {
                        self.capture(pool, project, &from, &event.paths[0]).await?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn remember_start(&mut self, tracker: Option<usize>, from: PathBuf) {
        self.take_start(tracker);
        if self.pending.len() >= MAX_PENDING_RENAMES
            && let Some((_, dropped)) = self.pending.pop_front()
        {
            tracing::warn!(path = %dropped.display(), "Unmatched source rename dropped");
        }
        self.pending.push_back((tracker, from));
    }
    fn take_start(&mut self, tracker: Option<usize>) -> Option<PathBuf> {
        let index = self.pending.iter().position(|(id, _)| *id == tracker)?;
        self.pending.remove(index).map(|(_, from)| from)
    }
    /// Only a database error leaves here; a failure with this one file is logged.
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
        let mut connection = pool.acquire().await?;
        let managed =
            sakka_db::posts::managed_at_in(&mut connection, &old.space, &old.category, &old.slug)
                .await?;
        drop(connection);
        if managed.is_none() {
            return Ok(());
        }
        let raw = match read_renamed_source(to) {
            Ok(raw) => raw,
            Err(error) => {
                tracing::warn!(path = %to.display(), error = %format!("{error:#}"), "Managed source rename skipped");
                return Ok(());
            }
        };
        match sakka_db::post_documents::observe_external_rename(
            pool,
            sakka_db::grant_authority::BackgroundWork::file_watcher(),
            &old,
            &new,
            &raw,
        )
        .await
        {
            Err(error) if error.is_database_failure() => Err(error.into()),
            Err(error) => {
                tracing::warn!(path = %to.display(), error = %error.cause(), "Managed source rename skipped");
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }
}
fn read_renamed_source(to: &Path) -> anyhow::Result<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(to)?
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(
        bytes.len() <= 8 * 1024 * 1024,
        "Renamed source exceeds 8 MiB; file retained"
    );
    Ok(String::from_utf8(bytes)?)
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
    async fn managed_rename_of_a_legacy_file_never_reads_it() {
        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let dir = tmp.path().join("content/news/articles");
        std::fs::create_dir_all(&dir).unwrap();
        let from = dir.join("binary.typ");
        let not_utf8 = dir.join("renamed.typ");
        std::fs::write(&not_utf8, [0xff, 0xfe, 0x00, 0x61]).unwrap();
        let oversize = dir.join("huge.typ");
        std::fs::write(&oversize, vec![b'x'; 8 * 1024 * 1024 + 1]).unwrap();
        let vanished = dir.join("vanished.typ");
        let rename = |to: &Path| {
            Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
                .add_path(from.clone())
                .add_path(to.to_owned())
        };
        ManagedRenames::default()
            .process(
                &pool,
                tmp.path(),
                &[rename(&not_utf8), rename(&oversize), rename(&vanished)],
            )
            .await
            .unwrap();
        assert_eq!(
            std::fs::read(&not_utf8).unwrap(),
            [0xff, 0xfe, 0x00, 0x61],
            "The file stays as it was"
        );
        sakka_db::test_support::cleanup(pool).await;
    }
}
