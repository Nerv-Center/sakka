//! Metadata-only exclusion of managed source locations and physical aliases.
//! Opening an identity never loads its source body.
use sakka_db as db;
use std::{
    collections::BTreeSet,
    fs::File,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(crate) struct ManagedPostPaths {
    logical: BTreeSet<PathBuf>,
    canonical: BTreeSet<PathBuf>,
    identities: BTreeSet<(u64, u64)>,
    unavailable_identity: bool,
}
fn path_key(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(path.to_string_lossy().replace('/', "\\").to_lowercase())
    }
    #[cfg(not(windows))]
    {
        path.to_owned()
    }
}
fn file_identity(file: &File) -> Option<(u64, u64)> {
    #[cfg(windows)]
    {
        let info = winapi_util::file::information(file).ok()?;
        Some((info.volume_serial_number(), info.file_index()))
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = file.metadata().ok()?;
        Some((meta.dev(), meta.ino()))
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = file;
        None
    }
}
impl ManagedPostPaths {
    pub(crate) fn new(project: &Path, locations: &[db::post_documents::PostLocation]) -> Self {
        let mut paths = Self::default();
        for location in locations {
            let path = project
                .join("content")
                .join(&location.space)
                .join(&location.category)
                .join(format!("{}.typ", location.slug));
            paths.logical.insert(path_key(&path));
            if let Ok(canonical) = path.canonicalize() {
                paths.canonical.insert(path_key(&canonical));
            }
            match File::open(&path) {
                Ok(file) => {
                    if let Some(identity) = file_identity(&file) {
                        paths.identities.insert(identity);
                    } else {
                        paths.unavailable_identity = true;
                        tracing::warn!(path=%path.display(),"Managed source identity unavailable; legacy schedule writes skipped");
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    paths.unavailable_identity = true;
                    tracing::warn!(path=%path.display(),%error,"Managed source identity unavailable; legacy schedule writes skipped");
                }
            }
        }
        paths
    }
    pub(crate) fn contains_path(&self, path: &Path) -> bool {
        self.unavailable_identity
            || self.logical.contains(&path_key(path))
            || path
                .canonicalize()
                .ok()
                .is_some_and(|path| self.canonical.contains(&path_key(&path)))
    }
    pub(crate) fn contains_file(&self, file: &File) -> bool {
        if self.logical.is_empty() {
            return false;
        }
        match file_identity(file) {
            Some(identity) => self.identities.contains(&identity),
            None => {
                tracing::warn!("Source identity unavailable; legacy source write skipped");
                true
            }
        }
    }
}
