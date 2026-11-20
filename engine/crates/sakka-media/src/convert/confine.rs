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
    /// Environment variables to SET explicitly on the child, applied AFTER the
    /// allowlist filter (so they always win over an inherited value). Used to
    /// point a tool at per-job writable locations — e.g. blender's
    /// `XDG_CACHE_HOME` → the per-job fontconfig cache dir — because the jail
    /// grants no `$HOME` and the parent's own value must never leak through.
    /// Empty for the clean tools.
    pub env_set: Vec<(String, String)>,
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
/// process reads. No broad device access: only `/dev/null` and `/dev/urandom`,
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
        env: CLEAN_ENV_ALLOWLIST
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        env_set: Vec::new(),
        rlimits: CLEAN_RLIMITS,
    }
}

// ── Blender spec ────────────────────────────────────────────────────────────
// Blender is the widest-footprint tool AND the top threat: a `.blend` is
// executable content (drivers, embedded scripts), so a hostile scene is the
// closest thing to attacker-supplied code the render pipeline runs. Its spec
// is the clean spec PLUS the minimum blender needs to start headless:
//
//   RO  its versioned resource dir (bundled python runtime, `scripts/addons`,
//       `datafiles/fonts`) — discovered at runtime from the resolved binary;
//       blender will not start without it. Plus `/etc/fonts` (fontconfig's
//       config tree) and the system font cache (`/var/cache/fontconfig`, a
//       harmless read-only reuse that spares every job a full font re-scan).
//   RW  `temp_dir()` (input/output files, blender's own session temp) PLUS a
//       per-job cache dir; `XDG_CACHE_HOME`/`HOME` are forced there so
//       fontconfig has a writable cache without granting the real `$HOME`.
//
// CPU-only posture (locked decision): NO device nodes beyond the clean spec's
// `/dev/null` + `/dev/urandom` — no `/dev/dri`, no `/dev/nvidia*`. GPU render
// of untrusted scenes is out of scope. `--factory-startup` (added alongside
// `--disable-autoexec` in `blender.rs`) keeps blender from wanting
// `$HOME/.config/blender` in the first place.

/// Extra environment keys blender may inherit on top of
/// [`CLEAN_ENV_ALLOWLIST`]: only `BLENDER_SYSTEM_RESOURCES`, blender's own
/// top-priority resource override. Discovery honors it (see
/// [`discover_blender_ro_grants`]), so the child must see the same value or
/// the grant and blender's search would disagree. Deliberately nothing else —
/// no `PYTHONPATH`/`PYTHONHOME` (the bundled python must resolve itself), no
/// `XDG_*` pass-through (`XDG_CACHE_HOME` is force-SET per job instead).
const BLENDER_ENV_EXTRA: &[&str] = &["BLENDER_SYSTEM_RESOURCES"];

/// Rlimits for blender. Same posture as [`CLEAN_RLIMITS`] — stop true
/// runaways, not tight quotas — with two raises for blender's legitimately
/// larger appetite:
///
/// - `as_bytes` 32 GiB (4× the clean tools): a CPU render maps far more than
///   an encode — the bundled python runtime, BVH builds, unpacked textures,
///   render tiles — and `RLIMIT_AS` counts *address space* (reservations, not
///   resident memory), which Cycles overcommits freely. 32 GiB still firmly
///   bounds a decompression/memory bomb.
/// - `cpu_secs` 259 200 (72 CPU-hours): `RLIMIT_CPU` counts CPU time across
///   ALL threads, and a render legitimately saturates every core — a full-tilt
///   render hitting the 1800 s wall timeout on a 144-thread host burns exactly
///   72 CPU-hours. Any lower and this backstop could kill a legitimate render
///   BEFORE the wall-clock timeout (the primary bound, in
///   [`super::run_with_timeout`]); it exists to stop an orphaned runaway if
///   the supervising worker ever dies with the wall timer.
const BLENDER_RLIMITS: Rlimits = Rlimits {
    as_bytes: 32 * 1024 * 1024 * 1024, // 32 GiB virtual address space
    cpu_secs: 259_200,                 // 72 CPU-hours (1800 s wall × 144 threads)
    nproc: 512,                        // as the clean tools (per-UID, see Rlimits::nproc)
    fsize_bytes: 1024 * 1024 * 1024,   // 1 GiB max single output file
    core_bytes: 0,                     // no core dumps
};

/// `true` when `name` matches blender's versioned-resource-dir naming:
/// exactly `<major>.<minor>` (e.g. `4.2`, `3.6` — never three components).
fn looks_like_version_dir(name: &str) -> bool {
    let Some((major, minor)) = name.split_once('.') else {
        return false;
    };
    let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    all_digits(major) && all_digits(minor)
}

