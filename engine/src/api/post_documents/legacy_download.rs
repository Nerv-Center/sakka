//! Protected exact-byte download of a legacy Typst source.
//! Address policy is held through the bounded filesystem read; no source is parsed.
use super::*;
use axum::{body::Body, http::header};
use sakka_db::post_documents::{DocumentError, PostLocation, SourceSelection};
use std::{
    fs::{File, OpenOptions},
    io::Read,
    path::Path as FilePath,
};

const MAX_SOURCE_BYTES: usize = 8 * 1024 * 1024;

pub(crate) async fn download_source(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<Response, AuthoringError> {
    let location = PostLocation {
        space,
        category,
        slug,
    };
    validate_file_address(&location)?;
    let selected = store::select_source(&state.pool, &reader(&user), &location).await?;
    let bytes = match selected {
        SourceSelection::Saved(bytes) => bytes,
        SourceSelection::Legacy(guard) => {
            let root = state.project_dir.clone();
            // This task retains the DB guard even if the HTTP request is
            // cancelled while the blocking filesystem worker is still active.
            tokio::spawn(async move {
                let bytes =
                    tokio::task::spawn_blocking(move || read_legacy_bytes(&root, &location))
                        .await
                        .map_err(|_| {
                            DocumentError::Storage(anyhow::anyhow!("Source read task failed"))
                        })??;
                guard.finish().await?;
                Ok::<Vec<u8>, DocumentError>(bytes)
            })
            .await
            .map_err(|_| DocumentError::Storage(anyhow::anyhow!("Source read task failed")))??
        }
    };
    let mut response = Response::new(Body::from(bytes));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"source.typ\""),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}

pub(super) fn read_legacy_bytes(
    project: &FilePath,
    location: &PostLocation,
) -> Result<Vec<u8>, DocumentError> {
    validate_file_address(location)?;
    // These names were validated before any filesystem access.
    let components = [
        std::ffi::OsString::from("content"),
        std::ffi::OsString::from(&location.space),
        std::ffi::OsString::from(&location.category),
    ];
    let root = project.to_path_buf();
    let mut directories = pin_ancestors(&root)?;
    let mut path = root;
    for name in &components {
        exact_child(&path, name)?;
        let parent = directories.last().expect("project directory pinned");
        let child = open_child_directory(parent, &path, name)?;
        directories.push(child);
        path.push(name);
    }
    let filename = std::ffi::OsString::from(format!("{}.typ", location.slug));
    exact_child(&path, &filename)?;
    let mut file = open_child_file(
        directories.last().expect("source parent pinned"),
        &path,
        &filename,
    )?;
    let before = file.metadata().map_err(io_error)?;
    if !before.is_file() {
        return Err(unsafe_path());
    }
    if before.len() > MAX_SOURCE_BYTES as u64 {
        return Err(DocumentError::Limit);
    }
    #[cfg(test)]
    tests::pause_source_read(project)?;
    let mut bytes = Vec::with_capacity(before.len() as usize);
    (&mut file)
        .take(MAX_SOURCE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err(DocumentError::Limit);
    }
    let after = file.metadata().map_err(io_error)?;
    if before.len() != bytes.len() as u64
        || before.len() != after.len()
        || before.modified().map_err(io_error)? != after.modified().map_err(io_error)?
    {
        return Err(DocumentError::Conflict);
    }
    Ok(bytes)
}

fn validate_file_address(location: &PostLocation) -> Result<(), DocumentError> {
    // Validate each URL component before appending .typ. This rejects Windows
    // device names, alternate data streams and trailing-dot/space aliases.
    sakka_content::navigation::routes::output_file(&format!(
        "/{}/{}/{}/",
        location.space, location.category, location.slug
    ))
    .map_err(|_| unsafe_path())?;
    Ok(())
}

fn unsafe_path() -> DocumentError {
    DocumentError::Invalid("Unsafe source path".into())
}

fn io_error(error: std::io::Error) -> DocumentError {
    if error.kind() == std::io::ErrorKind::NotFound {
        DocumentError::Missing
    } else {
        DocumentError::Storage(error.into())
    }
}

#[cfg(target_os = "linux")]
fn pin_ancestors(path: &FilePath) -> Result<Vec<File>, DocumentError> {
    use std::path::Component;
    if !path.is_absolute() {
        return Err(unsafe_path());
    }
    let mut pins = vec![open_directory(FilePath::new("/"))?];
    for component in path.components().skip(1) {
        let Component::Normal(name) = component else {
            return Err(unsafe_path());
        };
        let parent = pins.last().expect("filesystem root pinned");
        pins.push(open_child_directory(parent, FilePath::new(""), name)?);
    }
    Ok(pins)
}

