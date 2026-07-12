//! Per-subprocess confinement for the render/transcode tools.
//!
//! Every external tool this crate spawns (ffmpeg, avifenc, cjxl, ffprobe,
//! blender) runs on untrusted, user-supplied bytes. A crafted input that
//! exploits a decoder/parser bug should not be able to reach beyond what the
//! tool legitimately needs: a couple of temp files and its own shared
//! libraries. This module applies that confinement at the single spawn choke
//! point ([`super::run_with_timeout`]).
//!
//! On **Linux** confinement is three layers, applied in a `pre_exec` hook that
//! runs in the forked child just before `execve`:
//!   1. a **landlock** ruleset — read-only access to the system lib dirs,
//!      read-write access to `temp_dir()` only, and ALL network denied;
//!   2. **rlimits** — address space, CPU time, process count, file size, and
//!      core dumps (0);
//!   3. an **environment scrub** — the child inherits only an allowlist, so
//!      `SAKKA_BAITAI_TOKEN` and every other secret is dropped.
//!
//! The ruleset is built in the PARENT (before `fork`) so the child-side hook
//! performs only async-signal-safe syscalls — see the SAFETY note on
//! `apply_os_confinement`.
//!
//! On **non-Linux** this is a deliberate no-op. Sakka's production target is
//! Linux (that is where a hostile upload could reach a decoder); other platforms
//! are development environments processing the operator's own trusted media, so
//! confining them would add unsafe FFI and maintenance for a threat that is not
//! present there. Combined with the [`SandboxMode`] default (Off off Linux),
//! local development is never blocked.
//!
//! The landlock crate usage here deliberately mirrors `engine/src/sandbox.rs`
//! (the proven whole-process ruleset in the `sakka` binary): same `ABI::V5` +
//! best-effort compatibility, same read-only directory set, same graceful
//! degradation on older kernels.

use std::io;
use std::process::Command;
use std::sync::OnceLock;

/// Re-exported from `sakka-content` (where [`MediaConfig`] embeds it — the
/// reverse crate dependency would be a cycle). Callers reach it as
/// `sakka_media::convert::confine::SandboxMode`.
///
/// [`MediaConfig`]: sakka_content::config::MediaConfig
pub use sakka_content::config::SandboxMode;

// ── Process-wide mode ───────────────────────────────────────────────────────
// Threading a mode through every convert fn would be noisy; instead it is set
// once at startup (server: from `MediaConfig`; worker: from `--sandbox`) and
// read here. Unset (e.g. in unit tests) falls back to `SandboxMode::default()`.

static SANDBOX_MODE: OnceLock<SandboxMode> = OnceLock::new();

/// Install the process-wide sandbox mode. First writer wins; call once at
/// startup, before anything can spawn an encoder.
pub fn set_sandbox_mode(mode: SandboxMode) {
    let _ = SANDBOX_MODE.set(mode);
}

/// The process-wide sandbox mode, or [`SandboxMode::default`] if unset.
pub fn sandbox_mode() -> SandboxMode {
    SANDBOX_MODE.get().copied().unwrap_or_default()
}

// ── Spec ────────────────────────────────────────────────────────────────────

/// Resource limits applied to a confined child via `setrlimit(2)`. Values are
/// deliberately generous — the goal is stopping true runaways (a memory bomb, a
/// fork bomb, a disk-filling output), not tight quotas.
#[derive(Debug, Clone, Copy)]
pub struct Rlimits {
    /// `RLIMIT_AS` — max virtual address space, bytes. Caps a memory bomb.
    pub as_bytes: u64,
    /// `RLIMIT_CPU` — max CPU-seconds. A backstop *secondary* to the wall-clock
    /// timeout in [`super::run_with_timeout`] (which is the primary bound); this
    /// catches a tool pegging the CPU if that timer were ever to fail.
    pub cpu_secs: u64,
    /// `RLIMIT_NPROC` — max processes/threads. NOTE: this is enforced **per real
    /// UID across the whole system**, not per-child, and threads count against
    /// it. Run the worker as a dedicated UID so a generous value still bounds a
    /// fork bomb without starving a legitimate many-threaded encode.
    pub nproc: u64,
    /// `RLIMIT_FSIZE` — max size of any single file the tool may create, bytes.
    /// Stops a crafted input from writing a disk-filling output.
    pub fsize_bytes: u64,
    /// `RLIMIT_CORE` — max core-dump size, bytes. Always 0: no core dumps (they
    /// leak memory contents to disk and can fill it).
    pub core_bytes: u64,
}