/// Search `root` for blender versioned resource dirs: subdirectories named
/// `<major.minor>` that actually hold blender content (a `scripts/` or
/// `datafiles/` subdir — a version-shaped name alone is not enough, or we
/// would jail blender WITHOUT its real resources and it would fail to start).
/// Returns all matches, sorted (normally exactly one; a multi-version install
/// grants each — read-only blender data, harmless).
fn versioned_resource_dirs(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<std::path::PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_str()
                .map(looks_like_version_dir)
                .unwrap_or(false)
        })
        .map(|e| e.path())
        .filter(|p| p.join("scripts").is_dir() || p.join("datafiles").is_dir())
        .collect();
    found.sort();
    found
}

/// Locate the extra RO grants a resolved blender binary needs, probing
/// blender's own resource-search convention:
///
///   1. `<bindir>/<major.minor>/` — portable install (the blender.org
///      tarball): resources sit alongside the executable;
///   2. `<bindir>/../share/blender/<major.minor>/` — system install
///      (`/usr/bin/blender` → `/usr/share/blender/4.2`).
///
/// Both are probed for the binary AS RESOLVED and for its symlink-followed
/// location (distros often symlink `/usr/bin/blender` to the real install;
/// the resources sit beside the real binary).
///
/// On success the grants are the matching version dir(s) PLUS the containing
/// bin dir: for a portable/`/opt` install the binary and its bundled `lib/`
/// live outside the base RO set (`/usr`, `/lib`, `/lib64`), so without its
/// own dir the jailed child could not even exec; for `/usr/bin` installs that
/// extra grant is a no-op subset of the already-granted `/usr`.
///
/// `None` = layout not recognised → the caller fails closed in enforced mode.
fn blender_resource_grants_for(bin: &std::path::Path) -> Option<Vec<std::path::PathBuf>> {
    // The as-given location first, then the canonical (symlink-followed) one.
    let mut bin_dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Some(d) = bin.parent() {
        bin_dirs.push(d.to_path_buf());
    }
    if let Ok(real) = std::fs::canonicalize(bin)
        && let Some(d) = real.parent()
        && !bin_dirs.iter().any(|b| b == d)
    {
        bin_dirs.push(d.to_path_buf());
    }
    for bin_dir in bin_dirs {
        // Portable layout: version dir alongside the binary.
        let portable = versioned_resource_dirs(&bin_dir);
        if !portable.is_empty() {
            let mut grants = portable;
            grants.push(bin_dir);
            return Some(grants);
        }
        // System layout: <prefix>/share/blender/<major.minor>.
        if let Some(prefix) = bin_dir.parent() {
            let system = versioned_resource_dirs(&prefix.join("share").join("blender"));
            if !system.is_empty() {
                let mut grants = system;
                grants.push(bin_dir);
                return Some(grants);
            }
        }
    }
    None
}

/// Resolve the `blender` binary the way `Command::new("blender")` will: first
/// match walking `PATH` (plus `blender.exe` on Windows). `None` = not on PATH.
fn resolve_blender_binary() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    const CANDIDATES: &[&str] = &["blender.exe", "blender"];
    #[cfg(not(windows))]
    const CANDIDATES: &[&str] = &["blender"];
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|d| !d.as_os_str().is_empty())
        .flat_map(|d| CANDIDATES.iter().map(move |c| d.join(c)))
        .find(|p| p.is_file())
}

/// Runtime discovery of blender's extra RO grants.
///
/// Honors `BLENDER_SYSTEM_RESOURCES` first (blender's own top-priority
/// override — the operator's escape hatch for layouts the probe does not
/// recognise; the variable is also on blender's env allowlist so the child
/// sees the same dir we granted). An override that is set but not a directory
/// is a misconfiguration and fails discovery rather than being masked by
/// probing. Otherwise resolves the binary on PATH and probes the conventional
/// locations ([`blender_resource_grants_for`]).
pub(crate) fn discover_blender_ro_grants() -> Option<Vec<std::path::PathBuf>> {
    if let Some(overridden) = std::env::var_os("BLENDER_SYSTEM_RESOURCES") {
        let dir = std::path::PathBuf::from(overridden);
        if dir.is_dir() {
            let mut grants = vec![dir];
            // Still grant the bin dir (portable installs need it to exec).
            if let Some(bin_dir) =
                resolve_blender_binary().and_then(|b| b.parent().map(std::path::Path::to_path_buf))
            {
                grants.push(bin_dir);
            }
            return Some(grants);
        }
        eprintln!(
            "media sandbox: BLENDER_SYSTEM_RESOURCES is set but is not a directory — \
             blender resource discovery failed"
        );
        return None;
    }
    blender_resource_grants_for(&resolve_blender_binary()?)
}

