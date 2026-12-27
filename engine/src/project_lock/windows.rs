//! Creates private metadata and source staging objects with security at creation.
//! The original ACL and owner/group are supplied before any payload is written.
#![allow(
    unsafe_code,
    reason = "builds security descriptors and creates files with them through the Win32 security API"
)]

use anyhow::{Result, ensure};
#[cfg(feature = "serve")]
use std::fs::File;
use std::os::windows::ffi::OsStrExt;
#[cfg(feature = "serve")]
use std::os::windows::io::FromRawHandle;
use std::path::Path;
#[cfg(feature = "serve")]
use std::ptr::null;
use std::ptr::null_mut;
#[cfg(feature = "serve")]
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
#[cfg(feature = "serve")]
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, *},
    Storage::FileSystem::*,
};

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn succeeded(value: i32) -> Result<()> {
    if value == 0 {
        Err(std::io::Error::last_os_error().into())
    } else {
        Ok(())
    }
}

struct Descriptor(Vec<u32>);

impl Descriptor {
    /// Pointer for calls that only read the descriptor. Win32 declares
    /// `PSECURITY_DESCRIPTOR` mutable even where it does not write through it.
    fn pointer(&self) -> PSECURITY_DESCRIPTOR {
        self.0.as_ptr().cast_mut().cast()
    }

    /// Pointer for calls that write the descriptor into this buffer.
    fn pointer_mut(&mut self) -> PSECURITY_DESCRIPTOR {
        self.0.as_mut_ptr().cast()
    }

    fn read(path: &Path) -> Result<Self> {
        let path = wide(path);
        let mut length = 0;
        // SAFETY: size query: path is NUL terminated and outlives the call, a null
        // buffer with length 0 is allowed, and length is a live local.
        unsafe {
            GetFileSecurityW(path.as_ptr(), 7, null_mut(), 0, &raw mut length);
        }
        ensure!(
            length > 0 && length <= 1024 * 1024,
            "Invalid file security descriptor size"
        );
        let mut descriptor = Self(vec![0; (length as usize).div_ceil(4)]);
        // SAFETY: the u32 buffer holds at least `length` bytes at DWORD alignment
        // and nothing else borrows it; the call fails rather than overflowing if
        // the descriptor grew since the size query.
        unsafe {
            succeeded(GetFileSecurityW(
                path.as_ptr(),
                7,
                descriptor.pointer_mut(),
                length,
                &raw mut length,
            ))?;
        }
        Ok(descriptor)
    }

    fn copy(pointer: PSECURITY_DESCRIPTOR) -> Result<Self> {
        // SAFETY: both callers pass a valid self-relative descriptor that the
        // Win32 API has just allocated and not yet freed.
        let length = unsafe { GetSecurityDescriptorLength(pointer) } as usize;
        ensure!(
            length > 0 && length <= 1024 * 1024,
            "Invalid security descriptor size"
        );
        let mut descriptor = Self(vec![0; length.div_ceil(4)]);
        // SAFETY: the source descriptor is `length` bytes long, the new buffer
        // holds at least `length` bytes, and the two allocations are distinct.
        unsafe {
            std::ptr::copy_nonoverlapping(
                pointer.cast::<u8>(),
                descriptor.pointer_mut().cast(),
                length,
            );
        }
        Ok(descriptor)
    }

    /// OWNER RIGHTS follows the creating service account, including children.
    fn private() -> Result<Self> {
        Self::parse("D:P(A;OICI;FA;;;OW)")
    }

