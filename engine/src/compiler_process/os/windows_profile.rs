//! Unique AppContainer identity and exact, temporary file ACL grants.
//! File handles pin granted objects; cleanup removes only this identity's ACEs.
#![allow(
    unsafe_code,
    reason = "manages AppContainer profiles and file ACLs through the Win32 API in windows-sys"
)]

use crate::compiler_process::CompileError;
use crate::compiler_process::os::{
    windows_journal::{Grant, Journal},
    windows_lock::Lock,
};
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, Isolation::*, *},
    Storage::FileSystem::*,
    System::Com::CoTaskMemFree,
};

pub(super) fn failure(context: &str) -> CompileError {
    CompileError::IsolationUnavailable(format!("{context}: {}", std::io::Error::last_os_error()))
}

pub(super) fn wide(text: &OsStr) -> Result<Vec<u16>, CompileError> {
    let mut result: Vec<_> = text.encode_wide().collect();
    if result.contains(&0) {
        return Err(CompileError::IsolationUnavailable(
            "NUL in compiler launch path".into(),
        ));
    }
    result.push(0);
    Ok(result)
}

pub(super) struct Profile {
    name: Vec<u16>,
    sid: Vec<u8>,
    pub directory: PathBuf,
    grants: Vec<File>,
    pins: Vec<File>,
    journal: Journal,
}

impl Profile {
    pub fn create(journal_root: &Path) -> Result<Self, CompileError> {
        let moniker = format!("Sakka.Compiler.{:032x}", rand::random::<u128>());
        let journal = Journal::begin(journal_root, &moniker)?;
        let name = wide(OsStr::new(&moniker))?;
        let mut sid = null_mut();
        // Windows allocates the SID; copy it before releasing that allocation.
        // SAFETY: `name` is a NUL-terminated UTF-16 string alive for the call; no
        // capabilities are passed (null, count 0); `sid` is a valid out-pointer.
        let status = unsafe {
            CreateAppContainerProfile(
                name.as_ptr(),
                name.as_ptr(),
                name.as_ptr(),
                null(),
                0,
                &raw mut sid,
            )
        };
        if status < 0 {
            return Err(CompileError::IsolationUnavailable(format!(
                "AppContainer creation failed: {status:#x}"
            )));
        }
        // SAFETY: the call succeeded, so `sid` points to a valid SID whose size is
        // GetLengthSid bytes; the slice is copied before the SID is freed.
        let sid_bytes = unsafe {
            std::slice::from_raw_parts(sid.cast::<u8>(), GetLengthSid(sid) as usize).to_vec()
        };
        // SAFETY: CreateAppContainerProfile's SID must be released with FreeSid; it
        // is freed once here and not used afterwards (`sid_bytes` is a copy).
        unsafe {
            FreeSid(sid);
        }
        let mut profile = Self {
            name,
            sid: sid_bytes,
            directory: PathBuf::new(),
            grants: Vec::new(),
            pins: Vec::new(),
            journal,
        };
        let mut sid_text = null_mut();
        // SAFETY: `profile.sid()` points to the valid SID bytes owned by `profile`,
        // which the call only reads; `sid_text` is a valid out-pointer.
        if unsafe { ConvertSidToStringSidW(profile.sid(), &raw mut sid_text) } == 0 {
            return Err(failure("SID conversion failed"));
        }
        let mut path = null_mut();
        // SAFETY: `sid_text` is the NUL-terminated string ConvertSidToStringSidW
        // returned and is still allocated; `path` is a valid out-pointer.
        let status = unsafe { GetAppContainerFolderPath(sid_text, &raw mut path) };
        // SAFETY: ConvertSidToStringSidW's string must be freed with LocalFree; it is
        // freed once here and not used afterwards.
        unsafe {
            LocalFree(sid_text.cast());
        }
        if status < 0 {
            return Err(CompileError::IsolationUnavailable(format!(
                "AppContainer folder lookup failed: {status:#x}"
            )));
        }
        // SAFETY: on success `path` is a NUL-terminated string allocated by Windows;
        // the scan stops at the first NUL, so it never reads past the terminator.
        let length = unsafe { (0..32768).find(|&index| *path.add(index) == 0) };
        let Some(length) = length else {
            // SAFETY: GetAppContainerFolderPath's string must be freed with
            // CoTaskMemFree; this path returns, so it is freed exactly once.
            unsafe {
                CoTaskMemFree(path.cast());
            }
            return Err(CompileError::IsolationUnavailable(
                "Invalid AppContainer folder".into(),
            ));
        };
        use std::os::windows::ffi::OsStringExt;
        // SAFETY: `path[..length]` precedes the NUL found above, so all `length`
        // units are initialised; the data is copied before `path` is freed.
        profile.directory = PathBuf::from(std::ffi::OsString::from_wide(unsafe {
            std::slice::from_raw_parts(path, length)
        }));
        // SAFETY: frees GetAppContainerFolderPath's string once; nothing borrows it.
        unsafe {
            CoTaskMemFree(path.cast());
        }
        // AppContainer access checks do not honor package-SID deny ACEs.
        // Replace only this new profile's DACL with parent-owner full access
        // and package read access. Protect every node from old inherited grants.
        for entry in walkdir::WalkDir::new(&profile.directory)
            .follow_links(false)
            .max_depth(8)
        {
            let entry = entry.map_err(|_| {
                CompileError::IsolationUnavailable("Cannot inspect AppContainer storage".into())
            })?;
            if entry.file_type().is_symlink() {
                return Err(CompileError::IsolationUnavailable(
                    "Unexpected AppContainer reparse point".into(),
                ));
            }
            let file = open_acl(entry.path(), entry.file_type().is_dir())?;
            profile.restrict_storage(&file)?;
        }
        Ok(profile)
    }