/// One tool's confinement footprint: the paths it may read, the paths it may
/// write, whether it needs the network (always false for these tools), the
/// environment-variable allowlist, and its rlimits.
#[derive(Debug, Clone)]
pub struct ConfineSpec {
    /// Read-only paths (system lib dirs, a few `/etc` + `/dev` + `/proc`
    /// entries). Non-existent paths are dropped at ruleset-build time.
    pub ro: Vec<std::path::PathBuf>,
    /// Read-write paths. For the clean tools this is exactly `temp_dir()`.
    pub rw: Vec<std::path::PathBuf>,
    /// Whether the tool needs network access. False for every render tool.
    pub net: bool,
    /// Environment-variable keys to keep; everything else is dropped.
    pub env: Vec<String>,
    /// Resource limits.
    pub rlimits: Rlimits,
}

/// Environment allowlist for the clean tools. Deliberately minimal:
/// - `PATH` — REQUIRED: after `env_clear()`, `std::process::Command` resolves
///   the program (and the dynamic linker searches) via this.
/// - locale vars — correct text handling.
/// - `TMPDIR` — the tool writes intermediates here; we grant `temp_dir()` RW, so
///   keeping the tool's view of it consistent avoids surprises.
/// - `TZ` — timezone (ffmpeg timestamps).
const CLEAN_ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "LC_NUMERIC",
    "LC_TIME",
    "LC_COLLATE",
    "LC_MONETARY",
    "LC_MESSAGES",
    "TMPDIR",
    "TZ",
];

/// Rlimits for the clean tools. Generous enough for a real ≤55 MiB media encode
/// while firmly capping a runaway. See [`Rlimits`] for the per-field rationale.
const CLEAN_RLIMITS: Rlimits = Rlimits {
    as_bytes: 8 * 1024 * 1024 * 1024, // 8 GiB virtual address space
    cpu_secs: 3600,                   // 1 CPU-hour backstop (wall-clock is primary)
    nproc: 512,                       // fork-bomb cap (per-UID — see Rlimits::nproc)
    fsize_bytes: 1024 * 1024 * 1024,  // 1 GiB max single output file
    core_bytes: 0,                    // no core dumps
};

/// The read-only directory set for the clean tools. Mirrors the RO set in
/// `engine/src/sandbox.rs` exactly: the dirs holding the tool binary, its shared
/// libraries, and the handful of `/etc` + `/dev` + `/proc` entries a normal libc
/// process reads. "No `/dev`" in the plan means no *broad* device access — only
/// the two specific harmless nodes the proven server sandbox also grants.
///
/// Known limitation (shared with `sandbox.rs`): a tool installed outside
/// `/usr`, `/lib`, `/lib64` (e.g. `/opt`) cannot be executed under an enforced
/// ruleset. Target distros are merged-`/usr`, so `/usr/bin/...` covers the
/// standard install locations.
fn ro_system_dirs() -> Vec<std::path::PathBuf> {
    [
        "/usr",
        "/lib",
        "/lib64",
        "/etc/ssl",
        "/etc/pki",
        "/etc/resolv.conf",
        "/etc/nsswitch.conf",
        "/etc/hosts",
        "/proc/self",
        "/dev/null",
        "/dev/urandom",
    ]
    .iter()
    .map(std::path::PathBuf::from)
    .collect()
}

/// The confinement spec for the clean-footprint tools: ffmpeg (transcode +
/// thumbnail), ffprobe, avifenc, cjxl. Read-only system libs, read-write
/// `temp_dir()` (resolved at runtime — NOT hardcoded `/tmp`), no network, a
/// scrubbed environment, and generous rlimits.
pub fn clean_tool_spec() -> ConfineSpec {
    ConfineSpec {
        ro: ro_system_dirs(),
        rw: vec![std::env::temp_dir()],
        net: false,
        env: CLEAN_ENV_ALLOWLIST.iter().map(|s| (*s).to_string()).collect(),
        rlimits: CLEAN_RLIMITS,
    }
}

// ── Fail-closed decision ────────────────────────────────────────────────────

