//! The space mirror's HEAD around a post write, read from Git off the runtime.

use std::path::Path;

/// The mirror's HEAD commit before a write, when the space has a mirror.
pub(super) async fn before(project_dir: &Path, codename: Option<&str>) -> Option<String> {
    let (project_dir, codename) = (project_dir.to_path_buf(), codename?.to_owned());
    crate::blocking::run(move || sakka_git::codename_head_oid(&project_dir, &codename)).await
}

/// The mirror's HEAD after a write when it has moved past `before` and holds
/// the active source at `repo_rel`: the post's first readable revision.
pub(super) async fn after(
    project_dir: &Path,
    codename: &str,
    repo_rel: &str,
    before: Option<&String>,
) -> Option<String> {
    let (project_dir, codename) = (project_dir.to_path_buf(), codename.to_owned());
    let (repo_rel, before) = (repo_rel.to_owned(), before.cloned());
    crate::blocking::run(move || {
        let head = sakka_git::codename_head_oid(&project_dir, &codename)?;
        let moved = Some(&head) != before.as_ref();
        (moved && sakka_git::codename_head_matches_source(&project_dir, &codename, &repo_rel))
            .then_some(head)
    })
    .await
}