    pub fn sid(&self) -> PSID {
        self.sid.as_ptr().cast_mut().cast()
    }

    fn restrict_storage(&self, file: &File) -> Result<(), CompileError> {
        let mut owner = null_mut();
        let mut descriptor = null_mut();
        // SAFETY: `file` keeps its handle open for the call; `owner` and `descriptor`
        // are valid out-pointers and the unused ones are null, which is allowed.
        let status = unsafe {
            GetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION,
                &raw mut owner,
                null_mut(),
                null_mut(),
                null_mut(),
                &raw mut descriptor,
            )
        };
        if status != 0 {
            return Err(CompileError::IsolationUnavailable(format!(
                "Cannot read profile owner: {status}"
            )));
        }
        let entry = |sid: PSID, rights| EXPLICIT_ACCESS_W {
            grfAccessPermissions: rights,
            grfAccessMode: SET_ACCESS,
            grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
            Trustee: TRUSTEE_W {
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_UNKNOWN,
                ptstrName: sid.cast(),
                ..Default::default()
            },
        };
        let entries = [
            entry(owner, FILE_ALL_ACCESS),
            entry(self.sid(), FILE_GENERIC_READ | FILE_GENERIC_EXECUTE),
        ];
        let mut acl = null_mut();
        // SAFETY: `entries` holds 2 elements; their SIDs (`owner` inside `descriptor`
        // and `self.sid`) stay allocated for the call; `acl` is a valid out-pointer.
        let status = unsafe { SetEntriesInAclW(2, entries.as_ptr(), null(), &raw mut acl) };
        let result = if status == 0 {
            // SAFETY: `file` keeps its handle open; `acl` is the valid ACL that
            // SetEntriesInAclW just built; the unused owner/group/SACL are null.
            unsafe {
                SetSecurityInfo(
                    file.as_raw_handle(),
                    SE_FILE_OBJECT,
                    DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                    null_mut(),
                    null_mut(),
                    acl,
                    null(),
                )
            }
        } else {
            status
        };
        // SAFETY: `descriptor` (GetSecurityInfo) and `acl` (SetEntriesInAclW) were
        // allocated with LocalAlloc and are freed once; `owner` is not used after.
        unsafe {
            LocalFree(descriptor.cast());
            if !acl.is_null() {
                LocalFree(acl.cast());
            }
        }
        if result != 0 {
            return Err(CompileError::IsolationUnavailable(format!(
                "Cannot restrict profile storage: {result}"
            )));
        }
        Ok(())
    }

    pub fn grant(&mut self, path: &Path, executable: bool) -> Result<(), CompileError> {
        let metadata =
            std::fs::symlink_metadata(path).map_err(|_| failure("Runtime path unavailable"))?;
        if !metadata.is_file() {
            return Err(CompileError::IsolationUnavailable(
                "Runtime grants must name regular files".into(),
            ));
        }
        let file = open_acl(path, false)?;
        // Keep ancestors from being renamed between validation and execution.
        // Directory writes remain shareable; only deletion/rename is excluded.
        for parent in path
            .ancestors()
            .skip(1)
            .take_while(|parent| parent.parent().is_some())
        {
            self.pins.push(
                OpenOptions::new()
                    .access_mode(FILE_LIST_DIRECTORY)
                    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                    .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                    .open(parent)
                    .map_err(|_| failure("Cannot pin runtime directory"))?,
            );
        }
        let mut actual = vec![0u16; 32768];
        // SAFETY: `file` keeps its handle open; the buffer pointer and the length
        // passed both describe `actual`, which outlives the call.
        let length = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                actual.as_mut_ptr(),
                actual.len() as u32,
                FILE_NAME_NORMALIZED,
            )
        } as usize;
        if length == 0 || length >= actual.len() {
            return Err(failure("Cannot identify runtime file"));
        }
        use std::os::windows::ffi::OsStringExt;
        let actual = PathBuf::from(std::ffi::OsString::from_wide(&actual[..length]));
        if actual != path || path.canonicalize().ok().as_ref() != Some(&actual) {
            return Err(CompileError::IsolationUnavailable(
                "Runtime file changed during launch".into(),
            ));
        }
        let access = FILE_GENERIC_READ | if executable { FILE_GENERIC_EXECUTE } else { 0 };
        self.journal.grant(Grant {
            path: path.to_owned(),
            identity: file_identity(&file)?,
        })?;
        change(&file, self.sid(), GRANT_ACCESS, access, 0)?;
        self.grants.push(file);
        Ok(())
    }
}