/// What to do about confinement for one spawn, decided in the PARENT before
/// `fork` (landlock's child-side hook cannot report back).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConfineDecision {
    /// Proceed and apply confinement (or, in `Off` mode, apply nothing).
    Run,
    /// Proceed WITHOUT the landlock jail, after warning — best-effort on a
    /// kernel that lacks landlock. Resource limits + env scrub still apply.
    RunUnconfinedWarn,
    /// Refuse the job (fail closed): enforced mode on a kernel without landlock.
    Refuse,
}

/// The fail-closed decision matrix. Pure and platform-independent so it can be
/// unit-tested everywhere.
pub(crate) fn decide(mode: SandboxMode, landlock_available: bool) -> ConfineDecision {
    match mode {
        // Off never confines and never refuses.
        SandboxMode::Off => ConfineDecision::Run,
        // Enforced requires landlock; without it, refuse (fail closed).
        SandboxMode::Enforced => {
            if landlock_available {
                ConfineDecision::Run
            } else {
                ConfineDecision::Refuse
            }
        }
        // Best-effort confines when it can, else runs unconfined with a warning.
        SandboxMode::BestEffort => {
            if landlock_available {
                ConfineDecision::Run
            } else {
                ConfineDecision::RunUnconfinedWarn
            }
        }
    }
}

// ── Environment scrub ───────────────────────────────────────────────────────

/// Given a spec, return the allowlisted subset of the CURRENT process
/// environment — dropping everything not on the allowlist, especially
/// `SAKKA_*` and any token/secret. Pure over the process env via [`filter_env`].
pub fn env_allowlist(spec: &ConfineSpec) -> Vec<(String, String)> {
    filter_env(&spec.env, std::env::vars())
}

/// The pure core of [`env_allowlist`]: keep only `vars` whose key is in `allow`.
/// Injectable `vars` makes it unit-testable without mutating the global env.
fn filter_env<I>(allow: &[String], vars: I) -> Vec<(String, String)>
where
    I: IntoIterator<Item = (String, String)>,
{
    let allow: std::collections::HashSet<&str> = allow.iter().map(String::as_str).collect();
    vars.into_iter().filter(|(k, _)| allow.contains(k.as_str())).collect()
}

// ── Landlock availability probe (parent side) ───────────────────────────────

/// Whether the running kernel supports landlock (ABI >= 1). On non-Linux, false.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)] // FFI: non-destructive landlock_create_ruleset probe.
pub(crate) fn landlock_available() -> bool {
    // Ask the kernel which landlock ABI it supports WITHOUT creating a ruleset
    // or restricting this process: landlock_create_ruleset(NULL, 0,
    // LANDLOCK_CREATE_RULESET_VERSION) returns the ABI version (>=1), or -1 with
    // ENOSYS/EOPNOTSUPP when landlock is absent/disabled. The landlock crate's
    // own query (LandlockStatus::current) is private, so we make the same call.
    const LANDLOCK_CREATE_RULESET_VERSION: libc::c_ulong = 1;
    let abi = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<libc::c_void>(),
            0_usize,
            LANDLOCK_CREATE_RULESET_VERSION,
        )
    };
    abi >= 1
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn landlock_available() -> bool {
    false
}

// ── Applying confinement to a Command ───────────────────────────────────────

/// Apply confinement to `cmd` per the process-wide [`sandbox_mode`], deciding
/// fail-closed in the PARENT. Returns `Err` when the mode is `Enforced` but the
/// kernel cannot establish the jail — the caller ([`super::run_with_timeout`])
/// surfaces that so the job fails rather than running the untrusted tool open.
pub(crate) fn apply_confinement(cmd: &mut Command, spec: &ConfineSpec) -> io::Result<()> {
    let mode = sandbox_mode();
    if mode == SandboxMode::Off {
        // Unconfined — run exactly as an ordinary child (today's behaviour).
        return Ok(());
    }
    let available = landlock_available();
    match decide(mode, available) {
        ConfineDecision::Refuse => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "media sandbox is 'enforced' but this kernel cannot establish a \
             landlock ruleset — refusing to run the render tool unconfined \
             (set the media sandbox mode to 'best-effort' or 'off' to override: \
             [media].sandbox in sakka.toml, or the worker's --sandbox flag)",
        )),
        ConfineDecision::RunUnconfinedWarn => {
            warn_running_unconfined();
            // Resource limits + env scrub still apply (they need no landlock).
            apply_os_confinement(cmd, spec, false, false)
        }
        ConfineDecision::Run => {
            // Reachable with mode != Off only when landlock is available, so
            // attach the jail; fail closed for Enforced if the build fails.
            apply_os_confinement(cmd, spec, true, mode == SandboxMode::Enforced)
        }
    }
}

