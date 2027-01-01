//! Preserve Linux source ownership and ACLs while preparing private replacements.
//! Extended attributes are bounded and included in recovery fingerprints.
#![allow(
    unsafe_code,
    reason = "reads and writes extended attributes with the f*xattr calls in libc"
)]

use crate::project_lock::Access;
use anyhow::{Result, ensure};
use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, fchown};
use std::path::Path;

const ATTRIBUTE_LIMIT: usize = 64 * 1024;
const TOTAL_LIMIT: usize = 16 * 1024 * 1024;
type Attributes = Vec<(CString, Vec<u8>)>;

fn returned(value: libc::ssize_t) -> Result<usize> {
    if value < 0 {
        Err(std::io::Error::last_os_error().into())
    } else {
        Ok(value as usize)
    }
}

/// The names `list` writes to its buffer, each ended by a NUL. Called with an
/// empty buffer, `list` returns the space the names need.
///
/// That size is an upper bound: overlayfs, the usual root filesystem of a
/// container, counts its own attributes there and leaves them out of the list.
/// A filesystem without extended attributes has no names.
pub(crate) fn attribute_names(list: impl Fn(&mut [u8]) -> Result<usize>) -> Result<Vec<CString>> {
    let size = match list(&mut []) {
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.raw_os_error() == Some(libc::EOPNOTSUPP)) =>
        {
            return Ok(Vec::new());
        }
        size => size?,
    };
    ensure!(
        size <= ATTRIBUTE_LIMIT,
        "Extended attribute names exceed limit"
    );
    if size == 0 {
        return Ok(Vec::new());
    }
    let mut names = vec![0_u8; size];
    let read = list(&mut names)?;
    names.truncate(read);
    if names.is_empty() {
        return Ok(Vec::new());
    }
    ensure!(names.last() == Some(&0), "Invalid attribute inventory");
    let names: Vec<_> = names[..names.len() - 1].split(|byte| *byte == 0).collect();
    ensure!(
        names.len() <= 1024 && names.iter().all(|name| !name.is_empty()),
        "Invalid attribute inventory"
    );
    names
        .into_iter()
        .map(|name| Ok(CString::new(name)?))
        .collect()
}

pub(crate) fn attributes(file: &File) -> Result<Attributes> {
    let names = attribute_names(|buffer| {
        // SAFETY: file keeps the descriptor open, and buffer is valid for the
        // buffer.len() bytes passed. A length of 0 asks for the size.
        returned(unsafe {
            libc::flistxattr(file.as_raw_fd(), buffer.as_mut_ptr().cast(), buffer.len())
        })
    })?;
    let mut attributes = Vec::new();
    let mut total: usize = names
        .iter()
        .map(|name| name.to_bytes_with_nul().len())
        .sum();
    for name in names {
        // SAFETY: size query: file keeps the descriptor open, name is NUL
        // terminated, and a null buffer with length 0 is allowed.
        let size = returned(unsafe {
            libc::fgetxattr(file.as_raw_fd(), name.as_ptr(), std::ptr::null_mut(), 0)
        })?;
        total += size;
        ensure!(
            size <= ATTRIBUTE_LIMIT && total <= TOTAL_LIMIT,
            "Extended attributes exceed limit"
        );
        let mut bytes = vec![0_u8; size];
        // SAFETY: file keeps the descriptor open, name is NUL terminated, and
        // bytes is valid for the bytes.len() bytes passed.
        let read = returned(unsafe {
            libc::fgetxattr(
                file.as_raw_fd(),
                name.as_ptr(),
                bytes.as_mut_ptr().cast(),
                bytes.len(),
            )
        })?;
        ensure!(read == size, "Extended attribute changed while reading");
        attributes.push((name, bytes));
    }
    attributes.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(attributes)
}

fn set_attributes(file: &File, expected: &Attributes) -> Result<()> {
    let current = attributes(file)?;
    for (name, _) in &current {
        if expected.iter().all(|(wanted, _)| wanted != name) {
            returned(
                // SAFETY: file owns a live descriptor and name is NUL terminated.
                unsafe { libc::fremovexattr(file.as_raw_fd(), name.as_ptr()) } as libc::ssize_t,
            )?;
        }
    }
    for (name, bytes) in expected {
        if current
            .iter()
            .any(|(found, value)| found == name && value == bytes)
        {
            continue;
        }
        // SAFETY: both pointers remain valid for the supplied byte length.
        returned(unsafe {
            libc::fsetxattr(
                file.as_raw_fd(),
                name.as_ptr(),
                bytes.as_ptr().cast(),
                bytes.len(),
                0,
            )
        } as libc::ssize_t)?;
    }
    ensure!(
        attributes(file)? == *expected,
        "Prepared extended attributes differ"
    );
    Ok(())
}