fn change(
    file: &File,
    sid: PSID,
    mode: ACCESS_MODE,
    rights: u32,
    inheritance: u32,
) -> Result<(), CompileError> {
    let _lock = Lock::acquire()?;
    let mut descriptor = null_mut();
    let mut previous = null_mut();
    let handle = file.as_raw_handle();
    // Buffers remain alive until SetSecurityInfo has copied the updated ACL.
    // SAFETY: `file` keeps `handle` open; `previous` and `descriptor` are valid
    // out-pointers and the unused ones are null, which is allowed.
    let status = unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &raw mut previous,
            null_mut(),
            &raw mut descriptor,
        )
    };
    if status != 0 {
        return Err(CompileError::IsolationUnavailable(format!(
            "Cannot read runtime ACL: {status}"
        )));
    }
    let entry = EXPLICIT_ACCESS_W {
        grfAccessPermissions: rights,
        grfAccessMode: mode,
        grfInheritance: inheritance,
        Trustee: TRUSTEE_W {
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_UNKNOWN,
            ptstrName: sid.cast(),
            ..Default::default()
        },
    };
    let mut updated = null_mut();
    // SAFETY: `entry` is one element whose SID the caller keeps alive; `previous`
    // points into `descriptor`, still allocated; `updated` is a valid out-pointer.
    let status = unsafe { SetEntriesInAclW(1, &raw const entry, previous, &raw mut updated) };
    let result = if status == 0 {
        // SAFETY: `handle` is still open through `file`; `updated` is the valid ACL
        // SetEntriesInAclW just built; the unused owner/group/SACL are null.
        unsafe {
            SetSecurityInfo(
                handle,
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                updated,
                null(),
            )
        }
    } else {
        status
    };
    // SAFETY: `descriptor` and `updated` were allocated with LocalAlloc by the
    // calls above and are freed once; `previous` is not used afterwards.
    unsafe {
        LocalFree(descriptor.cast());
        if !updated.is_null() {
            LocalFree(updated.cast());
        }
    }
    if result != 0 {
        return Err(CompileError::IsolationUnavailable(format!(
            "Cannot restrict runtime ACL: {result}"
        )));
    }
    Ok(())
}