fn warn_running_unconfined() {
    eprintln!(
        "media sandbox: landlock unavailable — running the render tool in \
         best-effort mode (resource limits + scrubbed environment where \
         supported, but no landlock jail)"
    );
}

/// Linux confinement application: env scrub + a `pre_exec` hook that sets
/// rlimits and (when `want_landlock`) applies a pre-built landlock ruleset.
///
/// `want_landlock` requests the jail; `fail_closed` (Enforced) turns a
/// ruleset-build failure into an `Err` instead of a best-effort downgrade.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)] // FFI: CommandExt::pre_exec (no safe wrapper) + setrlimit(2).
fn apply_os_confinement(
    cmd: &mut Command,
    spec: &ConfineSpec,
    want_landlock: bool,
    fail_closed: bool,
) -> io::Result<()> {
    use std::os::unix::process::CommandExt;

    // ── Environment scrub ───────────────────────────────────────────────
    // Drop the whole inherited environment, then re-add ONLY the allowlist.
    // This is what keeps SAKKA_BAITAI_TOKEN and every other secret out of the
    // untrusted tool's environment.
    cmd.env_clear();
    for (k, v) in env_allowlist(spec) {
        cmd.env(k, v);
    }

    // ── Landlock ruleset, built in the PARENT (before fork) ─────────────
    let ruleset = if want_landlock {
        match build_ruleset(spec) {
            Some(rs) => Some(rs),
            None if fail_closed => {
                return Err(io::Error::other(
                    "media sandbox is 'enforced' but the landlock ruleset could \
                     not be built — refusing to run the render tool unconfined",
                ));
            }
            None => {
                warn_running_unconfined();
                None
            }
        }
    } else {
        None
    };

    let rlimits = spec.rlimits;
    let mut ruleset = ruleset; // moved into the FnMut; `.take()`n once in the child
    // SAFETY: `pre_exec` runs this closure in the forked child, between fork()
    // and execve(). It performs ONLY async-signal-safe work on the success path:
    // a handful of setrlimit(2) calls and one landlock_restrict_self(2) via a
    // ruleset FD that was fully constructed in the parent (no allocation after
    // fork). It touches no shared lock and calls no non-reentrant libc, so the
    // classic malloc-after-fork deadlock cannot occur.
    unsafe {
        cmd.pre_exec(move || {
            apply_rlimits(&rlimits)?;
            if let Some(rs) = ruleset.take() {
                rs.restrict_self()
                    .map_err(|e| io::Error::other(e.to_string()))?;
            }
            Ok(())
        });
    }
    Ok(())
}

/// Non-Linux: deliberately unconfined. Sakka runs in production on Linux, where
/// confinement (slice 1) applies; other platforms are dev environments handling
/// the operator's own trusted media, so a Windows/macOS confinement layer would
/// be maintenance for a threat that is not present. The env scrub is Linux-only
/// with it, so a Unix-oriented allowlist can't strip a platform-required var.
#[cfg(not(target_os = "linux"))]
fn apply_os_confinement(
    cmd: &mut Command,
    spec: &ConfineSpec,
    _want_landlock: bool,
    _fail_closed: bool,
) -> io::Result<()> {
    let _ = (cmd, spec);
    Ok(())
}

/// Build the landlock ruleset (in the parent). Mirrors `engine/src/sandbox.rs`.
/// Returns `None` (with a logged warning) if the build fails despite the kernel
/// advertising support.
#[cfg(target_os = "linux")]
fn build_ruleset(spec: &ConfineSpec) -> Option<landlock::RulesetCreated> {
    match try_build_ruleset(spec) {
        Ok(rs) => Some(rs),
        Err(e) => {
            eprintln!("media sandbox: failed to build landlock ruleset ({e})");
            None
        }
    }
}

