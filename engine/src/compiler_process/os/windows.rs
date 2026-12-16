//! LPAC workers start suspended, join a bounded job, then resume.
//! Only their three pipe handles are inherited; dropping the job kills the child.
#![allow(
    unsafe_code,
    reason = "creates pipes, job objects and suspended processes through the Win32 API in windows-sys"
)]

use crate::compiler_process::os::{
    windows_journal,
    windows_profile::{Profile, failure, wide},
};
use crate::compiler_process::{CompileError, os::LaunchSpec, process::ProcessObservation};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{Read, Write};
use std::mem::size_of;
use std::os::windows::{
    ffi::OsStrExt,
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::{
    Foundation::*,
    Security::*,
    System::{JobObjects::*, Pipes::CreatePipe, Threading::*},
};

pub(crate) struct OwnedProcess {
    process: OwnedHandle,
    job: OwnedHandle,
    stdin: Option<File>,
    stdout: Option<File>,
    stderr: Option<File>,
    cpu_limit: Duration,
    cpu_limit_exceeded: bool,
    // Last: grants remain until the process and owned handles are closed.
    _profile: Profile,
}

impl OwnedProcess {
    #[cfg_attr(
        not(any(feature = "serve", test)),
        allow(
            dead_code,
            reason = "without serve, only the compiler_probe example calls it"
        )
    )]
    pub fn id(&self) -> u32 {
        // SAFETY: `self.process` owns an open process handle for as long as `self`.
        unsafe { GetProcessId(self.process.as_raw_handle()) }
    }
    #[cfg_attr(
        not(any(feature = "serve", test)),
        allow(
            dead_code,
            reason = "without serve, only the compiler_probe example calls it"
        )
    )]
    pub fn workspace(&self) -> &std::path::Path {
        &self._profile.directory
    }
    pub fn take_stdin(&mut self) -> Result<Box<dyn Write + Send>, CompileError> {
        self.stdin
            .take()
            .map(|file| Box::new(file) as _)
            .ok_or_else(|| failure("Compiler stdin already taken"))
    }
    pub fn take_stdout(&mut self) -> Result<Box<dyn Read + Send>, CompileError> {
        self.stdout
            .take()
            .map(|file| Box::new(file) as _)
            .ok_or_else(|| failure("Compiler stdout already taken"))
    }
    pub fn take_stderr(&mut self) -> Result<Box<dyn Read + Send>, CompileError> {
        self.stderr
            .take()
            .map(|file| Box::new(file) as _)
            .ok_or_else(|| failure("Compiler stderr already taken"))
    }
    /// Enforce total kernel + user CPU time and report current process state.
    /// The job's user-time limit remains a kernel-enforced backstop.
    pub fn poll(&mut self) -> Result<ProcessObservation, CompileError> {
        let observation = self.inspect()?;
        if !observation.exited && observation.cpu_time >= self.cpu_limit {
            self.cpu_limit_exceeded = true;
            self.terminate_and_reap()?;
            return self.inspect();
        }
        Ok(observation)
    }
    fn inspect(&self) -> Result<ProcessObservation, CompileError> {
        let handle = self.process.as_raw_handle();
        // SAFETY: `handle` is borrowed from `self.process`, which keeps it open.
        let wait = unsafe { WaitForSingleObject(handle, 0) };
        if wait != WAIT_OBJECT_0 && wait != WAIT_TIMEOUT {
            return Err(failure("Cannot observe compiler"));
        }
        let exited = wait == WAIT_OBJECT_0;
        let mut exit_code = 0;
        // SAFETY: `handle` is open (owned by `self.process`); `exit_code` is a
        // valid out-pointer.
        if exited && unsafe { GetExitCodeProcess(handle, &raw mut exit_code) } == 0 {
            return Err(failure("Cannot read compiler exit status"));
        }
        let (mut created, mut ended, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        // SAFETY: `handle` is open (owned by `self.process`); the four FILETIME
        // out-pointers are valid, initialised locals.
        if unsafe {
            GetProcessTimes(
                handle,
                &raw mut created,
                &raw mut ended,
                &raw mut kernel,
                &raw mut user,
            )
        } == 0
        {
            return Err(failure("Cannot read compiler CPU usage"));
        }
        let ticks =
            |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
        Ok(ProcessObservation {
            exited,
            exit_code: exited.then_some(exit_code as i32),
            cpu_time: Duration::from_nanos(
                ticks(kernel)
                    .saturating_add(ticks(user))
                    .saturating_mul(100),
            ),
            cpu_limit_exceeded: self.cpu_limit_exceeded,
        })
    }
    pub fn terminate_and_reap(&mut self) -> Result<(), CompileError> {
        // SAFETY: `self.process` and `self.job` own open process and job handles
        // for as long as `self`; both calls only use the handles.
        if unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } != WAIT_OBJECT_0
            // SAFETY: same as above; `self.job` is an open job object handle.
            && unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) } == 0
        {
            return Err(failure("Cannot terminate compiler job"));
        }
        // Retain ownership until death is confirmed, before recycling capacity.
        // SAFETY: `self.process` owns an open process handle for as long as `self`.
        if unsafe { WaitForSingleObject(self.process.as_raw_handle(), INFINITE) } != WAIT_OBJECT_0 {
            return Err(failure("Cannot reap compiler process"));
        }
        Ok(())
    }
}

