//! Bounded, parent-owned loading of top-level virtual helper modules.
//! Unreadable, escaping or oversized inputs fail instead of being truncated.

use crate::compiler_process::{
    CompileError, MAX_DOCUMENT_BYTES, MAX_MODULES, MAX_SOURCE_BYTES, protocol::valid_module_name,
};
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::Path;

fn invalid(error: impl std::fmt::Display) -> CompileError {
    CompileError::InvalidInput(format!("Cannot load compiler helpers: {error}"))
}

pub(crate) fn load_modules(
    project: &Path,
    body_bytes: usize,
) -> Result<Vec<(String, String)>, CompileError> {
    if body_bytes > MAX_DOCUMENT_BYTES {
        return Err(CompileError::InputLimit);
    }
    let root = project.canonicalize().map_err(invalid)?;
    #[cfg(windows)]
    let _pins = root
        .ancestors()
        .map(open_directory)
        .collect::<Result<Vec<_>, _>>()
        .map_err(invalid)?;
    let path = root.join("lib");
    let directory = match open_directory(&path) {
        Ok(directory) => directory,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(invalid(error)),
    };
    reject_link(&path)?;
    if !directory.metadata().map_err(invalid)?.is_dir() {
        return Err(invalid("lib is not a directory"));
    }
    let mut modules = Vec::new();
    let mut names = HashSet::new();
    let mut total = body_bytes;
    for entry in std::fs::read_dir(&path).map_err(invalid)? {
        let entry = entry.map_err(invalid)?;
        if entry
            .path()
            .extension()
            .is_none_or(|extension| extension != "typ")
        {
            continue;
        }
        if modules.len() == MAX_MODULES {
            return Err(CompileError::InputLimit);
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| invalid("non-UTF-8 module name"))?;
        if !valid_module_name(&name) || !names.insert(name.to_lowercase()) {
            return Err(invalid("reserved or duplicate module name"));
        }
        let mut file = open_module(&directory, &path, &name).map_err(invalid)?;
        let before = file.metadata().map_err(invalid)?;
        if !before.is_file() {
            return Err(invalid("helper is not a regular file"));
        }
        let remaining = MAX_SOURCE_BYTES - total;
        if before.len() > remaining as u64 {
            return Err(CompileError::InputLimit);
        }
        let mut bytes = Vec::with_capacity(before.len() as usize);
        (&mut file)
            .take(remaining as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(invalid)?;
        if bytes.len() > remaining {
            return Err(CompileError::InputLimit);
        }
        let after = file.metadata().map_err(invalid)?;
        if bytes.len() as u64 != before.len()
            || before.len() != after.len()
            || before.modified().map_err(invalid)? != after.modified().map_err(invalid)?
        {
            return Err(invalid("helper changed while being read"));
        }
        total += bytes.len();
        modules.push((name, String::from_utf8(bytes).map_err(invalid)?));
    }
    // Directory enumeration is path-based, while file reads are anchored to a
    // pinned directory. Reject a changed directory instead of using a mixed set.
    if path.canonicalize().map_err(invalid)? != path {
        return Err(invalid("library path changed"));
    }
    verify_directory(&directory, &path)?;
    modules.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(modules)
}

fn reject_link(path: &Path) -> Result<(), CompileError> {
    let metadata = std::fs::symlink_metadata(path).map_err(invalid)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(invalid("reparse points are not compiler helpers"));
        }
    }
    if metadata.file_type().is_symlink() {
        return Err(invalid("symlinks are not compiler helpers"));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn open_directory(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
}

#[cfg(target_os = "linux")]
#[allow(
    unsafe_code,
    reason = "opens a module relative to a directory with openat(2) and takes ownership of the descriptor"
)]
fn open_module(directory: &File, _path: &Path, name: &str) -> std::io::Result<File> {
    use std::os::fd::{AsRawFd, FromRawFd};
    let name = std::ffi::CString::new(name)?;
    // A single validated filename, relative to an already-open directory.
    // SAFETY: directory is an open descriptor borrowed for the call and name is
    // a NUL-terminated CString that outlives it.
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: openat succeeded, so fd is a new open descriptor that nothing else
    // owns; the File closes it exactly once.
    Ok(unsafe { File::from_raw_fd(fd) })
}

#[cfg(target_os = "linux")]
fn verify_directory(directory: &File, path: &Path) -> Result<(), CompileError> {
    use std::os::unix::fs::MetadataExt;
    let original = directory.metadata().map_err(invalid)?;
    let current = std::fs::metadata(path).map_err(invalid)?;
    if original.dev() != current.dev() || original.ino() != current.ino() {
        return Err(invalid("library directory changed"));
    }
    Ok(())
}

