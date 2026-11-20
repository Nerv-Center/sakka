//! Run blocking file work on tokio's blocking pool from async code.

use std::path::Path;

/// Run `work` on the blocking pool and return its result. A panic in `work`
/// resumes in the caller, as it would have inline.
pub(crate) async fn run<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(work).await {
        Ok(value) => value,
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

/// Run `read` against the project's themes directory on the blocking pool.
pub(crate) async fn themes<T: Send + 'static>(
    project_dir: &Path,
    read: impl FnOnce(&Path) -> T + Send + 'static,
) -> T {
    let themes_dir = project_dir.join("themes");
    run(move || read(&themes_dir)).await
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    #[should_panic(expected = "blocking work failed")]
    async fn a_panic_resumes_in_the_caller() {
        super::run(|| panic!("blocking work failed")).await;
    }

    #[tokio::test]
    async fn themes_reads_the_project_themes_directory() {
        let project = std::path::Path::new("/srv/site");
        let dir = super::themes(project, |themes| themes.to_path_buf()).await;
        assert_eq!(dir, project.join("themes"));
    }
}