impl Drop for OwnedProcess {
    fn drop(&mut self) {
        if let Err(error) = self.terminate_and_reap() {
            eprintln!("Compiler cleanup failed: {error}");
            std::process::abort();
        }
    }
}

/// Take ownership of a handle a Win32 call returned, or fail with `operation`
/// when it is null or `INVALID_HANDLE_VALUE`.
///
/// # Safety
///
/// `handle` must be null, `INVALID_HANDLE_VALUE`, or an open handle that
/// nothing else owns or closes.
unsafe fn owned(handle: HANDLE, operation: &str) -> Result<OwnedHandle, CompileError> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(failure(operation));
    }
    // SAFETY: null and INVALID_HANDLE_VALUE were rejected above, so by this
    // function's contract `handle` is open and owned by nothing else.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

fn pipe(parent_reads: bool) -> Result<(File, OwnedHandle), CompileError> {
    let security = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let (mut read, mut write) = (null_mut(), null_mut());
    // SAFETY: `read` and `write` are valid out-pointers; `security` is a fully
    // initialised SECURITY_ATTRIBUTES with a correct `nLength`, alive for the call.
    if unsafe { CreatePipe(&raw mut read, &raw mut write, &raw const security, 0) } == 0 {
        return Err(failure("Cannot create compiler pipe"));
    }
    // SAFETY: CreatePipe succeeded, so `read` and `write` are two new pipe
    // handles that nothing else owns.
    let read = unsafe { owned(read, "Invalid read pipe") }?;
    // SAFETY: as above.
    let write = unsafe { owned(write, "Invalid write pipe") }?;
    let (parent, child) = if parent_reads {
        (read, write)
    } else {
        (write, read)
    };
    // SAFETY: `parent` owns an open pipe handle that stays open for the call.
    if unsafe { SetHandleInformation(parent.as_raw_handle(), HANDLE_FLAG_INHERIT, 0) } == 0 {
        return Err(failure("Cannot restrict pipe inheritance"));
    }
    Ok((File::from(parent), child))
}

struct Attributes<'a>(Vec<usize>, std::marker::PhantomData<&'a ()>);
impl<'a> Attributes<'a> {
    fn new() -> Result<Self, CompileError> {
        let mut bytes = 0;
        // SAFETY: a null list with a valid `bytes` out-pointer is the documented
        // way to query the required size; nothing is written to the list.
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), 3, 0, &raw mut bytes);
        }
        if bytes == 0 {
            return Err(failure("Cannot size process attributes"));
        }
        let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        // SAFETY: `storage` is a usize-aligned buffer of at least `bytes` bytes, as
        // the sizing call requested for 3 attributes, and `bytes` holds that size.
        if unsafe {
            InitializeProcThreadAttributeList(storage.as_mut_ptr().cast(), 3, 0, &raw mut bytes)
        } == 0
        {
            return Err(failure("Cannot initialize process attributes"));
        }
        Ok(Self(storage, std::marker::PhantomData))
    }
    fn pointer(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.0.as_mut_ptr().cast()
    }
    fn set<T>(&mut self, attribute: usize, value: &'a T) -> Result<(), CompileError> {
        // SAFETY: the list was initialised in `new`; `value` points to `size_of::<T>()`
        // readable bytes and is borrowed for `'a`, so it outlives the list (the
        // caller retains every value until after CreateProcessW).
        if unsafe {
            UpdateProcThreadAttribute(
                self.pointer(),
                0,
                attribute,
                (value as *const T).cast(),
                size_of::<T>(),
                null_mut(),
                null(),
            )
        } == 0
        {
            return Err(failure("Cannot restrict compiler process attributes"));
        }
        Ok(())
    }
}
impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: `Attributes` exists only after InitializeProcThreadAttributeList
        // succeeded on this storage, and the list is deleted once, before it is freed.
        unsafe {
            DeleteProcThreadAttributeList(self.pointer());
        }
    }
}

