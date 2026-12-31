//! Immutable public output generations. Builders publish once; readers lease one generation.
//! Does not version URLs across separate requests or promise power-loss durability.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[cfg(any(feature = "serve", test))]
use anyhow::bail;
use anyhow::{Context, Result, ensure};
use fs2::FileExt;
use serde::{Deserialize, Serialize};

const DIRECTORY: &str = ".sakka-public";
const MANIFEST_LIMIT: u64 = 4096;
const FORMAT: &[u8] = b"sakka-public-v1\n";
pub(crate) const PUBLISHED_THEMES_MANIFEST: &str = "published-themes.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u8,
    current: String,
    previous: Option<String>,
}

struct Store {
    root: PathBuf,
}

fn generation_id() -> String {
    rand::random::<[u8; 16]>()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn ordinary_path(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        !meta.file_type().is_symlink(),
        "Generated output cannot be a symbolic link: {}",
        path.display()
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Generated output cannot be a reparse point: {}",
            path.display()
        );
    }
    Ok(())
}

fn directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    ordinary_path(path)?;
    ensure!(
        path.is_dir(),
        "Expected output directory: {}",
        path.display()
    );
    Ok(())
}

fn lock_file(path: &Path) -> Result<File> {
    match fs::symlink_metadata(path) {
        Ok(_) => ordinary_path(path)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    Ok(OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?)
}

impl Store {
    #[cfg(any(feature = "serve", test))]
    fn existing(output: &Path) -> Result<Self> {
        let root = output.join(DIRECTORY);
        ordinary_path(&root)?;
        let store = Self { root };
        store.check_marker()?;
        for name in ["generations", "staging", "leases", "trash"] {
            ordinary_path(&store.root.join(name))?;
        }
        Ok(store)
    }

    fn check_marker(&self) -> Result<()> {
        let marker = self.root.join("format");
        ordinary_path(&marker)?;
        let mut bytes = Vec::new();
        File::open(marker)?.take(32).read_to_end(&mut bytes)?;
        ensure!(bytes == FORMAT, "Unrecognized public output store");
        Ok(())
    }

    fn initialize(&self) -> Result<()> {
        let marker = self.root.join("format");
        if fs::symlink_metadata(&marker).is_ok() {
            return self.check_marker();
        }
        // Only the known initialization files may precede the format marker.
        // A interrupted temporary write must be a prefix of our exact format.
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            ensure!(
                entry.file_name() == "writer.lock" || entry.file_name() == "format.tmp",
                "Output metadata directory already contains unrecognized files"
            );
        }
        let temporary = self.root.join("format.tmp");
        match fs::symlink_metadata(&temporary) {
            Ok(_) => {
                ordinary_path(&temporary)?;
                ensure!(
                    fs::symlink_metadata(&temporary)?.is_file(),
                    "Invalid output initialization file"
                );
                let mut bytes = Vec::new();
                File::open(&temporary)?.take(32).read_to_end(&mut bytes)?;
                ensure!(
                    FORMAT.starts_with(&bytes),
                    "Unrecognized output initialization file"
                );
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temporary)?;
        file.write_all(FORMAT)?;
        file.sync_all()?;
        drop(file);
        fs::rename(temporary, marker)?;
        self.check_marker()
    }

    // Writer and publication locks exclude publication and new reader leases.
    fn clean_metadata(&self) -> Result<()> {
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if name
                .strip_prefix("current-")
                .and_then(|n| n.strip_suffix(".tmp"))
                .is_some_and(valid_id)
            {
                ordinary_path(&entry.path())?;
                ensure!(
                    entry.file_type()?.is_file(),
                    "Invalid temporary manifest file"
                );
                fs::remove_file(entry.path())?;
            }
        }
        for entry in fs::read_dir(self.root.join("leases"))? {
            let entry = entry?;
            let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !valid_id(&id) {
                continue;
            }
            match fs::symlink_metadata(self.generation(&id)) {
                Ok(_) => continue,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
            let lease = self.lease(&id)?;
            match FileExt::try_lock_exclusive(&lease) {
                Ok(()) => {
                    drop(lease);
                    fs::remove_file(entry.path())?;
                }
                Err(e) if e.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    fn manifest(&self) -> Result<Option<Manifest>> {
        let path = self.root.join("current.json");
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        ordinary_path(&path)?;
        let mut bytes = Vec::new();
        file.take(MANIFEST_LIMIT + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= MANIFEST_LIMIT as usize,
            "Public output manifest is too large"
        );
        let manifest: Manifest =
            serde_json::from_slice(&bytes).context("Invalid public output manifest")?;
        ensure!(
            manifest.version == 1
                && valid_id(&manifest.current)
                && manifest.previous.as_deref().is_none_or(valid_id),
            "Invalid public generation identifier"
        );
        Ok(Some(manifest))
    }

    fn write_manifest(&self, manifest: &Manifest) -> Result<()> {
        let path = self.root.join(format!("current-{}.tmp", generation_id()));
        let result = (|| {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?;
            file.write_all(&serde_json::to_vec(manifest)?)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&path, self.root.join("current.json"))?;
            Ok(())
        })();
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        result
    }

    fn lease(&self, id: &str) -> Result<File> {
        ensure!(valid_id(id), "Invalid public generation identifier");
        lock_file(&self.root.join("leases").join(id))
    }

    fn generation(&self, id: &str) -> PathBuf {
        self.root.join("generations").join(id)
    }

    // Caller holds writer and publication locks. Rename only: large deletions
    // happen after releasing the publication lock, so readers can keep opening.
    fn retire(&self, manifest: Option<&Manifest>) -> Result<()> {
        for entry in fs::read_dir(self.root.join("generations"))? {
            let entry = entry?;
            let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !valid_id(&id)
                || manifest.is_some_and(|m| id == m.current || m.previous.as_deref() == Some(&id))
            {
                continue;
            }
            ordinary_path(&entry.path())?;
            let lease = self.lease(&id)?;
            match FileExt::try_lock_exclusive(&lease) {
                Ok(()) => {
                    fs::rename(entry.path(), self.root.join("trash").join(&id))?;
                    drop(lease);
                    fs::remove_file(self.root.join("leases").join(&id))?;
                }
                Err(e) if e.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    fn clean_owned(&self, subdir: &str) -> Result<()> {
        let parent = self.root.join(subdir);
        ordinary_path(&parent)?;
        for entry in fs::read_dir(&parent)? {
            let entry = entry?;
            if !entry.file_name().to_str().is_some_and(valid_id) {
                continue;
            }
            ordinary_path(&entry.path())?;
            ensure!(
                entry.file_type()?.is_dir(),
                "Invalid generated output directory"
            );
            // Exact child of an owned store, strict generated name, no links.
            fs::remove_dir_all(entry.path())?;
        }
        Ok(())
    }

    fn import_legacy(&self, output: &Path) -> Result<()> {
        if self.manifest()?.is_some() {
            return Ok(());
        }
        let entries = fs::read_dir(output)?.collect::<std::io::Result<Vec<_>>>()?;
        if !entries.iter().any(|e| e.file_name() != DIRECTORY) {
            return Ok(());
        }
        let id = generation_id();
        let stage = self.root.join("staging").join(&id);
        fs::create_dir(&stage)?;
        for entry in entries {
            if entry.file_name() == DIRECTORY {
                continue;
            }
            copy_legacy(&entry.path(), &stage.join(entry.file_name()))?;
        }
        let copy = self.generation(&id);
        fs::rename(stage, &copy)?;
        let stored = self.write_manifest(&Manifest {
            version: 1,
            current: id,
            previous: None,
        });
        if stored.is_err() {
            // Nothing refers to it, and the next build would make another one.
            let _ = fs::remove_dir_all(copy);
        }
        stored
    }
}

fn has_single_link(path: &Path, metadata: &fs::Metadata) -> Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = path;
        Ok(metadata.nlink() == 1)
    }
    #[cfg(windows)]
    {
        let _ = metadata;
        Ok(winapi_util::file::information(&File::open(path)?)?.number_of_links() == 1)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (path, metadata);
        bail!("This platform cannot validate generated file ownership")
    }
}

fn validate_tree(path: &Path) -> Result<()> {
    ordinary_path(path)?;
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        for entry in fs::read_dir(path)? {
            validate_tree(&entry?.path())?;
        }
    } else {
        ensure!(
            meta.is_file(),
            "Unsupported generated output entry: {}",
            path.display()
        );
        ensure!(
            has_single_link(path, &meta)?,
            "Generated output cannot share a hard link: {}",
            path.display()
        );
    }
    Ok(())
}

fn copy_legacy(source: &Path, target: &Path) -> Result<()> {
    ordinary_path(source)?;
    let meta = fs::metadata(source)?;
    if meta.is_dir() {
        fs::create_dir(target)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_legacy(&entry.path(), &target.join(entry.file_name()))?;
        }
    } else {
        ensure!(meta.is_file(), "Unsupported legacy output entry");
        fs::copy(source, target)?;
    }
    Ok(())
}

/// Reads the exact output store without borrowing its generation, so the read
/// can run in spawn_blocking, including after a worker consumes the generation.
/// The caller retains that generation's writer throughout recovery decisions.
#[cfg(feature = "serve")]
#[derive(Clone)]
pub(crate) struct ActivationProbe {
    root: PathBuf,
}
#[cfg(feature = "serve")]
impl ActivationProbe {
    pub(crate) fn active_id(&self) -> Result<Option<String>> {
        Ok(Store {
            root: self.root.clone(),
        }
        .manifest()?
        .map(|manifest| manifest.current))
    }
}

/// An unpublished build and its cross-process writer lock.
/// Dropping it never publishes. Abandoned stages are reclaimed by the next build.
pub struct BuildGeneration {
    store: Store,
    id: String,
    path: PathBuf,
    _writer: Arc<File>,
}

impl BuildGeneration {
    pub fn begin(output: &Path) -> Result<Self> {
        directory(output)?;
        let output = fs::canonicalize(output)?;
        let root = output.join(DIRECTORY);
        directory(&root)?;
        let writer = lock_file(&root.join("writer.lock"))?;
        FileExt::lock_exclusive(&writer)?;
        let store = Store { root };
        store.initialize()?;
        for name in ["generations", "staging", "leases", "trash"] {
            directory(&store.root.join(name))?;
        }
        // Before anything that can fail: a start that fails is repeated, and
        // each one can leave a partial copy here.
        store.clean_owned("staging")?;
        let publication = lock_file(&store.root.join("publication.lock"))?;
        FileExt::lock_exclusive(&publication)?;
        store.manifest()?; // Corruption is an error, never an excuse to replace the current site.
        store.import_legacy(&output)?;
        store.retire(store.manifest()?.as_ref())?;
        store.clean_metadata()?;
        drop(publication);
        store.clean_owned("trash")?;
        let id = generation_id();
        let path = store.root.join("staging").join(&id);
        fs::create_dir(&path)?;
        Ok(Self {
            store,
            id,
            path,
            _writer: Arc::new(writer),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    #[cfg(feature = "serve")]
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    /// Keep an exact store reader for activation checks.
    #[cfg(feature = "serve")]
    pub(crate) fn activation_probe(&self) -> ActivationProbe {
        ActivationProbe {
            root: self.store.root.clone(),
        }
    }

    /// Retain this exact file-lock owner while a consumed generation finishes.
    /// A publisher holds it through snapshot finalization before other builders read.
    #[cfg(feature = "serve")]
    pub(crate) fn keep_writer(&self) -> Arc<File> {
        Arc::clone(&self._writer)
    }

    /// Validate the complete tree before acquiring a database activation guard.
    pub(crate) fn prepare_publication(self) -> Result<PreparedGeneration> {
        validate_tree(&self.path)?;
        ensure!(
            self.path.join("index.html").is_file(),
            "Build produced no index.html"
        );
        Ok(PreparedGeneration(self))
    }
}

/// A validated candidate still holding its exclusive output writer.
pub(crate) struct PreparedGeneration(BuildGeneration);

impl PreparedGeneration {
    pub(crate) fn activate(self) -> Result<PublishedGeneration> {
        let Self(build) = self;
        let BuildGeneration {
            store,
            id,
            path: staging,
            _writer,
        } = build;
        let publication = lock_file(&store.root.join("publication.lock"))?;
        FileExt::lock_exclusive(&publication)?;
        let previous = store.manifest()?.map(|m| m.current);
        let path = store.generation(&id);
        fs::rename(&staging, &path)?;
        let manifest = Manifest {
            version: 1,
            current: id,
            previous,
        };
        store.write_manifest(&manifest)?;
        // After the pointer switch, publication succeeded. Cleanup errors must
        // never turn that success into a false 'previous site retained' report.
        if let Err(error) = store.retire(Some(&manifest)) {
            eprintln!("Public generation cleanup deferred: {error:#}");
        }
        drop(publication);
        Ok(PublishedGeneration {
            store,
            path,
            _writer,
        })
    }
}

/// Activation succeeded; recursive cleanup must run after database locks release.
pub(crate) struct PublishedGeneration {
    store: Store,
    path: PathBuf,
    _writer: Arc<File>,
}

impl PublishedGeneration {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn cleanup(self) -> PathBuf {
        if let Err(error) = self.store.clean_owned("trash") {
            eprintln!("Public generation cleanup deferred: {error:#}");
        }
        self.path
    }
}

/// Keeps one generation alive across a streamed HTTP response.
#[cfg(any(feature = "serve", test))]
pub struct Snapshot {
    path: PathBuf,
    _lease: File,
}

#[cfg(any(feature = "serve", test))]
impl Snapshot {
    pub fn open(output: &Path) -> Result<Self> {
        let output = fs::canonicalize(output)?;
        let store = Store::existing(&output)?;
        let publication = lock_file(&store.root.join("publication.lock"))?;
        FileExt::lock_shared(&publication)?;
        let Some(manifest) = store.manifest()? else {
            bail!("No public generation has been published")
        };
        let path = store.generation(&manifest.current);
        ordinary_path(&path)?;
        ensure!(path.is_dir(), "Public generation is missing");
        let lease = store.lease(&manifest.current)?;
        FileExt::lock_shared(&lease)?;
        drop(publication);
        Ok(Self {
            path,
            _lease: lease,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(feature = "serve")]
pub async fn serve(output: PathBuf, request: axum::extract::Request) -> axum::response::Response {
    use axum::body::Body;
    use axum::response::IntoResponse;
    use tokio_stream::StreamExt;
    use tower::ServiceExt;
    use tower_http::services::{ServeDir, ServeFile};
    use tower_http::set_status::SetStatus;

    const THEMES_MANIFEST_LIMIT: u64 = 64 * 1024;

    let snapshot = match tokio::task::spawn_blocking(move || Snapshot::open(&output)).await {
        Ok(Ok(snapshot)) => snapshot,
        error => {
            tracing::error!(
                "Public generation unavailable: {}",
                match error {
                    Ok(Err(e)) => e.to_string(),
                    Err(e) => e.to_string(),
                    _ => unreachable!(),
                }
            );
            return (
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                "Site build unavailable",
            )
                .into_response();
        }
    };
    match requested_theme(request.uri().path()) {
        Ok(Some(theme)) => {
            let manifest = snapshot.path().join(PUBLISHED_THEMES_MANIFEST);
            let permitted = match tokio::fs::metadata(&manifest).await {
                Ok(metadata) if metadata.is_file() && metadata.len() <= THEMES_MANIFEST_LIMIT => {
                    tokio::fs::read(&manifest)
                        .await
                        .ok()
                        .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
                        .is_some_and(|themes| themes.iter().any(|name| name == &theme))
                }
                _ => false,
            };
            if !permitted {
                return axum::http::StatusCode::NOT_FOUND.into_response();
            }
        }
        Ok(None) => {}
        Err(()) => return axum::http::StatusCode::NOT_FOUND.into_response(),
    }
    let missing = SetStatus::new(
        ServeFile::new(snapshot.path().join("404.html")),
        axum::http::StatusCode::NOT_FOUND,
    );
    let served = ServeDir::new(snapshot.path())
        .precompressed_br()
        .precompressed_gzip()
        .fallback(missing.clone())
        .try_call(request)
        .await;
    let response = match served {
        Ok(response) => response,
        // No file has an address longer than the file system stores.
        Err(error) if error.kind() == std::io::ErrorKind::InvalidFilename => missing
            .oneshot(axum::extract::Request::new(Body::empty()))
            .await
            .expect("ServeFile has an infallible service error"),
        Err(error) => {
            tracing::error!("Published file unavailable: {error}");
            return axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    response.map(|body| {
        Body::from_stream(Body::new(body).into_data_stream().map(move |chunk| {
            let _keep_generation_alive = &snapshot;
            chunk
        }))
    })
}

/// Decode and normalize the URL before checking a namespaced theme path.
/// This catches encoded or dotted spellings that a static server may resolve
/// to the same file.
#[cfg(feature = "serve")]
fn requested_theme(path: &str) -> std::result::Result<Option<String>, ()> {
    let input = path.as_bytes();
    let mut decoded = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        if input[index] == b'%' {
            let high = input.get(index + 1).and_then(|b| (*b as char).to_digit(16));
            let low = input.get(index + 2).and_then(|b| (*b as char).to_digit(16));
            let (Some(high), Some(low)) = (high, low) else {
                return Err(());
            };
            decoded.push(((high << 4) | low) as u8);
            index += 3;
        } else {
            decoded.push(input[index]);
            index += 1;
        }
    }
    let decoded = String::from_utf8(decoded).map_err(|_| ())?;
    if decoded.contains('\0') {
        return Err(());
    }
    let mut parts = Vec::new();
    for part in decoded.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => return Err(()),
            _ => parts.push(part),
        }
    }
    if parts.len() >= 3
        && parts[0].eq_ignore_ascii_case("static")
        && parts[1].eq_ignore_ascii_case("themes")
    {
        Ok(Some(parts[2].to_owned()))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
