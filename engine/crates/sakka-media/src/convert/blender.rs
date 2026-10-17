//! Blender headless rendering via the `blender -b` CLI.
//!
//! Renders a single frame from a self-contained `.blend` file without
//! requiring a display.  Blender writes the output image to a temp
//! directory; we read those bytes and return them to the caller.
//!
//! The three-way [`RenderOutcome`] mirrors [`super::video::TranscodeOutcome`]:
//! callers can distinguish "blender not installed" from "blender failed"
//! from "blender succeeded and here are the bytes".

use std::fs;
use std::process::{Command, Stdio};

use anyhow::{Context, Result};

/// The three distinct outcomes of a `render()` call.
#[derive(Debug)]
pub enum RenderOutcome {
    /// Blender produced output bytes for the requested frame.
    Produced(Vec<u8>),
    /// `blender` is not present on PATH — no render was attempted.
    ToolMissing,
    /// Blender ran but exited non-zero.  Contains the exit code (if the OS
    /// reported one) and the full captured stderr for diagnostics.
    Failed {
        exit_code: Option<i32>,
        stderr: String,
    },
}

/// Options for a single-frame render.
#[derive(Debug, Clone)]
pub struct BlenderOpts {
    /// Frame number to render (1-indexed, as Blender uses).
    pub frame: i64,
    /// Output image format: `"png"`, `"jpeg"`, etc.  Case-insensitive;
    /// passed to Blender as uppercase (e.g. `"PNG"`, `"JPEG"`).
    pub format: String,
    /// Override the Cycles/EEVEE/... render engine (`-E`).  `None` = use
    /// whatever the `.blend` file already has configured.
    pub engine: Option<String>,
}

