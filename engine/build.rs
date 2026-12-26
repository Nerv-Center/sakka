use std::path::Path;

/// Recursively collect all file paths in a directory.
fn walkdir(dir: &str) -> Vec<std::path::PathBuf> {
    let mut files = vec![Path::new(dir).to_path_buf()];
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                files.extend(walkdir(path.to_str().unwrap_or("")));
            } else {
                files.push(path);
            }
        }
    }
    files
}

fn main() {
    // The raster worker runs on the executable's main thread. Decoding even
    // a small AVIF in a debug build exceeds the MSVC default 1 MiB stack.
    // Match Rust's usual 2 MiB thread reserve in the server and its probe.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
        && std::env::var_os("CARGO_FEATURE_SERVE").is_some()
    {
        const STACK_RESERVE: usize = 2 * 1024 * 1024;
        println!("cargo::rustc-link-arg-bin=sakka=/STACK:{STACK_RESERVE}");
        println!("cargo::rustc-link-arg-examples=/STACK:{STACK_RESERVE}");
    }

    // Always declare what triggers a rerun so cargo skips this
    // script entirely when watched paths haven't changed.
    println!("cargo:rerun-if-changed=../web/src");
    println!("cargo:rerun-if-changed=../web/package.json");
    println!("cargo:rerun-if-changed=../web/vite.config.ts");
    println!("cargo:rerun-if-changed=../web/index.html");
    // Scaffold is embedded via include_dir!() — must rebuild when files change.
    for entry in walkdir("scaffold") {
        println!("cargo:rerun-if-changed={}", entry.display());
    }

    // The frontend (`web/dist/`) must be built BEFORE `cargo build --release`
    // so RustEmbed can pick it up. The build script no longer auto-runs the
    // frontend build — that responsibility moved to CI (build-web step does
    // `pnpm run build`) and to local dev workflows (`just dev` /
    // `just release` invoke `scripts/_dev.py` which runs the frontend build
    // first, or `cd web && pnpm run build` manually before a release build).
    //
    // We keep a stub fallback so debug builds + release builds without a
    // pre-built frontend still compile. The stub serves as a clear signal
    // that the frontend hasn't been built, instead of a cryptic RustEmbed
    // error.
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
        .expect("cargo sets CARGO_MANIFEST_DIR for build scripts");
    let dist_dir = Path::new(&manifest_dir).join("..").join("web").join("dist");

    if !dist_dir.exists() {
        std::fs::create_dir_all(&dist_dir).ok();
        std::fs::write(
            dist_dir.join("index.html"),
            "<!DOCTYPE html><html><body><p>CMS not built. \
             Run: <code>cd web &amp;&amp; pnpm run build</code></p></body></html>",
        )
        .ok();
    }
}