    fn parse(sddl: &str) -> Result<Self> {
        let sddl = wide(Path::new(sddl));
        let mut pointer = null_mut();
        // SAFETY: sddl is NUL terminated and outlives the call, pointer is a live
        // out-parameter, and the optional size output may be null.
        unsafe {
            succeeded(ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                1,
                &raw mut pointer,
                null_mut(),
            ))?;
        }
        let descriptor = Self::copy(pointer);
        // SAFETY: pointer was allocated by the successful conversion above, which
        // documents LocalFree as its release; it is freed once and not used after.
        unsafe {
            LocalFree(pointer);
        }
        descriptor
    }

    #[cfg(feature = "serve")]
    fn child(parent: &Path, directory: bool) -> Result<Self> {
        let parent = Self::read(parent)?;
        let mut token = null_mut();
        // SAFETY: the current-process pseudo handle needs no closing and token is
        // a live out-parameter.
        unsafe {
            succeeded(OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_QUERY,
                &raw mut token,
            ))?;
        }
        // OwnedHandle closes the token even when descriptor construction fails.
        // SAFETY: OpenProcessToken succeeded, so token is an open handle that
        // nothing else owns; OwnedHandle closes it exactly once.
        let token = unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(token) };
        use std::os::windows::io::AsRawHandle;
        let mapping = GENERIC_MAPPING {
            GenericRead: FILE_GENERIC_READ,
            GenericWrite: FILE_GENERIC_WRITE,
            GenericExecute: FILE_GENERIC_EXECUTE,
            GenericAll: FILE_ALL_ACCESS,
        };
        let mut pointer = null_mut();
        // SAFETY: parent holds a descriptor read from the file and is only read,
        // the token is open with TOKEN_QUERY, mapping and pointer are live locals,
        // and the creator descriptor and object type GUID may be null.
        unsafe {
            succeeded(CreatePrivateObjectSecurityEx(
                parent.pointer(),
                null_mut(),
                &raw mut pointer,
                null(),
                i32::from(directory),
                SEF_DACL_AUTO_INHERIT,
                token.as_raw_handle(),
                &raw const mapping,
            ))?;
        }
        let descriptor = Self::copy(pointer);
        // SAFETY: pointer was allocated by the successful CreatePrivateObjectSecurityEx
        // above; it is destroyed once and not used after.
        unsafe {
            DestroyPrivateObjectSecurity(&raw const pointer);
        }
        descriptor
    }

    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.pointer(),
            bInheritHandle: 0,
        }
    }

    /// Whether the owner is this account, or a group whose rights this process has.
    fn owned_by_this_account(&self) -> Result<bool> {
        let mut owner = null_mut();
        let mut defaulted = 0;
        let mut member = 0;
        // SAFETY: the out-parameters are live locals; a non-null owner points into
        // self's buffer, which outlives both calls, and a null token stands for the
        // token of this thread.
        unsafe {
            succeeded(GetSecurityDescriptorOwner(
                self.pointer(),
                &raw mut owner,
                &raw mut defaulted,
            ))?;
            ensure!(!owner.is_null(), "File security has no owner");
            succeeded(CheckTokenMembership(null_mut(), owner, &raw mut member))?;
        }
        Ok(member != 0)
    }

    fn access_key(&self) -> Result<Vec<u8>> {
        let mut control = 0;
        let mut revision = 0;
        let mut present = 0;
        let mut defaulted = 0;
        let mut acl = null_mut();
        // SAFETY: self holds a self-relative descriptor produced by the Win32 API,
        // and every out-parameter is a live local.
        unsafe {
            succeeded(GetSecurityDescriptorControl(
                self.pointer(),
                &raw mut control,
                &raw mut revision,
            ))?;
            succeeded(GetSecurityDescriptorDacl(
                self.pointer(),
                &raw mut present,
                &raw mut acl,
                &raw mut defaulted,
            ))?;
        }
        // AUTO_INHERITED is bookkeeping; CreateFile legitimately normalizes it.
        // Preserve effective ACEs, their inheritance flags, and protection.
        let mut bytes = (control & SE_DACL_PROTECTED).to_le_bytes().to_vec();
        bytes.push(u8::from(present != 0));
        bytes.push(u8::from(!acl.is_null()));
        if !acl.is_null() {
            // SAFETY: acl points into self's descriptor buffer, which outlives this
            // borrow and is not written meanwhile; AclSize is the ACL's own length.
            unsafe {
                bytes.extend_from_slice(std::slice::from_raw_parts(
                    acl.cast::<u8>(),
                    (*acl).AclSize as usize,
                ));
            }
        }
        Ok(bytes)
    }
}

pub(super) fn is_private(path: &Path) -> Result<bool> {
    Ok(Descriptor::read(path)?.access_key()? == Descriptor::private()?.access_key()?)
}

/// The private permissions name only the owner, so another account would lock itself out.
pub(super) fn make_private(path: &Path) -> Result<()> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;
    let file = std::fs::OpenOptions::new()
        .access_mode(READ_CONTROL | WRITE_DAC | FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    ensure!(
        file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "it was replaced"
    );
    ensure!(
        Descriptor::read(path)?.owned_by_this_account()?,
        "it belongs to another account. Copy the site with the account that runs Sakka."
    );
    let descriptor = Descriptor::private()?;
    // SAFETY: file keeps its handle open with WRITE_DAC, and the descriptor is
    // only read.
    unsafe {
        succeeded(SetKernelObjectSecurity(
            file.as_raw_handle(),
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            descriptor.pointer(),
        ))
    }
}