/// Check whether `blender` is available on PATH.
pub fn is_blender_available() -> bool {
    Command::new("blender")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Variant path for a rendered Blender frame.
///
/// The path sits inside [`super::VARIANTS_DIR`] alongside the source `.blend`,
/// using the frame number (zero-padded to 4 digits) and the lowercased format
/// extension.
///
/// # Examples
/// ```
/// # use sakka_media::convert::blender::blender_variant_path;
/// assert_eq!(blender_variant_path("hero.blend", 1, "png"),  ".variants/hero.blend.f0001.png");
/// assert_eq!(blender_variant_path("films/shot.blend", 12, "png"), "films/.variants/shot.blend.f0012.png");
/// ```
pub fn blender_variant_path(filename: &str, frame: i64, format: &str) -> String {
    let ext = format.to_lowercase();
    if let Some((dir, name)) = filename.rsplit_once('/') {
        format!(
            "{}/{}/{}.f{:04}.{}",
            dir,
            super::VARIANTS_DIR,
            name,
            frame,
            ext
        )
    } else {
        format!("{}/{}.f{:04}.{}", super::VARIANTS_DIR, filename, frame, ext)
    }
}

/// Build blender's argument vector. `--disable-autoexec` and
/// `--factory-startup` come FIRST — before the `.blend` argument loads:
/// autoexec-off so embedded Python in the scene (pydrivers, auto-run startup
/// scripts) never executes — a `.blend` is executable content, and the worker
/// must never run a scene's code — and factory-startup so no user config,
/// startup file, or addon is read from `$HOME/.config/blender` (the
/// confinement jail grants no `$HOME`, and user startup files are themselves
/// executable content). `-f` stays LAST because it triggers the render (flags
/// after it are ignored).
///
/// `pub(crate)` so the confinement tests (`confine.rs`) can render with the
/// exact production arg vector.
pub(crate) fn blender_args(
    input: &str,
    engine: Option<&str>,
    output_prefix: &str,
    format_upper: &str,
    frame: &str,
) -> Vec<String> {
    let mut args = vec![
        "--disable-autoexec".to_string(),
        "--factory-startup".to_string(),
        "-b".to_string(),
        input.to_string(),
    ];
    if let Some(engine) = engine {
        args.push("-E".to_string());
        args.push(engine.to_string());
    }
    args.push("-o".to_string());
    args.push(output_prefix.to_string());
    args.push("-F".to_string());
    args.push(format_upper.to_string());
    args.push("-f".to_string());
    args.push(frame.to_string());
    args
}

/// Render one frame of a self-contained `.blend` headlessly.
///
/// `blend` is the raw bytes of the `.blend` file.  `src_name` is used
/// only to derive the temp-file extension (`.blend`) — it is never used
/// in a shell string and cannot escape the temp directory.
///
/// # Blender arg order
///
/// Blender's CLI is order-sensitive.  The required sequence is:
///
/// ```text
/// blender --disable-autoexec --factory-startup -b <input.blend> [-E <ENGINE>] -o <outdir>/frame_ -F <FORMAT> -f <frame>
/// ```
///
/// `-f` must come last because it triggers the actual render; flags after
/// `-f` are ignored.  `-o` sets the output prefix; Blender appends the
/// zero-padded frame number and the format extension automatically.
///
/// # Confinement
///
/// The render runs under the blender [`ConfineSpec`]: a landlock jail granting
/// only blender's own resource dir + fontconfig RO and temp RW (CPU-only — no
/// GPU device nodes), a scrubbed environment, and raised-but-bounded rlimits.
/// In `enforced` mode an undiscoverable resource dir REFUSES the job (`Err`)
/// rather than rendering unconfined; `best-effort` warns and runs unconfined.
///
/// # Cleanup
///
/// Temp files are removed on **all** paths:
/// - Input `.blend`, the stderr capture, and the per-job cache dir are removed
///   immediately after the run returns (whether success or failure).
/// - The output directory is removed after the bytes have been read (on
///   success) or after the failure branch (on non-zero exit or I/O error).
///
/// [`ConfineSpec`]: super::confine::ConfineSpec
pub fn render(blend: &[u8], src_name: &str, opts: &BlenderOpts) -> Result<RenderOutcome> {
    if !is_blender_available() {
        return Ok(RenderOutcome::ToolMissing);
    }

    let id = rand::random::<u64>();
    let tmp_dir = std::env::temp_dir();

    // Confinement spec FIRST, before any temp file exists: in `enforced` mode
    // with an undiscoverable blender resource dir this refuses the job — a
    // clean Err with nothing to clean up. `None` = run unconfined (sandbox
    // mode Off, or best-effort's documented degradation).
    let cache_dir = tmp_dir.join(format!("baitai_blend_cache_{id}"));
    let confine_spec = super::confine::blender_tool_spec(&cache_dir)
        .context("blender render refused by the media sandbox")?;

    // src_name is informational only — it never enters a shell string, and the
    // temp input is always a fixed, server-controlled name, so it cannot escape
    // temp_dir(). Blender requires a ".blend" extension to recognise the file.
    let _ = src_name;
    let input = tmp_dir.join(format!("baitai_blend_in_{id}.blend"));

    // Blender writes "<outdir>/frame_NNNN.<ext>"; we give it a dedicated
    // temp directory so we can find the file without knowing the exact name.
    let outdir = tmp_dir.join(format!("baitai_blend_out_{id}"));
    fs::create_dir_all(&outdir).context("failed to create blender output temp dir")?;

    // Per-job fontconfig/XDG cache dir: the confined child's XDG_CACHE_HOME
    // and HOME point here (the jail grants no real $HOME). Must exist before
    // the spawn — the landlock ruleset drops non-existent paths at build time.
    fs::create_dir_all(&cache_dir).context("failed to create blender cache temp dir")?;

    fs::write(&input, blend).context("failed to write blend temp file")?;

    // Build the arg vector. -f LAST is critical (triggers the render).
    let format_upper = opts.format.to_uppercase();
    let frame_str = opts.frame.to_string();
    let output_prefix = outdir.join("frame_");
    let output_prefix_str = output_prefix.to_string_lossy().into_owned();
    let input_str = input.to_string_lossy().into_owned();

    let args = blender_args(
        &input_str,
        opts.engine.as_deref(),
        &output_prefix_str,
        &format_upper,
        &frame_str,
    );
    let mut cmd = Command::new("blender");
    cmd.args(&args);

    // Run with a hard timeout — a crafted .blend must not hang/peg the worker —
    // and under the blender confinement spec. stderr is captured (to a temp
    // file in the helper) for diagnostics. Together with `--disable-autoexec`
    // + `--factory-startup` in the args, a hostile .blend gets no scene
    // Python, no user config, no network, no GPU nodes, and no filesystem
    // reach beyond temp + blender's own read-only resources.
    let stderr_path = tmp_dir.join(format!("baitai_blend_err_{id}.log"));
    let run_res = super::run_with_timeout(
        cmd,
        super::BLENDER_RENDER_TIMEOUT,
        &stderr_path,
        confine_spec.as_ref(),
    );

    // Remove temp input + stderr + the per-job cache dir on all paths, exactly
    // mirroring transcode().
    let _ = fs::remove_file(&input);
    let _ = fs::remove_file(&stderr_path);
    let _ = fs::remove_dir_all(&cache_dir);

    let out = match run_res.context("failed to spawn blender")? {
        Some(out) => out,
        None => {
            let _ = fs::remove_dir_all(&outdir);
            return Ok(RenderOutcome::Failed {
                exit_code: None,
                stderr: format!(
                    "blender timed out after {}s and was killed",
                    super::BLENDER_RENDER_TIMEOUT.as_secs()
                ),
            });
        }
    };

    if !out.status.success() {
        // Remove outdir even on failure (may be empty or partially written).
        let _ = fs::remove_dir_all(&outdir);
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        return Ok(RenderOutcome::Failed {
            exit_code: out.status.code(),
            stderr,
        });
    }

    // Blender names its output file "<prefix><frame:04>.<ext>".
    // Rather than reconstructing the exact name, read the single file that
    // Blender deposited in the outdir (it always writes exactly one file for
    // a single-frame render).
    let produced_file = fs::read_dir(&outdir)
        .context("failed to read blender output dir")?
        .filter_map(|e| e.ok())
        .find(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false));

    let bytes = match produced_file {
        Some(entry) => {
            let read_res = super::read_output_capped(&entry.path());
            let _ = fs::remove_dir_all(&outdir);
            read_res.context("failed to read blender output file")?
        }
        None => {
            // Blender exited cleanly but wrote no frame (e.g. an unsupported
            // output format or a scene with nothing to render). Surface a clear
            // reason rather than an empty stderr so the failure is diagnosable.
            let _ = fs::remove_dir_all(&outdir);
            let mut stderr = String::from_utf8_lossy(&out.stderr).into_owned();
            if stderr.trim().is_empty() {
                stderr = "blender exited 0 but produced no output frame \
                          (check the output format and the scene)"
                    .to_string();
            }
            return Ok(RenderOutcome::Failed {
                exit_code: out.status.code(),
                stderr,
            });
        }
    };

    Ok(RenderOutcome::Produced(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blender_args_disable_autoexec_first_and_render_last() {
        let a = blender_args("/tmp/in.blend", Some("CYCLES"), "/tmp/frame_", "PNG", "3");
        // autoexec must be disabled BEFORE the file loads, or embedded Python
        // runs; factory-startup sits beside it (no user config/startup files).
        assert_eq!(a[0], "--disable-autoexec");
        assert_eq!(a[1], "--factory-startup");
        assert_eq!(a[2], "-b");
        assert_eq!(a[3], "/tmp/in.blend");
        // -f must be the final flag pair (it triggers the render).
        assert_eq!(a[a.len() - 2], "-f");
        assert_eq!(a[a.len() - 1], "3");
        // engine is passed through when present.
        assert!(a.windows(2).any(|w| w == ["-E", "CYCLES"]));
    }

    #[test]
    fn blender_args_factory_startup_and_disable_autoexec_before_scene_load() {
        // Slice 2 of the render sandbox: blender must run with BOTH
        //   --disable-autoexec  (embedded Python in the .blend never executes)
        //   --factory-startup   (no $HOME/.config/blender read — the jail does
        //                        not grant $HOME, and user startup .blend/scripts
        //                        are themselves executable content)
        // and both must be parsed BEFORE the .blend file argument loads.
        let a = blender_args("/tmp/in.blend", Some("CYCLES"), "/tmp/frame_", "PNG", "3");
        let load = a
            .iter()
            .position(|s| s == "/tmp/in.blend")
            .expect("input file must be in the arg vector");
        let factory = a.iter().position(|s| s == "--factory-startup").expect(
            "--factory-startup must be present (confined blender must not read user config)",
        );
        let autoexec = a
            .iter()
            .position(|s| s == "--disable-autoexec")
            .expect("--disable-autoexec must be present");
        assert!(
            factory < load,
            "--factory-startup must precede the .blend load"
        );
        assert!(
            autoexec < load,
            "--disable-autoexec must precede the .blend load"
        );
        // -f stays LAST (it triggers the render; flags after it are ignored).
        assert_eq!(a[a.len() - 2], "-f");
    }

    #[test]
    fn blender_args_omits_engine_when_none() {
        let a = blender_args("/tmp/in.blend", None, "/tmp/frame_", "PNG", "1");
        assert_eq!(a[0], "--disable-autoexec");
        assert!(!a.iter().any(|s| s == "-E"), "no -E when engine is None");
    }

    #[test]
    fn blender_variant_path_flat() {
        assert_eq!(
            blender_variant_path("hero.blend", 1, "png"),
            ".variants/hero.blend.f0001.png"
        );
    }

    #[test]
    fn blender_variant_path_scoped() {
        assert_eq!(
            blender_variant_path("films/shot.blend", 12, "png"),
            "films/.variants/shot.blend.f0012.png"
        );
    }

    #[test]
    fn blender_variant_path_jpeg() {
        assert_eq!(
            blender_variant_path("renders/scene.blend", 100, "jpeg"),
            "renders/.variants/scene.blend.f0100.jpeg"
        );
    }

    #[test]
    fn blender_variant_path_format_case_insensitive() {
        // format is always lowercased in the output path
        assert_eq!(
            blender_variant_path("shot.blend", 5, "PNG"),
            ".variants/shot.blend.f0005.png"
        );
    }

    #[test]
    fn blender_variant_path_zero_padded_frame() {
        // frame 0 gets four zeros
        assert_eq!(
            blender_variant_path("a.blend", 0, "png"),
            ".variants/a.blend.f0000.png"
        );
        // large frame numbers are not truncated
        assert_eq!(
            blender_variant_path("a.blend", 9999, "png"),
            ".variants/a.blend.f9999.png"
        );
        assert_eq!(
            blender_variant_path("a.blend", 10000, "png"),
            ".variants/a.blend.f10000.png"
        );
    }

    #[test]
    fn is_blender_available_does_not_panic() {
        // Just ensure the detection doesn't crash — result depends on environment.
        let _ = is_blender_available();
    }

    #[test]
    fn render_produces_a_frame_when_blender_present() {
        // SKIP-FIRST: if blender isn't on PATH this test exits cleanly.
        // On a machine WITH blender, it generates the default startup .blend
        // at test-time (no committed fixture) and renders frame 1.
        if !is_blender_available() {
            return;
        }

        // Step 1: use blender's factory startup to write a minimal .blend to a
        // temp path. This avoids committing any binary fixture to the repo.
        let id = rand::random::<u64>();
        let tmp_blend = std::env::temp_dir().join(format!("baitai_test_{id}.blend"));
        let save_ok = Command::new("blender")
            .args([
                "--factory-startup",
                "-b",
                "--python-expr",
                &format!(
                    "import bpy; bpy.ops.wm.save_as_mainfile(filepath=r'{}')",
                    tmp_blend.display()
                ),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);

        if !save_ok {
            // Blender ran but the save script failed (unusual env); skip.
            let _ = fs::remove_file(&tmp_blend);
            return;
        }

        let blend_bytes = match fs::read(&tmp_blend) {
            Ok(b) => {
                let _ = fs::remove_file(&tmp_blend);
                b
            }
            Err(_) => {
                let _ = fs::remove_file(&tmp_blend);
                return;
            }
        };

        let opts = BlenderOpts {
            frame: 1,
            format: "png".to_string(),
            engine: None,
        };

        let outcome = render(&blend_bytes, "test.blend", &opts).unwrap();
        assert!(
            matches!(outcome, RenderOutcome::Produced(ref b) if !b.is_empty()),
            "render should produce non-empty PNG bytes, got: {outcome:?}"
        );
    }
}