pub(crate) fn probe_write(destination: &Path) -> Result<()> {
    let metadata = fs::metadata(destination)?;
    ensure!(!metadata.permissions().readonly(), "Source is read-only");
    OpenOptions::new().write(true).open(destination)?;
    Ok(())
}

pub(crate) fn stage_file(stage: &Path, destination: &Path) -> Result<File> {
    if crate::project_lock::ordinary(destination)?.is_some() {
        probe_write(destination)?;
    }
    Ok(OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(stage)?)
}

fn creation_identity() -> Result<(u32, u32)> {
    // Reading proc avoids changing the process-wide mask while other threads
    // create files. A missing value refuses staging before source mutation.
    let status = fs::read_to_string("/proc/self/status")?;
    let value = status
        .lines()
        .find_map(|line| line.strip_prefix("Umask:"))
        .ok_or_else(|| anyhow::anyhow!("Process creation mask is unavailable"))?;
    let gid = status
        .lines()
        .find_map(|line| line.strip_prefix("Gid:"))
        .and_then(|line| line.split_whitespace().nth(3))
        .ok_or_else(|| anyhow::anyhow!("Filesystem group is unavailable"))?
        .parse()?;
    Ok((u32::from_str_radix(value.trim(), 8)?, gid))
}

fn inherited_acl(mut bytes: Vec<u8>, mode: u32) -> Result<(Vec<u8>, u32)> {
    ensure!(
        bytes.len() >= 4
            && (bytes.len() - 4).is_multiple_of(8)
            && bytes[..4] == 2_u32.to_le_bytes(),
        "Invalid default ACL"
    );
    let has_mask = bytes[4..]
        .as_chunks::<8>()
        .0
        .iter()
        .any(|entry| u16::from_le_bytes([entry[0], entry[1]]) == 16);
    let mut effective = 0;
    for entry in bytes[4..].as_chunks_mut::<8>().0 {
        let tag = u16::from_le_bytes([entry[0], entry[1]]);
        let bits = match tag {
            1 => Some((6, 0o700)),
            4 if !has_mask => Some((3, 0o070)),
            16 => Some((3, 0o070)),
            32 => Some((0, 0o007)),
            _ => None,
        };
        if let Some((shift, mask)) = bits {
            let permissions =
                u16::from_le_bytes([entry[2], entry[3]]) & ((mode & mask) >> shift) as u16;
            entry[2..4].copy_from_slice(&permissions.to_le_bytes());
            effective |= u32::from(permissions) << shift;
        }
    }
    Ok((bytes, effective))
}

fn apply_metadata(
    file: &File,
    destination: &Path,
    parent: &Path,
    directory: bool,
    access: Access,
) -> Result<()> {
    let current = file.metadata()?;
    let (uid, gid, mut mode, mut expected) =
        if let Some(existing) = crate::project_lock::ordinary(destination)? {
            ensure!(
                existing.is_dir() == directory,
                "Destination security type differs"
            );
            let source = File::open(destination)?;
            (
                existing.uid(),
                existing.gid(),
                existing.mode() & 0o7777,
                attributes(&source)?,
            )
        } else {
            let parent_file = File::open(parent)?;
            let parent_metadata = parent_file.metadata()?;
            let parent_attributes = attributes(&parent_file)?;
            let default = parent_attributes
                .iter()
                .find(|(name, _)| name.as_bytes() == b"system.posix_acl_default");
            let requested = if directory { 0o777 } else { 0o666 };
            let mut expected: Attributes = attributes(file)?
                .into_iter()
                .filter(|(name, _)| !name.as_bytes().starts_with(b"system.posix_acl_"))
                .collect();
            let (mask, process_gid) = creation_identity()?;
            let mut mode = requested & !mask;
            if let Some((_, acl)) = default {
                let (access, inherited_mode) = inherited_acl(acl.clone(), requested)?;
                mode = inherited_mode;
                // A three-entry ACL is represented entirely by the mode bits;
                // Linux does not retain a redundant access-ACL xattr for it.
                if access.len() > 4 + 3 * 8 {
                    expected.push((CString::new("system.posix_acl_access")?, access));
                }
                if directory {
                    expected.push((CString::new("system.posix_acl_default")?, acl.clone()));
                }
            }
            let gid = if parent_metadata.mode() & 0o2000 != 0 {
                if directory {
                    mode |= 0o2000;
                }
                parent_metadata.gid()
            } else {
                process_gid
            };
            expected.sort_by(|a, b| a.0.cmp(&b.0));
            (current.uid(), gid, mode, expected)
        };
    if access == Access::OwnerOnly {
        mode = 0o600;
        expected.retain(|(name, _)| name.as_bytes() != b"system.posix_acl_access");
    }
    if (current.uid(), current.gid()) != (uid, gid) {
        fchown(file, Some(uid), Some(gid))?;
    }
    file.set_permissions(fs::Permissions::from_mode(mode))?;
    set_attributes(file, &expected)?;
    let actual = file.metadata()?;
    ensure!(
        actual.uid() == uid && actual.gid() == gid && actual.mode() & 0o7777 == mode,
        "Prepared source ownership or mode differs"
    );
    file.sync_all()?;
    Ok(())
}

