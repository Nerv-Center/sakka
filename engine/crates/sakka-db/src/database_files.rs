//! The SQLite files in a project folder. Only the account that owns them can
//! open them, because they hold password hashes, sessions and private posts.

use std::path::{Path, PathBuf};

/// File name of the content database.
pub(crate) const CONTENT: &str = "sakka.sqlite";
/// File name of the firewall database.
pub(crate) const FIREWALL: &str = "firewall.sqlite";

/// The path of database `name`, where an empty file is made if there is none.
/// SQLite would make one that every account can read. It gives the files it
/// adds beside a database the mode of that database.
#[cfg(feature = "sqlite")]
pub(crate) fn create(project_dir: &Path, name: &str) -> anyhow::Result<PathBuf> {
    use anyhow::Context;
    let path = project_dir.join(name);
    sakka_content::private_file::create(&path)
        .with_context(|| format!("Failed to create {}", path.display()))?;
    Ok(path)
}

/// Whether opening the content database would make its file. Never on
/// PostgreSQL.
pub fn content_is_missing(project_dir: &Path) -> bool {
    #[cfg(feature = "sqlite")]
    {
        matches!(project_dir.join(CONTENT).try_exists(), Ok(false))
    }
    #[cfg(feature = "postgres")]
    {
        let _ = project_dir;
        false
    }
}

/// Every file SQLite may keep for the project, whether or not it exists. A site
/// that moved to PostgreSQL can still have them.
pub fn paths(project_dir: &Path) -> Vec<PathBuf> {
    [CONTENT, FIREWALL]
        .into_iter()
        .flat_map(|name| {
            let database = project_dir.join(name);
            // SQLite keeps the others beside the file a link names.
            let database = sakka_content::private_file::follow_links(&database).unwrap_or(database);
            ["", "-wal", "-shm", "-journal"].map(|end| {
                let mut file = database.clone().into_os_string();
                file.push(end);
                PathBuf::from(file)
            })
        })
        .collect()
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::fs;

    /// Name and mode of every file in `folder`, by name.
    #[cfg(feature = "sqlite")]
    fn modes(folder: &std::path::Path) -> Vec<(String, u32)> {
        use std::os::unix::fs::PermissionsExt;
        let mut modes: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let mode = entry.metadata().unwrap().permissions().mode() & 0o777;
                (entry.file_name().into_string().unwrap(), mode)
            })
            .collect();
        modes.sort();
        modes
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn new_databases_are_readable_only_by_their_owner() {
        let project = tempfile::tempdir().unwrap();
        let content = crate::init(project.path()).await.unwrap();
        let firewall = crate::firewall::init(project.path()).await.unwrap();

        let expected = [
            "firewall.sqlite",
            "firewall.sqlite-shm",
            "firewall.sqlite-wal",
            "sakka.sqlite",
            "sakka.sqlite-shm",
            "sakka.sqlite-wal",
        ]
        .map(|name| (name.to_owned(), 0o600));
        assert_eq!(modes(project.path()), expected);
        content.close().await;
        firewall.close().await;
    }

    #[test]
    fn the_paths_of_a_linked_database_are_beside_the_file_it_names() {
        let (project, disk) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let disk = disk.path().canonicalize().unwrap();
        fs::write(disk.join("posts"), "").unwrap();
        std::os::unix::fs::symlink(disk.join("posts"), project.path().join(super::CONTENT))
            .unwrap();
        let paths = super::paths(project.path());
        for name in ["posts", "posts-wal", "posts-shm", "posts-journal"] {
            assert!(paths.contains(&disk.join(name)), "{name}: {paths:?}");
        }
        assert!(paths.contains(&project.path().join("firewall.sqlite-wal")));
    }

    /// The server closes every path it gets here. Run as root, it must not get
    /// one that the account of the site chose.
    #[test]
    fn root_looks_for_no_files_beside_what_a_link_of_another_account_names() {
        use std::os::unix::fs::{MetadataExt, lchown, symlink};
        let (project, system) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        if fs::metadata(project.path()).unwrap().uid() != 0 {
            return;
        }
        fs::write(system.path().join("passwd"), "").unwrap();
        let link = project.path().join(super::CONTENT);
        symlink(system.path().join("passwd"), &link).unwrap();
        lchown(&link, Some(65534), Some(65534)).unwrap();

        let paths = super::paths(project.path());

        assert!(paths.contains(&link), "{paths:?}");
        assert!(
            paths.iter().all(|path| path.starts_with(project.path())),
            "{paths:?}"
        );
    }

    /// A database that another account made can be closed to the server.
    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn a_database_that_cannot_be_opened_is_named() {
        let project = tempfile::tempdir().unwrap();
        for name in [super::CONTENT, super::FIREWALL] {
            fs::create_dir(project.path().join(name)).unwrap();
        }
        let content = crate::init(project.path()).await.unwrap_err();
        let firewall = crate::firewall::init(project.path()).await.unwrap_err();
        for (error, name) in [(content, super::CONTENT), (firewall, super::FIREWALL)] {
            assert!(format!("{error:#}").contains(name), "{error:#}");
        }
    }
}
