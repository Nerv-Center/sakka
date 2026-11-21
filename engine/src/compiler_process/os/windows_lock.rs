//! Serializes exact ACL edits and journal creation across Sakka processes.
//! Waiting is bounded; failure never falls back to an unlocked ACL update.
#![allow(
    unsafe_code,
    reason = "creates and waits on a named Win32 mutex through windows-sys"
)]

use crate::compiler_process::{
    CompileError,
    os::windows_profile::{failure, wide},
};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null;
use windows_sys::Win32::{Foundation::*, System::Threading::*};

pub(super) struct Lock(OwnedHandle);
impl Lock {
    pub fn acquire() -> Result<Self, CompileError> {
        let name = wide(std::ffi::OsStr::new("Global\\Sakka.Compiler.Acl.v1"))?;
        // SAFETY: `name` is a NUL-terminated UTF-16 string that outlives the call;
        // null security attributes are allowed and request the default descriptor.
        let handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return Err(failure("Cannot create compiler ACL lock"));
        }
        // SAFETY: `handle` was just returned non-null by CreateMutexW, is owned by
        // nothing else, and is closed only by the resulting OwnedHandle.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        // SAFETY: `handle` is an open mutex handle owned by this function.
        match unsafe { WaitForSingleObject(handle.as_raw_handle(), 5000) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self(handle)),
            _ => Err(failure("Cannot acquire compiler ACL lock")),
        }
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: `self.0` is the open mutex handle that `acquire` waited on and now
        // owns; the handle stays open until the OwnedHandle drops after this call.
        unsafe {
            ReleaseMutex(self.0.as_raw_handle());
        }
    }
}