pub(crate) fn finish_file(file: &File, destination: &Path, access: Access) -> Result<()> {
    let parent = destination
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Staged destination has no parent directory"))?;
    apply_metadata(file, destination, parent, false, access)
}

pub(crate) fn prepare_tree(source: &Path, destination: &Path, prepared: &Path) -> Result<()> {
    for entry in walkdir::WalkDir::new(source)
        .follow_links(false)
        .sort_by_file_name()
    {
        let entry = entry?;
        let metadata = crate::project_lock::ordinary(entry.path())?
            .ok_or_else(|| anyhow::anyhow!("Staged tree changed"))?;
        let relative = entry.path().strip_prefix(source)?;
        let target = destination.join(relative);
        let stage = prepared.join(relative);
        let parent = if relative.as_os_str().is_empty() {
            destination
                .parent()
                .ok_or_else(|| anyhow::anyhow!("Prepared destination has no parent directory"))?
        } else {
            stage
                .parent()
                .expect("a path joined with a non-empty relative path has a parent")
        };
        if metadata.is_dir() {
            fs::create_dir(&stage)?;
            apply_metadata(&File::open(&stage)?, &target, parent, true, Access::Kept)?;
        } else {
            let file = stage_file(&stage, &target)?;
            fs::copy(entry.path(), &stage)?;
            apply_metadata(&file, &target, parent, false, Access::Kept)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::inherited_acl;

    const USER_OBJ: u16 = 0x01;
    const USER: u16 = 0x02;
    const GROUP_OBJ: u16 = 0x04;
    const MASK: u16 = 0x10;
    const OTHER: u16 = 0x20;
    const UNDEFINED_ID: u32 = u32::MAX;

    /// A `system.posix_acl_*` attribute value: version 2, then one
    /// (tag, permissions, id) entry of 8 bytes each.
    fn acl(entries: &[(u16, u16, u32)]) -> Vec<u8> {
        let mut bytes = 2_u32.to_le_bytes().to_vec();
        for (tag, permissions, id) in entries {
            bytes.extend_from_slice(&tag.to_le_bytes());
            bytes.extend_from_slice(&permissions.to_le_bytes());
            bytes.extend_from_slice(&id.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn default_acl_without_mask_limits_owner_group_and_other_to_the_mode() {
        let default = acl(&[
            (USER_OBJ, 7, UNDEFINED_ID),
            (GROUP_OBJ, 7, UNDEFINED_ID),
            (OTHER, 7, UNDEFINED_ID),
        ]);
        let (access, mode) = inherited_acl(default, 0o750).unwrap();
        assert_eq!(
            access,
            acl(&[
                (USER_OBJ, 7, UNDEFINED_ID),
                (GROUP_OBJ, 5, UNDEFINED_ID),
                (OTHER, 0, UNDEFINED_ID),
            ])
        );
        assert_eq!(mode, 0o750);
    }

    #[test]
    fn default_acl_with_mask_limits_the_mask_and_keeps_group_entries() {
        let default = acl(&[
            (USER_OBJ, 7, UNDEFINED_ID),
            (USER, 7, 1000),
            (GROUP_OBJ, 7, UNDEFINED_ID),
            (MASK, 7, UNDEFINED_ID),
            (OTHER, 5, UNDEFINED_ID),
        ]);
        let (access, mode) = inherited_acl(default, 0o750).unwrap();
        assert_eq!(
            access,
            acl(&[
                (USER_OBJ, 7, UNDEFINED_ID),
                (USER, 7, 1000),
                (GROUP_OBJ, 7, UNDEFINED_ID),
                (MASK, 5, UNDEFINED_ID),
                (OTHER, 0, UNDEFINED_ID),
            ])
        );
        assert_eq!(mode, 0o750);
    }

    #[test]
    fn default_acl_with_another_version_or_a_partial_entry_is_rejected() {
        let mut other_version = acl(&[(USER_OBJ, 7, UNDEFINED_ID)]);
        other_version[0] = 1;
        assert!(inherited_acl(other_version, 0o700).is_err());

        let mut partial = acl(&[(USER_OBJ, 7, UNDEFINED_ID)]);
        partial.pop();
        assert!(inherited_acl(partial, 0o700).is_err());
    }
}
