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
    assert_eq!(
        decide(BestEffort, false),
        ConfineDecision::RunUnconfinedWarn
    );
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
    assert!(
        keys.contains("PATH"),
        "PATH must survive (program + linker resolution)"
    );
    assert!(keys.contains("LANG"), "locale must survive");
    assert!(
        !keys.contains("SAKKA_BAITAI_TOKEN"),
        "the worker token must be scrubbed"
    );
    assert!(!keys.contains("SAKKA_URL"), "SAKKA_* must be scrubbed");
    assert!(
        !keys.contains("AWS_SECRET_ACCESS_KEY"),
        "cloud secrets must be scrubbed"
    );
    assert!(
        !keys.contains("RANDOM_NOISE"),
        "non-allowlisted vars must be dropped"
    );
}

#[test]
fn env_allowlist_public_never_leaks_non_allowlisted() {
    // The public wrapper reads the real process env; whatever it returns must
    // be a subset of the allowlist.
    let spec = clean_tool_spec();
    for (k, _) in env_allowlist(&spec) {
        assert!(
            spec.env.contains(&k),
            "public env_allowlist leaked non-allowlisted key {k}"
        );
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

// ── Blender spec ──────────────────────────────────────────

#[test]
fn blender_spec_grants_resources_ro_cache_rw_and_no_gpu_dev() {
    // Faked-existing resource dir + per-job fontconfig cache dir.
    let tmp = tempfile::tempdir().unwrap();
    let resources = tmp.path().join("4.2");
    std::fs::create_dir_all(resources.join("datafiles")).unwrap();
    let cache = tmp.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();

    let spec = blender_spec_with(vec![resources.clone()], &cache);

    // RO: the discovered resource dir (bundled python/scripts/datafiles)
    // plus fontconfig's config tree. Read-ONLY — never writable.
    assert!(
        spec.ro.contains(&resources),
        "blender resource dir must be RO-granted"
    );
    assert!(
        spec.ro
            .iter()
            .any(|p| p == std::path::Path::new("/etc/fonts")),
        "/etc/fonts must be readable (fontconfig)"
    );
    assert!(
        !spec.rw.contains(&resources),
        "the resource dir must not be writable"
    );

    // RW: temp (like the clean tools) PLUS the per-job fontconfig cache.
    assert!(
        spec.rw.contains(&std::env::temp_dir()),
        "temp_dir must stay RW"
    );
    assert!(
        spec.rw.contains(&cache),
        "per-job fontconfig cache dir must be RW"
    );

    // CPU-only posture: no broad /dev, no GPU device nodes. The ONLY /dev
    // entries are the two harmless ones the clean spec also grants.
    for p in spec.ro.iter().chain(spec.rw.iter()) {
        let s = p.to_string_lossy().replace('\\', "/");
        assert!(s != "/dev", "must never grant /dev broadly (GPU denial)");
        if s.starts_with("/dev/") {
            assert!(
                s == "/dev/null" || s == "/dev/urandom",
                "unexpected device grant {s}: /dev/dri + /dev/nvidia* must stay denied \
                 (CPU-only render posture)"
            );
        }
    }

    // Never network.
    assert!(!spec.net, "blender render needs no network");

    // The child env must point fontconfig/blender caches at the per-job
    // temp cache — the jail grants no $HOME.
    let xdg = spec
        .env_set
        .iter()
        .find(|(k, _)| k == "XDG_CACHE_HOME")
        .expect("XDG_CACHE_HOME must be forced to the per-job cache dir");
    assert_eq!(std::path::Path::new(&xdg.1), cache.as_path());
    let home = spec
        .env_set
        .iter()
        .find(|(k, _)| k == "HOME")
        .expect("HOME must be forced to a granted writable dir (no real $HOME in the jail)");
    assert_eq!(std::path::Path::new(&home.1), cache.as_path());
}

#[test]
fn blender_rlimits_wider_than_clean_but_still_bounded() {
    let clean = clean_tool_spec().rlimits;
    let b = BLENDER_RLIMITS;
    assert!(
        b.as_bytes > clean.as_bytes,
        "blender needs more address space than the clean tools"
    );
    assert_eq!(b.core_bytes, 0, "no core dumps, ever");
    assert_eq!(
        b.nproc, clean.nproc,
        "same fork-bomb cap as the clean tools"
    );
    assert_eq!(
        b.fsize_bytes, clean.fsize_bytes,
        "same single-file output cap"
    );
    // RLIMIT_CPU counts CPU time across ALL threads; blender legitimately
    // saturates every core. The backstop must never fire BEFORE the
    // wall-clock timeout on a many-core host, or it would kill legitimate
    // renders that the (primary) wall timer would have allowed.
    let wall = crate::convert::BLENDER_RENDER_TIMEOUT.as_secs();
    assert!(
        b.cpu_secs >= wall * 64,
        "CPU backstop must cover a full-tilt render on a 64-thread host \
         ({} < {} * 64)",
        b.cpu_secs,
        wall
    );
}

#[test]
fn blender_spec_decision_is_fail_closed_for_enforced() {
    use SandboxMode::{BestEffort, Enforced, Off};
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let res = tmp.path().join("4.2");

    // Discovery FAILED + enforced → the job is REFUSED (Err), never run open.
    assert!(
        blender_spec_decision(Enforced, None, &cache).is_err(),
        "enforced + undiscoverable resources must refuse the job"
    );
    // Discovery FAILED + best-effort → unconfined (None), after a warning.
    assert!(matches!(
        blender_spec_decision(BestEffort, None, &cache),
        Ok(None)
    ));
    // Off → no spec regardless (nothing would be applied anyway).
    assert!(matches!(blender_spec_decision(Off, None, &cache), Ok(None)));
    assert!(matches!(
        blender_spec_decision(Off, Some(vec![res.clone()]), &cache),
        Ok(None)
    ));
    // Discovery SUCCEEDED → a spec carrying the discovered grant.
    let spec = blender_spec_decision(Enforced, Some(vec![res.clone()]), &cache)
        .unwrap()
        .expect("enforced + discovered resources must confine");
    assert!(spec.ro.contains(&res));
    let spec = blender_spec_decision(BestEffort, Some(vec![res]), &cache)
        .unwrap()
        .expect("best-effort + discovered resources must confine");
    assert!(spec.rw.contains(&std::env::temp_dir()));
}

// ── Blender resource discovery (fake layouts; runs on every platform) ──

#[test]
fn discovers_portable_blender_layout() {
    // blender.org portable tarball: resources live in <bindir>/<major.minor>/.
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("blender");
    std::fs::write(&bin, b"#!fake").unwrap();
    std::fs::create_dir_all(tmp.path().join("4.2").join("datafiles")).unwrap();

    let grants = blender_resource_grants_for(&bin).expect("portable layout must be discovered");
    assert!(
        grants.iter().any(|p| p.ends_with("4.2")),
        "the versioned resource dir must be granted: {grants:?}"
    );
    // The install dir itself is granted too: for /opt-style installs the
    // binary + bundled libs live outside the base RO set, so without this
    // the jailed child could not even exec.
    assert!(
        grants.iter().any(|p| p == tmp.path()),
        "the install dir must be granted: {grants:?}"
    );
}

#[test]
fn discovers_system_share_blender_layout() {
    // Distro layout: <prefix>/bin/blender + <prefix>/share/blender/<major.minor>/.
    let tmp = tempfile::tempdir().unwrap();
    let bindir = tmp.path().join("bin");
    std::fs::create_dir_all(&bindir).unwrap();
    let bin = bindir.join("blender");
    std::fs::write(&bin, b"#!fake").unwrap();
    let versioned = tmp.path().join("share").join("blender").join("3.6");
    std::fs::create_dir_all(versioned.join("scripts")).unwrap();

    let grants = blender_resource_grants_for(&bin).expect("system share layout must be discovered");
    assert!(
        grants.contains(&versioned),
        "the share/blender version dir must be granted: {grants:?}"
    );
}

#[test]
fn discovery_fails_when_no_resource_dir_exists() {
    // A bare binary with no resources anywhere → None → enforced refuses.
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("blender");
    std::fs::write(&bin, b"#!fake").unwrap();
    assert!(blender_resource_grants_for(&bin).is_none());
}

#[test]
fn version_shaped_dir_without_blender_content_is_not_a_resource_dir() {
    // Name matches <major.minor> but holds no scripts/ or datafiles/ —
    // granting it would jail blender WITHOUT its real resources.
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("blender");
    std::fs::write(&bin, b"#!fake").unwrap();
    std::fs::create_dir_all(tmp.path().join("9.9")).unwrap();
    assert!(blender_resource_grants_for(&bin).is_none());
}

#[test]
fn version_dir_names_match_blenders_major_minor_convention() {
    assert!(looks_like_version_dir("4.2"));
    assert!(looks_like_version_dir("3.6"));
    assert!(looks_like_version_dir("10.0"));
    assert!(!looks_like_version_dir("4"));
    assert!(!looks_like_version_dir("4.2.1"));
    assert!(!looks_like_version_dir("4.x"));
    assert!(!looks_like_version_dir("datafiles"));
    assert!(!looks_like_version_dir(""));
    assert!(!looks_like_version_dir(".5"));
    assert!(!looks_like_version_dir("5."));
}

/// The blender spec's COMPOSED ruleset enforces like the clean one —
/// provable on any Linux with landlock, WITHOUT blender installed: build
/// the spec from a faked resource dir + a real cache dir (with the spec's
/// fixed `/etc/fonts` + `/var/cache/fontconfig` entries possibly absent on
/// the host — the build must filter them, not fail), then show a confined
/// `cat` reads a granted file but is DENIED `/etc/passwd` (outside every
/// grant). Complements the full-blender test below, which needs blender.
#[cfg(target_os = "linux")]
#[test]
fn blender_spec_ruleset_enforces_without_blender_installed() {
    if !landlock_available() {
        eprintln!("skipping blender-spec ruleset test: kernel has no landlock support");
        return;
    }

    let id: u64 = rand::random();
    let base = std::env::temp_dir();
    let fake_res = base.join(format!("sakka_fake_res_{id}"));
    std::fs::create_dir_all(fake_res.join("datafiles")).unwrap();
    let cache = base.join(format!("sakka_fake_cache_{id}"));
    std::fs::create_dir_all(&cache).unwrap();
    let inside = cache.join("inside.txt");
    std::fs::write(&inside, b"inside-ok").unwrap();

    let spec = blender_spec_with(vec![fake_res.clone()], &cache);

    let run_cat = |target: &std::path::Path| -> Option<std::process::ExitStatus> {
        let mut cmd = Command::new("cat");
        cmd.arg(target)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if apply_os_confinement(&mut cmd, &spec, true, true).is_err() {
            return None;
        }
        cmd.status().ok()
    };

    let inside_status = run_cat(&inside);
    // /etc/passwd is deliberately NOT in the blender RO set.
    let passwd = std::path::Path::new("/etc/passwd");
    let outside_status = if passwd.exists() {
        run_cat(passwd)
    } else {
        None
    };

    let _ = std::fs::remove_dir_all(&fake_res);
    let _ = std::fs::remove_dir_all(&cache);

    match inside_status {
        Some(s) => assert!(
            s.success(),
            "under the blender spec, `cat` must read a file inside the granted cache dir"
        ),
        None => eprintln!(
            "skipping blender-spec ruleset assertions: confined `cat` did not run \
             (environment-specific)"
        ),
    }
    if let Some(s) = outside_status {
        assert!(
            !s.success(),
            "the blender spec's jail must DENY /etc/passwd (outside every grant) — \
             the extra blender grants must not loosen the ruleset"
        );
    }
}

/// Behavioural proof (Linux-only, self-skipping like the jail test
/// below): a REAL blender confined with the blender spec (a) starts and
/// renders a factory scene — proving the discovered resource grants +
/// fontconfig handling are SUFFICIENT — and (b) the same jail still DENIES
/// a read outside its grants — proving the extra grants did not loosen it.
#[cfg(target_os = "linux")]
#[test]
fn confined_blender_renders_factory_scene_and_jail_still_denies_outside() {
    use crate::convert::blender;

    if !landlock_available() {
        eprintln!("skipping confined-blender test: kernel has no landlock support");
        return;
    }
    if !blender::is_blender_available() {
        eprintln!("skipping confined-blender test: blender not on PATH");
        return;
    }
    // Discovery must find the real install's resources — if it cannot, the
    // production posture is "enforced refuses". Skip LOUDLY so a Linux run
    // surfaces the unrecognised layout instead of silently passing.
    let Some(grants) = discover_blender_ro_grants() else {
        eprintln!(
            "skipping confined-blender test: blender is on PATH but its resource \
             dir was NOT discovered — enforced mode would refuse renders here; \
             check the install layout against blender_resource_grants_for()"
        );
        return;
    };

    let id: u64 = rand::random();
    let base = std::env::temp_dir();

    // Fixture: factory-startup save of the default scene (no committed
    // binary fixture; matches blender.rs's render test). Unconfined — this
    // is trusted, locally-generated content.
    let blend_path = base.join(format!("sakka_confine_blend_{id}.blend"));
    let save_ok = Command::new("blender")
        .args([
            "--factory-startup",
            "-b",
            "--python-expr",
            &format!(
                "import bpy; bpy.ops.wm.save_as_mainfile(filepath=r'{}')",
                blend_path.display()
            ),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !save_ok {
        let _ = std::fs::remove_file(&blend_path);
        eprintln!("skipping confined-blender test: fixture save failed");
        return;
    }

    // Per-job dirs, laid out exactly as blender.rs::render() does.
    let outdir = base.join(format!("sakka_confine_out_{id}"));
    let cache = base.join(format!("sakka_confine_cache_{id}"));
    std::fs::create_dir_all(&outdir).unwrap();
    std::fs::create_dir_all(&cache).unwrap();

    let spec = blender_spec_with(grants, &cache);

    // (a) Confined render of the factory scene must complete + produce a
    // frame. Confinement applied directly (bypassing the global mode, as
    // the jail test below does), enforced semantics: fail closed.
    let prefix = outdir.join("frame_");
    let args = blender::blender_args(
        &blend_path.to_string_lossy(),
        None,
        &prefix.to_string_lossy(),
        "PNG",
        "1",
    );
    let mut cmd = Command::new("blender");
    cmd.args(&args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    apply_os_confinement(&mut cmd, &spec, true, true)
        .expect("ruleset build must succeed when landlock is available");
    let mut child = cmd.spawn().expect("confined blender must spawn");
    use wait_timeout::ChildExt;
    let Some(status) = child
        .wait_timeout(std::time::Duration::from_secs(600))
        .unwrap()
    else {
        let _ = child.kill();
        let _ = child.wait();
        panic!("confined blender render timed out (jail too tight or machine too slow)");
    };
    // Capture the produced frame's size BEFORE cleanup.
    let frame_len: u64 = std::fs::read_dir(&outdir)
        .ok()
        .and_then(|mut it| it.find_map(|e| e.ok()))
        .and_then(|e| std::fs::metadata(e.path()).ok())
        .map(|m| m.len())
        .unwrap_or(0);

    // (b) Jail proof under the SAME blender spec: a path outside its grants
    // is DENIED. /etc/passwd exists everywhere and is deliberately NOT in
    // the RO set (nsswitch.conf is granted; passwd is not needed).
    let outside_denied = if std::path::Path::new("/etc/passwd").exists() {
        let mut cat = Command::new("cat");
        cat.arg("/etc/passwd")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        apply_os_confinement(&mut cat, &spec, true, true).is_ok()
            && cat.status().map(|s| !s.success()).unwrap_or(false)
    } else {
        true // no /etc/passwd to probe with — nothing to assert
    };

    // Cleanup before asserting.
    let _ = std::fs::remove_file(&blend_path);
    let _ = std::fs::remove_dir_all(&outdir);
    let _ = std::fs::remove_dir_all(&cache);

    assert!(
        status.success(),
        "confined blender must start + render under the jail \
         (resource/fontconfig grants sufficient), got {status:?}"
    );
    assert!(
        frame_len > 0,
        "confined blender must write a non-empty frame into the granted outdir"
    );
    assert!(
        outside_denied,
        "the blender jail must DENY reads outside its grants (/etc/passwd was readable!)"
    );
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
        env: CLEAN_ENV_ALLOWLIST
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        env_set: Vec::new(),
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

/// A failed landlock restriction reaches the parent as its errno; std's spawn
/// carries only the raw OS error of a failed `pre_exec` hook.
#[cfg(target_os = "linux")]
#[test]
fn os_error_finds_the_errno_in_a_nested_source() {
    #[derive(Debug)]
    struct Wrapped(io::Error);
    impl std::fmt::Display for Wrapped {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("wrapped")
        }
    }
    impl std::error::Error for Wrapped {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }

    let error = os_error(&Wrapped(io::Error::from_raw_os_error(libc::E2BIG)));
    assert_eq!(error.raw_os_error(), Some(libc::E2BIG));
}

#[cfg(target_os = "linux")]
#[test]
fn os_error_without_an_errno_is_einval() {
    let error = os_error(&io::Error::other("no errno"));
    assert_eq!(error.raw_os_error(), Some(libc::EINVAL));
}