#[cfg(feature = "serve")]
pub(crate) fn fingerprint(path: &Path) -> Result<Vec<u8>> {
    let descriptor = Descriptor::read(path)?;
    let mut bytes = descriptor.access_key()?;
    for owner in [true, false] {
        let mut sid = null_mut();
        let mut defaulted = 0;
        // SAFETY: the out-parameters are live locals; a non-null sid points into
        // descriptor's buffer, which outlives the slice, and GetLengthSid gives
        // that SID's length in bytes.
        unsafe {
            succeeded(if owner {
                GetSecurityDescriptorOwner(descriptor.pointer(), &raw mut sid, &raw mut defaulted)
            } else {
                GetSecurityDescriptorGroup(descriptor.pointer(), &raw mut sid, &raw mut defaulted)
            })?;
            ensure!(!sid.is_null(), "File security has no owner or group");
            let length = GetLengthSid(sid) as usize;
            bytes.extend_from_slice(&(length as u32).to_le_bytes());
            bytes.extend_from_slice(std::slice::from_raw_parts(sid.cast::<u8>(), length));
        }
    }
    Ok(bytes)
}

pub(super) fn private_directory(path: &Path) -> Result<()> {
    let descriptor = Descriptor::private()?;
    let attributes = descriptor.attributes();
    let path = wide(path);
    // SAFETY: path is NUL terminated, and attributes and the descriptor it points
    // to are live locals for the whole call.
    unsafe { succeeded(CreateDirectoryW(path.as_ptr(), &raw const attributes)) }
}

/// The file can be deleted while it is open.
#[cfg(feature = "serve")]
pub(super) fn private_file(path: &Path) -> Result<File> {
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    Ok(create_file(path, &Descriptor::private()?, share)?)
}

/// Existing files retain their descriptor; new ones derive it from the final parent.
#[cfg(feature = "serve")]
pub(crate) fn stage_file(stage: &Path, destination: &Path) -> Result<File> {
    let descriptor = if destination.try_exists()? {
        // Check the same write authority as an ordinary overwrite before using a
        // newly created object, whose initial handle can otherwise bypass it.
        let _writable = std::fs::OpenOptions::new().write(true).open(destination)?;
        Descriptor::read(destination)?
    } else {
        let parent = destination
            .parent()
            .ok_or_else(|| anyhow::anyhow!("Staged destination has no parent directory"))?;
        Descriptor::child(parent, false)?
    };
    let file = create_staged(stage, &descriptor)?;
    // CopyFile preserves alternate streams and attributes. The open handle
    // denies deletion, so this cannot silently recreate an unsecured object.
    if destination.try_exists()? {
        std::fs::copy(destination, stage)?;
    }
    Ok(file)
}

#[cfg(feature = "serve")]
fn create_staged(stage: &Path, descriptor: &Descriptor) -> Result<File> {
    create_file(stage, descriptor, FILE_SHARE_READ | FILE_SHARE_WRITE)
        .map_err(|error| anyhow::anyhow!("Cannot securely create staged source: {error}"))
}

#[cfg(feature = "serve")]
fn create_file(
    path: &Path,
    descriptor: &Descriptor,
    share: FILE_SHARE_MODE,
) -> std::io::Result<File> {
    let attributes = descriptor.attributes();
    let path = wide(path);
    // SAFETY: path is NUL terminated, attributes and its descriptor are
    // borrowed for the whole call, and the template handle may be null.
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            FILE_GENERIC_WRITE | FILE_READ_DATA | READ_CONTROL,
            share,
            &raw const attributes,
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: CreateFileW succeeded, so handle is an open file handle that
    // nothing else owns; the File closes it exactly once.
    Ok(unsafe { File::from_raw_handle(handle) })
}

