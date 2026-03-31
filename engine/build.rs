use std::path::Path;
use std::process::Command;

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
    // Always declare what triggers a rerun so cargo skips this
    // script entirely when web sources haven't changed.
    println!("cargo:rerun-if-changed=../web/src");
    println!("cargo:rerun-if-changed=../web/package.json");
    println!("cargo:rerun-if-changed=../web/vite.config.ts");
    println!("cargo:rerun-if-changed=../web/index.html");
    // Scaffold is embedded via include_dir!() — must rebuild when files change.
    // Watch recursively so file content changes in subdirs trigger rebuild.
    for entry in walkdir("scaffold") {
        println!("cargo:rerun-if-changed={}", entry.display());
    }

    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let web_dir = Path::new(&manifest_dir).join("..").join("web");
    let dist_dir = web_dir.join("dist");

    let profile = std::env::var("PROFILE").unwrap_or_default();

    if profile == "release" {
        if web_dir.join("package.json").exists() {
            println!("cargo:warning=Building CMS (npm run build)...");

            let npm = if cfg!(target_os = "windows") {
                "npm.cmd"
            } else {
                "npm"
            };
            let status = Command::new(npm)
                .args(["run", "build"])
                .current_dir(&web_dir)
                .status();

            match status {
                Ok(s) if s.success() => {}
                Ok(s) => {
                    println!(
                        "cargo:warning=CMS build failed (exit {}), web/dist may be stale",
                        s
                    );
                }
                Err(e) => {
                    println!(
                        "cargo:warning=Could not run npm: {}. Install Node.js to build the CMS.",
                        e
                    );
                }
            }
        } else if !dist_dir.exists() {
            println!("cargo:warning=web/ directory not found, skipping CMS build");
        }
    }

    // Ensure web/dist/ exists so rust-embed compiles even in debug
    // builds where we skip the vite build.
    if !dist_dir.exists() {
        std::fs::create_dir_all(&dist_dir).ok();
        std::fs::write(
            dist_dir.join("index.html"),
            "<!DOCTYPE html><html><body><p>CMS not built. Run: <code>cd web &amp;&amp; npm run build</code></p></body></html>",
        )
        .ok();
    }
}