#[cfg(not(target_os = "linux"))]
fn pin_ancestors(path: &FilePath) -> Result<Vec<File>, DocumentError> {
    if !path.is_absolute() {
        return Err(unsafe_path());
    }
    let mut pins = Vec::new();
    for ancestor in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        pins.push(open_directory(ancestor)?);
    }
    Ok(pins)
}

#[cfg(windows)]
fn exact_child(parent: &FilePath, name: &std::ffi::OsStr) -> Result<(), DocumentError> {
    let mut exact = false;
    for entry in std::fs::read_dir(parent).map_err(io_error)? {
        if entry.map_err(io_error)?.file_name().as_os_str() == name {
            exact = true;
            break;
        }
    }
    if exact {
        Ok(())
    } else {
        Err(DocumentError::Missing)
    }
}

#[cfg(not(windows))]
fn exact_child(_parent: &FilePath, _name: &std::ffi::OsStr) -> Result<(), DocumentError> {
    Ok(())
}

#[cfg(target_os = "linux")]
fn open_directory(path: &FilePath) -> Result<File, DocumentError> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(io_error)?;
    if !file.metadata().map_err(io_error)?.is_dir() {
        return Err(unsafe_path());
    }
    Ok(file)
}

#[cfg(target_os = "linux")]
fn open_child_directory(
    parent: &File,
    _path: &FilePath,
    name: &std::ffi::OsStr,
) -> Result<File, DocumentError> {
    openat(parent, name, libc::O_DIRECTORY)
}

#[cfg(target_os = "linux")]
fn open_child_file(
    parent: &File,
    _path: &FilePath,
    name: &std::ffi::OsStr,
) -> Result<File, DocumentError> {
    openat(parent, name, libc::O_NONBLOCK)
}

#[cfg(target_os = "linux")]
#[allow(
    unsafe_code,
    reason = "opens a name relative to a directory with openat(2) and takes ownership of the descriptor"
)]
fn openat(parent: &File, name: &std::ffi::OsStr, kind: i32) -> Result<File, DocumentError> {
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::CString::new(name.as_bytes()).map_err(|_| unsafe_path())?;
    // SAFETY: parent is an open descriptor borrowed for the call and name is a
    // NUL-terminated CString that outlives it.
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | kind,
        )
    };
    if fd < 0 {
        return Err(io_error(std::io::Error::last_os_error()));
    }
    // SAFETY: openat succeeded, so fd is a new open descriptor that nothing else
    // owns; the File closes it exactly once.
    let file = unsafe { File::from_raw_fd(fd) };
    if kind == libc::O_DIRECTORY && !file.metadata().map_err(io_error)?.is_dir() {
        return Err(unsafe_path());
    }
    Ok(file)
}

#[cfg(windows)]
fn open_directory(path: &FilePath) -> Result<File, DocumentError> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::*;
    let file = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(io_error)?;
    let metadata = file.metadata().map_err(io_error)?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(unsafe_path());
    }
    Ok(file)
}

#[cfg(windows)]
fn open_child_directory(
    _parent: &File,
    path: &FilePath,
    name: &std::ffi::OsStr,
) -> Result<File, DocumentError> {
    open_directory(&path.join(name))
}

#[cfg(windows)]
fn open_child_file(
    _parent: &File,
    path: &FilePath,
    name: &std::ffi::OsStr,
) -> Result<File, DocumentError> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::*;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path.join(name))
        .map_err(io_error)?;
    if file.metadata().map_err(io_error)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(unsafe_path());
    }
    Ok(file)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn open_directory(_path: &FilePath) -> Result<File, DocumentError> {
    Err(unsafe_path())
}
#[cfg(not(any(windows, target_os = "linux")))]
fn open_child_directory(
    _parent: &File,
    _path: &FilePath,
    _name: &std::ffi::OsStr,
) -> Result<File, DocumentError> {
    Err(unsafe_path())
}
#[cfg(not(any(windows, target_os = "linux")))]
fn open_child_file(
    _parent: &File,
    _path: &FilePath,
    _name: &std::ffi::OsStr,
) -> Result<File, DocumentError> {
    Err(unsafe_path())
}

#[cfg(test)]
#[path = "legacy_download_tests.rs"]
mod tests;
#[cfg(test)]
pub(super) use tests::hold_source_read;