fn command_line(image: &OsStr, args: &[OsString]) -> Result<Vec<u16>, CompileError> {
    let mut result = Vec::new();
    for argument in std::iter::once(image).chain(args.iter().map(OsString::as_os_str)) {
        if !result.is_empty() {
            result.push(u16::from(b' '));
        }
        result.push(u16::from(b'"'));
        let mut slashes = 0;
        for unit in argument.encode_wide() {
            if unit == 0 {
                return Err(CompileError::IsolationUnavailable(
                    "NUL in compiler argument".into(),
                ));
            }
            if unit == u16::from(b'\\') {
                slashes += 1;
                continue;
            }
            let count = if unit == u16::from(b'"') {
                slashes * 2 + 1
            } else {
                slashes
            };
            result.extend(std::iter::repeat_n(u16::from(b'\\'), count));
            slashes = 0;
            result.push(unit);
        }
        result.extend(std::iter::repeat_n(u16::from(b'\\'), slashes * 2));
        result.push(u16::from(b'"'));
    }
    result.push(0);
    Ok(result)
}

fn environment(
    profile: &Profile,
    policy: crate::compiler_process::ProcessPolicy,
) -> Result<Vec<u16>, CompileError> {
    // No parent PATH, database URL, proxy settings, tokens or profile variables.
    let root = std::env::var_os("SystemRoot")
        .ok_or_else(|| CompileError::IsolationUnavailable("SystemRoot unavailable".into()))?;
    // CreateProcess resolves the AppContainer profile through LOCALAPPDATA.
    // The path is derived from Windows' profile lookup, not copied wholesale
    // from the parent's environment; it grants no filesystem permission.
    let local = profile
        .directory
        .parent()
        .and_then(|path| path.parent())
        .ok_or_else(|| {
            CompileError::IsolationUnavailable("Invalid AppContainer storage path".into())
        })?
        .as_os_str()
        .to_owned();
    let mut result = Vec::new();
    for (key, value) in [
        ("LOCALAPPDATA", local),
        ("SystemRoot", root),
        ("TEMP", profile.directory.as_os_str().to_owned()),
        ("TMP", profile.directory.as_os_str().to_owned()),
    ] {
        let mut entry = OsString::from(key);
        entry.push("=");
        entry.push(value);
        result.extend(wide(&entry)?);
    }
    if policy.is_language_server() {
        for (key, value) in crate::compiler_process::os::LSP_ENVIRONMENT {
            result.extend(wide(OsStr::new(&format!("{key}={value}")))?);
        }
    }
    result.push(0);
    Ok(result)
}

pub(crate) fn spawn(spec: LaunchSpec) -> Result<OwnedProcess, CompileError> {
    spawn_with_journal(spec, &windows_journal::default_root()?)
}