#[cfg(windows)]
fn open_directory(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::*;
    OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

#[cfg(windows)]
fn open_module(_directory: &File, path: &Path, name: &str) -> std::io::Result<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::*;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path.join(name))?;
    if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(std::io::Error::other(
            "reparse points are not compiler helpers",
        ));
    }
    Ok(file)
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "reads the directory's final path with GetFinalPathNameByHandleW"
)]
fn verify_directory(directory: &File, path: &Path) -> Result<(), CompileError> {
    use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::*;
    let mut buffer = vec![0; 32768];
    // SAFETY: directory keeps the handle open for the call, and the buffer is
    // valid for the buffer.len() UTF-16 units passed.
    let length = unsafe {
        GetFinalPathNameByHandleW(
            directory.as_raw_handle(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            FILE_NAME_NORMALIZED,
        )
    } as usize;
    if length == 0
        || length >= buffer.len()
        || std::ffi::OsString::from_wide(&buffer[..length]) != path.as_os_str()
    {
        return Err(invalid("library directory changed"));
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn open_directory(_path: &Path) -> std::io::Result<File> {
    Err(std::io::Error::other("Compiler isolation is unsupported"))
}
#[cfg(not(any(windows, target_os = "linux")))]
fn open_module(_directory: &File, _path: &Path, _name: &str) -> std::io::Result<File> {
    Err(std::io::Error::other("Compiler isolation is unsupported"))
}
#[cfg(not(any(windows, target_os = "linux")))]
fn verify_directory(_directory: &File, _path: &Path) -> Result<(), CompileError> {
    Err(invalid("Compiler isolation is unsupported"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers_are_complete_sorted_and_never_silently_truncated() {
        let project = tempfile::tempdir().unwrap();
        let lib = project.path().join("lib");
        std::fs::create_dir(&lib).unwrap();
        std::fs::write(lib.join("z.typ"), "= 桜").unwrap();
        std::fs::write(lib.join("a.typ"), "= A").unwrap();
        assert_eq!(
            load_modules(project.path(), 0).unwrap(),
            [
                ("a.typ".into(), "= A".into()),
                ("z.typ".into(), "= 桜".into())
            ]
        );
        let huge = std::fs::File::create(lib.join("huge.typ")).unwrap();
        huge.set_len(MAX_SOURCE_BYTES as u64 + 1).unwrap();
        assert!(load_modules(project.path(), 0).is_err());
    }

    #[test]
    fn reserved_helpers_fail_and_missing_library_is_empty() {
        let project = tempfile::tempdir().unwrap();
        assert!(load_modules(project.path(), 0).unwrap().is_empty());
        std::fs::create_dir(project.path().join("lib")).unwrap();
        std::fs::write(project.path().join("lib/sakka.typ"), "bad override").unwrap();
        assert!(load_modules(project.path(), 0).is_err());
    }

    #[test]
    fn helpers_enforce_count_utf8_and_the_combined_source_budget() {
        let project = tempfile::tempdir().unwrap();
        let lib = project.path().join("lib");
        std::fs::create_dir(&lib).unwrap();
        for index in 0..MAX_MODULES {
            std::fs::write(lib.join(format!("m{index}.typ")), "").unwrap();
        }
        assert_eq!(load_modules(project.path(), 0).unwrap().len(), MAX_MODULES);
        let extra = lib.join("extra.typ");
        std::fs::write(&extra, "").unwrap();
        assert!(matches!(
            load_modules(project.path(), 0),
            Err(CompileError::InputLimit)
        ));
        std::fs::remove_file(&extra).unwrap();
        std::fs::write(lib.join("m0.typ"), [0xff]).unwrap();
        assert!(matches!(
            load_modules(project.path(), 0),
            Err(CompileError::InvalidInput(_))
        ));
        std::fs::write(
            lib.join("m0.typ"),
            "x".repeat(MAX_SOURCE_BYTES - MAX_DOCUMENT_BYTES + 1),
        )
        .unwrap();
        assert!(load_modules(project.path(), 0).is_ok());
        assert!(matches!(
            load_modules(project.path(), MAX_DOCUMENT_BYTES),
            Err(CompileError::InputLimit)
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn helpers_reject_case_collisions_and_symlinked_files_or_directories() {
        use std::os::unix::fs::symlink;
        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let lib = project.path().join("lib");
        std::fs::create_dir(&lib).unwrap();
        std::fs::write(lib.join("One.typ"), "one").unwrap();
        std::fs::write(lib.join("one.typ"), "two").unwrap();
        assert!(load_modules(project.path(), 0).is_err());
        std::fs::remove_file(lib.join("one.typ")).unwrap();
        let secret = outside.path().join("secret.typ");
        std::fs::write(&secret, "private").unwrap();
        symlink(&secret, lib.join("linked.typ")).unwrap();
        assert!(load_modules(project.path(), 0).is_err());
        std::fs::remove_file(lib.join("linked.typ")).unwrap();
        std::fs::remove_file(lib.join("One.typ")).unwrap();
        std::fs::remove_dir(&lib).unwrap();
        symlink(outside.path(), &lib).unwrap();
        assert!(load_modules(project.path(), 0).is_err());
    }
}