/// Recreate a privately extracted tree with the descriptors it will have at
/// its destination. No destination names change until the journaled install.
#[cfg(feature = "serve")]
pub(crate) fn prepare_tree(source: &Path, destination: &Path, prepared: &Path) -> Result<()> {
    for entry in walkdir::WalkDir::new(source).follow_links(false) {
        let entry = entry?;
        let metadata = crate::project_lock::ordinary(entry.path())?
            .ok_or_else(|| anyhow::anyhow!("Staged tree changed"))?;
        let relative = entry.path().strip_prefix(source)?;
        let target = destination.join(relative);
        let staged = prepared.join(relative);
        let existing = crate::project_lock::ordinary(&target)?;
        let descriptor = if existing
            .as_ref()
            .is_some_and(|m| m.is_dir() == metadata.is_dir())
        {
            if metadata.is_file() {
                let _writable = std::fs::OpenOptions::new().write(true).open(&target)?;
            }
            Descriptor::read(&target)?
        } else {
            // The already secured staged parent is the future destination
            // parent for descendants which do not yet have a live directory.
            let parent = if relative.as_os_str().is_empty() {
                destination.parent().ok_or_else(|| {
                    anyhow::anyhow!("Prepared destination has no parent directory")
                })?
            } else {
                staged
                    .parent()
                    .expect("a path joined with a non-empty relative path has a parent")
            };
            Descriptor::child(parent, metadata.is_dir())?
        };
        if metadata.is_dir() {
            let attributes = descriptor.attributes();
            let path = wide(&staged);
            // SAFETY: path is NUL terminated, and attributes and the descriptor
            // it points to are live locals for the whole call.
            unsafe {
                succeeded(CreateDirectoryW(path.as_ptr(), &raw const attributes))?;
            }
        } else {
            let file = create_staged(&staged, &descriptor)?;
            std::fs::copy(entry.path(), &staged)?;
            file.sync_all()?;
        }
    }
    Ok(())
}

/// Enumerate bounded stream metadata; callers hash bytes with a fixed buffer.
#[cfg(feature = "serve")]
pub(crate) fn alternate_streams(path: &Path) -> Result<Vec<(Vec<u16>, u64)>> {
    use windows_sys::Win32::Foundation::{ERROR_HANDLE_EOF, ERROR_INVALID_PARAMETER, HANDLE};
    struct Search(HANDLE);
    impl Drop for Search {
        fn drop(&mut self) {
            // SAFETY: a Search is only built from a successful FindFirstStreamW
            // handle, and Drop runs once, so the handle is closed exactly once.
            unsafe {
                FindClose(self.0);
            }
        }
    }
    let mut data = WIN32_FIND_STREAM_DATA::default();
    let path = wide(path);
    // SAFETY: path is NUL terminated, data is a WIN32_FIND_STREAM_DATA as
    // FindStreamInfoStandard requires, and the reserved flags are 0.
    let handle = unsafe {
        FindFirstStreamW(
            path.as_ptr(),
            FindStreamInfoStandard,
            (&raw mut data).cast(),
            0,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        let error = std::io::Error::last_os_error();
        // These are the documented empty/unsupported stream enumeration cases.
        if [ERROR_HANDLE_EOF as i32, ERROR_INVALID_PARAMETER as i32]
            .contains(&error.raw_os_error().unwrap_or(0))
        {
            return Ok(vec![]);
        }
        return Err(error.into());
    }
    let search = Search(handle);
    let mut streams = Vec::new();
    let mut name_bytes = 0;
    let unnamed = "::$DATA".encode_utf16().collect::<Vec<_>>();
    let data_suffix = ":$DATA".encode_utf16().collect::<Vec<_>>();
    loop {
        let end = data
            .cStreamName
            .iter()
            .position(|value| *value == 0)
            .ok_or_else(|| anyhow::anyhow!("Unterminated stream name"))?;
        let name = &data.cStreamName[..end];
        if name != unnamed {
            ensure!(
                name.first() == Some(&u16::from(b':'))
                    && name.ends_with(&data_suffix)
                    && !name
                        .iter()
                        .any(|value| *value == u16::from(b'/') || *value == u16::from(b'\\'))
                    && data.StreamSize >= 0,
                "Invalid named data stream"
            );
            name_bytes += name.len() * 2;
            ensure!(
                streams.len() < 1024 && name_bytes <= 64 * 1024,
                "Source has too many data streams"
            );
            streams.push((name.to_vec(), data.StreamSize as u64));
        }
        // SAFETY: search holds the open find handle, and data is the same
        // WIN32_FIND_STREAM_DATA the search was started with.
        if unsafe { FindNextStreamW(search.0, (&raw mut data).cast()) } == 0 {
            let error = std::io::Error::last_os_error();
            ensure!(
                error.raw_os_error() == Some(ERROR_HANDLE_EOF as i32),
                "Cannot enumerate source streams: {error}"
            );
            break;
        }
    }
    streams.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(streams)
}

#[cfg(test)]
mod tests;