#[cfg(target_os = "linux")]
fn try_build_ruleset(spec: &ConfineSpec) -> Result<landlock::RulesetCreated, landlock::RulesetError> {
    use landlock::{
        ABI, Access, AccessFs, AccessNet, Ruleset, RulesetAttr, RulesetCreatedAttr,
        path_beneath_rules,
    };

    // Mirror sandbox.rs: request the richest ABI and rely on landlock's default
    // best-effort compatibility to downgrade on older kernels (a 5.14 kernel
    // enforces the filesystem layer but silently drops the network layer). The
    // parent-side probe already guaranteed at least ABI v1 before we get here.
    let abi = ABI::V5;

    let ro: Vec<&std::path::Path> =
        spec.ro.iter().map(std::path::PathBuf::as_path).filter(|p| p.exists()).collect();
    let rw: Vec<&std::path::Path> =
        spec.rw.iter().map(std::path::PathBuf::as_path).filter(|p| p.exists()).collect();

    // Handle (deny-by-default) ALL filesystem AND network access, grant RO to the
    // system dirs and RW to temp, and add NO NetPort rules — so bind/connect are
    // fully denied. `spec.net` is always false for the clean tools.
    Ruleset::default()
        .handle_access(AccessFs::from_all(abi))?
        .handle_access(AccessNet::from_all(abi))?
        .create()?
        .add_rules(path_beneath_rules(ro, AccessFs::from_read(abi)))?
        .add_rules(path_beneath_rules(rw, AccessFs::from_all(abi)))
}