fn file_identity(file: &File) -> Result<[u32; 3], CompileError> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `file` keeps its handle open; `info` is a valid, initialised out-struct.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut info) } == 0 {
        return Err(failure("Cannot identify compiler runtime"));
    }
    Ok([
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ])
}

pub(super) fn recover_profile(moniker: &str, grants: &[Grant]) -> Result<(), CompileError> {
    let name = wide(OsStr::new(moniker))?;
    let mut sid = null_mut();
    // SAFETY: `name` is a NUL-terminated UTF-16 string alive for the call; `sid` is
    // a valid out-pointer.
    let status = unsafe { DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &raw mut sid) };
    if status < 0 {
        return Err(CompileError::IsolationUnavailable(format!(
            "Cannot recover compiler identity: {status:#x}"
        )));
    }
    let result = (|| {
        for grant in grants {
            let file = open_acl(&grant.path, false)?;
            if file_identity(&file)? != grant.identity {
                return Err(CompileError::IsolationUnavailable(
                    "Compiler runtime changed before ACL recovery".into(),
                ));
            }
            change(&file, sid, REVOKE_ACCESS, 0, 0)?;
        }
        // The only job handle died with the owner. Briefly retry while Windows
        // finishes terminating that job and releases the profile registry hive.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            // SAFETY: `name` is a NUL-terminated UTF-16 string alive for the call.
            let status = unsafe { DeleteAppContainerProfile(name.as_ptr()) };
            if status >= 0 {
                return Ok(());
            }
            if std::time::Instant::now() >= deadline {
                return Err(CompileError::IsolationUnavailable(format!(
                    "Cannot recover compiler profile: {status:#x}"
                )));
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    })();
    // SAFETY: the derived SID must be released with FreeSid; the closure that used
    // it has finished, and it is freed exactly once here.
    unsafe {
        FreeSid(sid);
    }
    result
}

fn open_acl(path: &Path, directory: bool) -> Result<File, CompileError> {
    OpenOptions::new()
        .access_mode(READ_CONTROL | WRITE_DAC | FILE_READ_ATTRIBUTES | FILE_READ_DATA)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(if directory {
            FILE_FLAG_BACKUP_SEMANTICS
        } else {
            0
        })
        .open(path)
        .map_err(|_| failure("Cannot pin runtime object"))
}

impl Drop for Profile {
    fn drop(&mut self) {
        let mut clean = true;
        for file in &self.grants {
            if let Err(error) = change(file, self.sid(), REVOKE_ACCESS, 0, 0) {
                clean = false;
                eprintln!("Compiler ACL cleanup failed: {error}");
            }
        }
        self.grants.clear();
        // SAFETY: `self.name` is a NUL-terminated UTF-16 string alive for the call.
        let status = unsafe { DeleteAppContainerProfile(self.name.as_ptr()) };
        if status < 0 {
            clean = false;
            eprintln!("Compiler profile cleanup failed: {status:#x}");
        }
        if clean && let Err(error) = self.journal.complete() {
            eprintln!("Compiler journal cleanup failed: {error}");
        }
    }
}