/// Like [`spawn`], but keeps the crash-recovery record in `journal_root`.
/// Tests pass a folder of their own so concurrent launches elsewhere on the
/// machine neither change what they count nor reclaim their records.
pub(crate) fn spawn_with_journal(
    spec: LaunchSpec,
    journal_root: &Path,
) -> Result<OwnedProcess, CompileError> {
    let image = spec
        .executable
        .canonicalize()
        .map_err(|_| failure("Compiler image unavailable"))?;
    let mut profile = Profile::create(journal_root)?;
    profile.grant(&image, true)?;
    for path in &spec.runtime_reads {
        profile.grant(
            &path
                .canonicalize()
                .map_err(|_| failure("Runtime read unavailable"))?,
            false,
        )?;
    }
    let environment = environment(&profile, spec.policy)?;
    let cwd = wide(profile.directory.as_os_str())?;
    let image_wide = wide(image.as_os_str())?;
    let mut command = command_line(image.as_os_str(), &spec.args)?;
    let (stdin, child_in) = pipe(false)?;
    let (stdout, child_out) = pipe(true)?;
    let (stderr, child_err) = pipe(true)?;
    let handles = [
        child_in.as_raw_handle(),
        child_out.as_raw_handle(),
        child_err.as_raw_handle(),
    ];
    let capabilities = SECURITY_CAPABILITIES {
        AppContainerSid: profile.sid(),
        Capabilities: null_mut(),
        CapabilityCount: 0,
        Reserved: 0,
    };
    let opt_out: u32 = 1; // PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT
    #[cfg(test)]
    let opt_out = if matches!(
        spec.policy,
        crate::compiler_process::ProcessPolicy::AppContainerProbe
    ) {
        0
    } else {
        opt_out
    };
    let mut attributes = Attributes::new()?;
    attributes.set(
        PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
        &capabilities,
    )?;
    attributes.set(
        PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY as usize,
        &opt_out,
    )?;
    attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize, &handles)?;
    // SAFETY: null attributes and a null name create an unnamed job object
    // with the default security descriptor.
    let job = unsafe { CreateJobObjectW(null(), null()) };
    // SAFETY: CreateJobObjectW returns null on failure, otherwise a new job
    // handle that nothing else owns.
    let job = unsafe { owned(job, "Cannot create compiler job") }?;
    let limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
        BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
            LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
                | JOB_OBJECT_LIMIT_PROCESS_MEMORY
                | JOB_OBJECT_LIMIT_JOB_MEMORY
                | JOB_OBJECT_LIMIT_PROCESS_TIME
                | JOB_OBJECT_LIMIT_JOB_TIME
                | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
            ActiveProcessLimit: 1,
            PerProcessUserTimeLimit: i64::try_from(
                spec.limits.cpu_seconds.saturating_mul(10_000_000),
            )
            .map_err(|_| failure("CPU limit overflow"))?,
            PerJobUserTimeLimit: i64::try_from(spec.limits.cpu_seconds.saturating_mul(10_000_000))
                .map_err(|_| failure("CPU limit overflow"))?,
            ..Default::default()
        },
        ProcessMemoryLimit: usize::try_from(spec.limits.memory_bytes)
            .map_err(|_| failure("Memory limit overflow"))?,
        JobMemoryLimit: usize::try_from(spec.limits.memory_bytes)
            .map_err(|_| failure("Memory limit overflow"))?,
        ..Default::default()
    };
    // SAFETY: `job` is an open job handle; the pointer and length both describe
    // `limits`, the JOBOBJECT_EXTENDED_LIMIT_INFORMATION this class expects.
    if unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )
    } == 0
    {
        return Err(failure("Cannot set compiler resource limits"));
    }
    let startup = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: size_of::<STARTUPINFOEXW>() as u32,
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: handles[0],
            hStdOutput: handles[1],
            hStdError: handles[2],
            ..Default::default()
        },
        lpAttributeList: attributes.pointer(),
    };
    let mut information = PROCESS_INFORMATION::default();
    let flags = CREATE_SUSPENDED
        | CREATE_UNICODE_ENVIRONMENT
        | CREATE_NO_WINDOW
        | EXTENDED_STARTUPINFO_PRESENT;
    // SAFETY: image, cwd and the mutable command line are NUL-terminated UTF-16
    // buffers; `environment` is a double-NUL-terminated UTF-16 block, matching
    // CREATE_UNICODE_ENVIRONMENT; `startup` is a STARTUPINFOEXW whose attribute
    // list, handles and the values they reference all outlive this call;
    // `information` is a valid out-struct.
    if unsafe {
        CreateProcessW(
            image_wide.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            1,
            flags,
            environment.as_ptr().cast(),
            cwd.as_ptr(),
            &raw const startup.StartupInfo,
            &raw mut information,
        )
    } == 0
    {
        return Err(failure("Cannot create isolated compiler"));
    }
    // SAFETY: CreateProcessW succeeded, so `information` holds new process and
    // thread handles that nothing else owns.
    let process = unsafe { owned(information.hProcess, "Invalid process handle") }?;
    // SAFETY: as above.
    let thread = unsafe { owned(information.hThread, "Invalid thread handle") }?;
    // SAFETY: `job` and `process` own open job and process handles.
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), process.as_raw_handle()) } == 0 {
        let error = failure("Cannot assign compiler job");
        // SAFETY: `process` owns an open process handle until it drops after return.
        unsafe {
            TerminateProcess(process.as_raw_handle(), 1);
            WaitForSingleObject(process.as_raw_handle(), INFINITE);
        }
        return Err(error);
    }
    let child = OwnedProcess {
        process,
        job,
        stdin: Some(stdin),
        stdout: Some(stdout),
        stderr: Some(stderr),
        cpu_limit: Duration::from_secs(spec.limits.cpu_seconds),
        cpu_limit_exceeded: false,
        _profile: profile,
    };
    // SAFETY: `thread` owns the open primary-thread handle CreateProcessW returned.
    if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
        return Err(failure("Cannot resume isolated compiler"));
    }
    Ok(child)
}