/// Assemble blender's [`ConfineSpec`] from the discovered RO grants and the
/// per-job fontconfig cache dir. The cache dir must exist by spawn time; the
/// caller ([`super::blender::render`]) creates it under temp and removes it
/// with the job's other temp files.
pub(crate) fn blender_spec_with(
    resource_ro: Vec<std::path::PathBuf>,
    fontconfig_cache: &std::path::Path,
) -> ConfineSpec {
    let mut ro = ro_system_dirs();
    ro.extend(resource_ro);
    // Fontconfig's config tree; the fonts themselves live under /usr (already
    // RO) or in blender's own datafiles (granted above).
    ro.push(std::path::PathBuf::from("/etc/fonts"));
    // The SYSTEM font cache: read-only reuse spares every job a full font
    // re-scan; per-job cache WRITES go to the temp cache dir below, never here.
    ro.push(std::path::PathBuf::from("/var/cache/fontconfig"));

    let cache_str = fontconfig_cache.to_string_lossy().into_owned();
    ConfineSpec {
        ro,
        rw: vec![std::env::temp_dir(), fontconfig_cache.to_path_buf()],
        net: false,
        env: CLEAN_ENV_ALLOWLIST
            .iter()
            .chain(BLENDER_ENV_EXTRA)
            .map(|s| (*s).to_string())
            .collect(),
        // The jail grants no $HOME. XDG_CACHE_HOME gives fontconfig (and
        // blender's own cache paths) a writable home; HOME itself points at the
        // same per-job dir so any stray `$HOME` probe (fontconfig's user-config
        // lookup, python's expanduser) resolves to a granted, writable, empty
        // dir instead of failing or reaching the operator's real home.
        env_set: vec![
            ("XDG_CACHE_HOME".to_string(), cache_str.clone()),
            ("HOME".to_string(), cache_str),
        ],
        rlimits: BLENDER_RLIMITS,
    }
}

/// The blender discovery fail mode (pure, unit-tested on every platform):
///
/// - mode `Off` → no spec — nothing would be applied anyway;
/// - resources discovered → the blender spec (landlock availability is judged
///   later, at [`apply_confinement`], exactly as for the clean tools);
/// - discovery FAILED + `Enforced` → `Err`: the job is REFUSED. Blender cannot
///   start inside a jail that lacks its resource dir, and enforced mode never
///   trades the jail away, so refusal is the only safe outcome;
/// - discovery FAILED + `BestEffort` → warn, run UNCONFINED (`None`). A jail
///   without the resource grants adds no safety — blender would merely fail to
///   start — so best-effort degrades to the documented unconfined-with-warning
///   behaviour.
fn blender_spec_decision(
    mode: SandboxMode,
    discovered: Option<Vec<std::path::PathBuf>>,
    fontconfig_cache: &std::path::Path,
) -> io::Result<Option<ConfineSpec>> {
    if mode == SandboxMode::Off {
        return Ok(None);
    }
    match discovered {
        Some(grants) => Ok(Some(blender_spec_with(grants, fontconfig_cache))),
        None => match mode {
            SandboxMode::Enforced => Err(io::Error::new(
                io::ErrorKind::NotFound,
                "media sandbox is 'enforced' but blender's resource directory could \
                 not be discovered (probed <bindir>/<major.minor> and \
                 <prefix>/share/blender/<major.minor> beside the resolved binary) — \
                 refusing to run blender unconfined. Set BLENDER_SYSTEM_RESOURCES \
                 to the versioned resource dir, or relax [media].sandbox / the \
                 worker's --sandbox to 'best-effort' or 'off'",
            )),
            _ => {
                eprintln!(
                    "media sandbox: blender's resource dir was not discovered — \
                     running blender UNCONFINED (best-effort mode)"
                );
                Ok(None)
            }
        },
    }
}

/// Build blender's confinement for one render job, per the process-wide
/// [`sandbox_mode`]. `Ok(Some(spec))` = confine with the blender spec;
/// `Ok(None)` = run unconfined (mode `Off`, or best-effort with
/// undiscoverable resources — see [`blender_spec_decision`]); `Err` = REFUSE
/// the job (enforced mode, resources undiscoverable). Enforced on a kernel
/// without landlock is refused later, at [`apply_confinement`] — the same
/// fail-closed posture, different trigger.
pub(crate) fn blender_tool_spec(
    fontconfig_cache: &std::path::Path,
) -> io::Result<Option<ConfineSpec>> {
    let mode = sandbox_mode();
    if mode == SandboxMode::Off {
        // Skip discovery entirely — no spec would be applied.
        return Ok(None);
    }
    blender_spec_decision(mode, discover_blender_ro_grants(), fontconfig_cache)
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
    vars.into_iter()
        .filter(|(k, _)| allow.contains(k.as_str()))
        .collect()
}