/// Apply the spec's rlimits to the current (child) process. Child-side: only
/// `setrlimit(2)` syscalls, no allocation.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)] // FFI: setrlimit(2).
fn apply_rlimits(r: &Rlimits) -> io::Result<()> {
    // Each RLIMIT_* constant already has the exact integer type this platform's
    // `setrlimit` expects (gnu vs musl differ), so no cast on the resource arg.
    macro_rules! set_limit {
        ($resource:expr, $value:expr) => {{
            let lim = libc::rlimit {
                rlim_cur: $value as libc::rlim_t,
                rlim_max: $value as libc::rlim_t,
            };
            if unsafe { libc::setrlimit($resource, &lim) } != 0 {
                return Err(io::Error::last_os_error());
            }
        }};
    }
    set_limit!(libc::RLIMIT_CORE, r.core_bytes);
    set_limit!(libc::RLIMIT_AS, r.as_bytes);
    set_limit!(libc::RLIMIT_CPU, r.cpu_secs);
    set_limit!(libc::RLIMIT_FSIZE, r.fsize_bytes);
    set_limit!(libc::RLIMIT_NPROC, r.nproc);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decide_matrix_is_fail_closed_for_enforced() {
        use SandboxMode::{BestEffort, Enforced, Off};
        // Off runs regardless of kernel support.
        assert_eq!(decide(Off, false), ConfineDecision::Run);
        assert_eq!(decide(Off, true), ConfineDecision::Run);
        // Enforced needs landlock; without it, REFUSE (fail closed).
        assert_eq!(decide(Enforced, true), ConfineDecision::Run);
        assert_eq!(decide(Enforced, false), ConfineDecision::Refuse);
        // Best-effort runs either way; warns when unconfined.
        assert_eq!(decide(BestEffort, true), ConfineDecision::Run);
        assert_eq!(decide(BestEffort, false), ConfineDecision::RunUnconfinedWarn);
    }

    #[test]
    fn env_allowlist_drops_secrets_keeps_allowlist() {
        let spec = clean_tool_spec();
        // A seeded environment: allowlisted vars + a worker token + cloud secret
        // + arbitrary noise. Injected (not the global env) to stay non-racy.
        let seeded = vec![
            ("PATH".to_string(), "/usr/bin".to_string()),
            ("LANG".to_string(), "C.UTF-8".to_string()),
            ("SAKKA_BAITAI_TOKEN".to_string(), "super-secret".to_string()),
            ("SAKKA_URL".to_string(), "http://x".to_string()),
            ("AWS_SECRET_ACCESS_KEY".to_string(), "leak".to_string()),
            ("RANDOM_NOISE".to_string(), "x".to_string()),
        ];
        let kept = filter_env(&spec.env, seeded);
        let keys: std::collections::HashSet<&str> = kept.iter().map(|(k, _)| k.as_str()).collect();
        assert!(keys.contains("PATH"), "PATH must survive (program + linker resolution)");
        assert!(keys.contains("LANG"), "locale must survive");
        assert!(!keys.contains("SAKKA_BAITAI_TOKEN"), "the worker token must be scrubbed");
        assert!(!keys.contains("SAKKA_URL"), "SAKKA_* must be scrubbed");
        assert!(!keys.contains("AWS_SECRET_ACCESS_KEY"), "cloud secrets must be scrubbed");
        assert!(!keys.contains("RANDOM_NOISE"), "non-allowlisted vars must be dropped");
    }

    #[test]
    fn env_allowlist_public_never_leaks_non_allowlisted() {
        // The public wrapper reads the real process env; whatever it returns must
        // be a subset of the allowlist.
        let spec = clean_tool_spec();
        for (k, _) in env_allowlist(&spec) {
            assert!(spec.env.contains(&k), "public env_allowlist leaked non-allowlisted key {k}");
        }
    }

    #[test]
    fn clean_tool_spec_is_network_denied_and_temp_only_rw() {
        let spec = clean_tool_spec();
        assert!(!spec.net, "render tools never need network");
        assert!(
            spec.rw.contains(&std::env::temp_dir()),
            "temp_dir must be writable (input/output live there)"
        );
        assert!(
            !spec.rw.iter().any(|p| p == std::path::Path::new("/")),
            "must never grant the whole root RW"
        );
        assert_eq!(spec.rlimits.core_bytes, 0, "core dumps disabled");
        assert!(spec.rlimits.as_bytes > 0, "address-space cap set");
    }

    /// The REAL confinement proof: a child confined to a single writable
    /// directory can read a file INSIDE it but is DENIED a file OUTSIDE it.
    /// Compiles on every platform; runs only on Linux, and self-skips when the
    /// kernel has no landlock (matching sandbox.rs's stance).
    #[cfg(target_os = "linux")]
    #[test]
    fn landlock_jail_denies_reads_outside_granted_dirs() {
        if !landlock_available() {
            eprintln!("skipping landlock jail test: kernel has no landlock support");
            return;
        }

        let base = std::env::temp_dir();
        let id: u64 = rand::random();
        let jail = base.join(format!("sakka_jail_{id}"));
        std::fs::create_dir_all(&jail).unwrap();
        let inside = jail.join("inside.txt");
        std::fs::write(&inside, b"inside-ok").unwrap();
        // OUTSIDE the jail: a sibling directly under temp_dir(), which the spec
        // below does NOT grant (only `jail` is granted, not its parent).
        let outside = base.join(format!("sakka_out_{id}.txt"));
        std::fs::write(&outside, b"outside-secret").unwrap();

        // Custom spec: system dirs RO (so `cat` can exec + load libc) and ONLY
        // `jail` as RW — deliberately NOT all of temp_dir().
        let spec = ConfineSpec {
            ro: ro_system_dirs(),
            rw: vec![jail.clone()],
            net: false,
            env: CLEAN_ENV_ALLOWLIST.iter().map(|s| (*s).to_string()).collect(),
            rlimits: CLEAN_RLIMITS,
        };

        let run_cat = |target: &std::path::Path| -> Option<std::process::ExitStatus> {
            let mut cmd = Command::new("cat");
            cmd.arg(target)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            // Apply confinement directly, WITH landlock, bypassing the global mode.
            if apply_os_confinement(&mut cmd, &spec, true, true).is_err() {
                return None;
            }
            cmd.status().ok()
        };

        let inside_status = run_cat(&inside);
        let outside_status = run_cat(&outside);

        let _ = std::fs::remove_file(&inside);
        let _ = std::fs::remove_file(&outside);
        let _ = std::fs::remove_dir_all(&jail);

        // If confined `cat` couldn't run at all (both None — e.g. a non-merged-usr
        // layout where /bin/cat isn't under a granted dir), skip rather than make
        // a false claim. The meaningful signal is the inside/outside contrast.
        match (inside_status, outside_status) {
            (Some(inside), Some(outside)) => {
                assert!(
                    inside.success(),
                    "confined `cat` must READ a file inside the granted dir"
                );
                assert!(
                    !outside.success(),
                    "confined `cat` must be DENIED a file outside the granted dir \
                     (landlock jail breach!)"
                );
            }
            _ => {
                eprintln!(
                    "skipping landlock jail assertions: confined `cat` did not run \
                     (environment-specific)"
                );
            }
        }
    }
}
