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

/// Commit the saved source and return its verified new revision. The caller
/// holds the project write guard for the commit and the history update.
pub(super) async fn commit_saved(
    project: &Path,
    codename: &str,
    relative: String,
    message: String,
    before: Option<&String>,
) -> Option<String> {
    let (project, codename, before) = (project.to_path_buf(), codename.to_owned(), before.cloned());
    crate::blocking::run(move || {
        let verify = || -> anyhow::Result<Option<String>> {
            let repo_relative = relative.strip_prefix("content/").ok_or_else(|| {
                anyhow::anyhow!("Saved post path is outside the content directory")
            })?;
            let Some(revision) =
                sakka_git::commit_to_codename(&project, &codename, &[&relative], &message)?
            else {
                return Ok(None);
            };
            let revision = revision.to_string();
            if before.as_ref() == Some(&revision)
                || sakka_git::codename_head_oid(&project, &codename).as_ref() != Some(&revision)
            {
                return Ok(None);
            }
            let history = sakka_git::codename_file_history_since(
                &project,
                &codename,
                repo_relative,
                &revision,
                1,
            )?;
            let changes_post = history
                .first()
                .is_some_and(|entry| entry.full_id == revision);
            Ok(changes_post.then_some(revision))
        };
        match verify() {
            Ok(revision) => revision,
            Err(error) => {
                tracing::warn!(
                    %error, %codename, %relative,
                    "saved post mirror commit or verification failed"
                );
                None
            }
        }
    })
    .await
}