// ── Landlock availability probe (parent side) ───────────────────────────────

/// Whether the running kernel supports landlock (ABI >= 1). On non-Linux, false.
#[cfg(target_os = "linux")]
#[allow(
    unsafe_code,
    reason = "FFI: non-destructive landlock_create_ruleset probe"
)]
pub(crate) fn landlock_available() -> bool {
    // Ask the kernel which landlock ABI it supports WITHOUT creating a ruleset
    // or restricting this process: landlock_create_ruleset(NULL, 0,
    // LANDLOCK_CREATE_RULESET_VERSION) returns the ABI version (>=1), or -1 with
    // ENOSYS/EOPNOTSUPP when landlock is absent/disabled. The landlock crate's
    // own query (LandlockStatus::current) is private, so we make the same call.
    const LANDLOCK_CREATE_RULESET_VERSION: libc::c_ulong = 1;
    // SAFETY: with the VERSION flag the kernel requires a null attribute pointer
    // and size 0, reads no memory and creates no descriptor.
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
#[allow(
    unsafe_code,
    reason = "FFI: CommandExt::pre_exec (no safe wrapper) + setrlimit(2)"
)]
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
    // Explicit per-job overrides come AFTER the allowlist so they always win
    // over an inherited value (e.g. blender's XDG_CACHE_HOME/HOME must point
    // at the per-job temp cache, never at the operator's real ones).
    for (k, v) in &spec.env_set {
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
    // and execve(). It performs ONLY async-signal-safe work: a handful of
    // setrlimit(2) calls, prctl(2) and one landlock_restrict_self(2) via a
    // ruleset FD that was fully constructed in the parent. Failures travel as
    // raw OS error codes, so neither path allocates; it touches no shared lock
    // and calls no non-reentrant libc, so the malloc-after-fork deadlock cannot
    // occur.
    unsafe {
        cmd.pre_exec(move || {
            apply_rlimits(&rlimits)?;
            if let Some(rs) = ruleset.take() {
                rs.restrict_self().map_err(|e| os_error(&e))?;
            }
            Ok(())
        });
    }
    Ok(())
}

/// The OS error behind a failed landlock call, found without allocating: it
/// runs in the forked child, and std's spawn passes only the raw OS error of a
/// failed `pre_exec` hook back to the parent. `EINVAL` when there is none,
/// which is what std reports for an error without one.
#[cfg(target_os = "linux")]
fn os_error(error: &(dyn std::error::Error + 'static)) -> io::Error {
    let mut current = Some(error);
    while let Some(error) = current {
        if let Some(code) = error
            .downcast_ref::<io::Error>()
            .and_then(io::Error::raw_os_error)
        {
            return io::Error::from_raw_os_error(code);
        }
        current = error.source();
    }
    io::Error::from_raw_os_error(libc::EINVAL)
}

/// Non-Linux: deliberately unconfined. Sakka runs in production on Linux, where
/// confinement applies; other platforms are dev environments handling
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
fn try_build_ruleset(
    spec: &ConfineSpec,
) -> Result<landlock::RulesetCreated, landlock::RulesetError> {
    use landlock::{
        ABI, Access, AccessFs, AccessNet, Ruleset, RulesetAttr, RulesetCreatedAttr,
        path_beneath_rules,
    };

    // Mirror sandbox.rs: request the richest ABI and rely on landlock's default
    // best-effort compatibility to downgrade on older kernels (a 5.14 kernel
    // enforces the filesystem layer but silently drops the network layer). The
    // parent-side probe already guaranteed at least ABI v1 before we get here.
    let abi = ABI::V5;

    let ro: Vec<&std::path::Path> = spec
        .ro
        .iter()
        .map(std::path::PathBuf::as_path)
        .filter(|p| p.exists())
        .collect();
    let rw: Vec<&std::path::Path> = spec
        .rw
        .iter()
        .map(std::path::PathBuf::as_path)
        .filter(|p| p.exists())
        .collect();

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
#[allow(unsafe_code, reason = "FFI: setrlimit(2)")]
fn apply_rlimits(r: &Rlimits) -> io::Result<()> {
    // Each RLIMIT_* constant already has the exact integer type this platform's
    // `setrlimit` expects (gnu vs musl differ), so no cast on the resource arg.
    macro_rules! set_limit {
        ($resource:expr, $value:expr) => {{
            let lim = libc::rlimit {
                rlim_cur: $value as libc::rlim_t,
                rlim_max: $value as libc::rlim_t,
            };
            // SAFETY: lim is a live rlimit for the duration of the call.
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
mod tests;
