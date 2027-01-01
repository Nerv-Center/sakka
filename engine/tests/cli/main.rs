//! Runs the built `sakka` binary the way a user does, and reads what it prints.

#![allow(clippy::unwrap_used, reason = "integration test helpers")]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

#[cfg(all(unix, feature = "serve", feature = "sqlite"))]
mod build_hooks;
#[cfg(all(unix, feature = "serve", feature = "sqlite"))]
mod private_files;
#[cfg(all(unix, feature = "serve", feature = "sqlite"))]
mod server_account;

fn sakka(directory: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sakka"))
        .current_dir(directory)
        .args(args)
        .output()
        .unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// `tracing::warn!` prints nothing without a subscriber, so the build would look
/// clean while the theme's stylesheet is missing part of its rules.
#[test]
fn a_build_warns_about_a_missing_import_and_succeeds() {
    let site = tempfile::tempdir().unwrap();
    let init = sakka(site.path(), &["init", "--name", "Test"]);
    assert!(init.status.success(), "{}", stderr(&init));

    let theme = site.path().join("themes/mine");
    fs::create_dir_all(theme.join("static")).unwrap();
    fs::write(theme.join("theme.toml"), "inherits = \"vanilla-base\"\n").unwrap();
    fs::write(
        theme.join("static/style.css"),
        "@import \"missing.css\";\n.mine-rule { color: red; }\n",
    )
    .unwrap();
    let config = site.path().join("sakka.toml");
    let settings = fs::read_to_string(&config).unwrap();
    fs::write(&config, format!("default_theme = \"mine\"\n{settings}")).unwrap();

    let build = sakka(site.path(), &["build"]);

    let printed = stderr(&build);
    assert_eq!(build.status.code(), Some(0), "{printed}");
    assert!(
        printed.contains("theme 'mine': style.css published unbundled"),
        "{printed}"
    );
    assert!(!printed.contains("sakka::builder"), "{printed}");
}
