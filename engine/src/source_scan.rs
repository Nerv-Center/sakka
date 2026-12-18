//! Tells which of the engine's own source files are compiled only for tests,
//! for tests that scan the source for calls that must stay in certain files.
//!
//! A file is test-only when its path names it a test file, or when a `mod`
//! declaration on its path carries `#[cfg(test)]` or `#[cfg(all(test, ...))]`.
//! Declarations are read line by line: a `mod` with an inline body or a
//! `#[path]` attribute is not followed.

use std::path::Path;

/// Whether the file at `relative`, a `/`-separated path inside the crate
/// source folder `src`, is compiled only for tests: named as a test file, or
/// reached through a `mod` declaration that carries `#[cfg(test)]` or
/// `#[cfg(all(test, ...))]`, its own or a parent's.
pub(crate) fn test_only(src: &Path, relative: &str) -> bool {
    let parts: Vec<&str> = relative.split('/').collect();
    if parts
        .iter()
        .any(|part| *part == "tests" || *part == "tests.rs" || part.ends_with("_tests.rs"))
    {
        return true;
    }
    let mut folder = src.to_path_buf();
    let mut declaring = vec![folder.join("main.rs"), folder.join("lib.rs")];
    for part in &parts {
        let name = part.trim_end_matches(".rs");
        if name == "mod" || name == "main" || name == "lib" {
            break;
        }
        if declaring.iter().any(|file| declared_for_tests(file, name)) {
            return true;
        }
        declaring = vec![
            folder.join(format!("{name}.rs")),
            folder.join(name).join("mod.rs"),
        ];
        folder = folder.join(name);
    }
    false
}

/// Whether `file` declares module `name` under an attribute that compiles it
/// only for tests.
fn declared_for_tests(file: &Path, name: &str) -> bool {
    let Ok(source) = std::fs::read_to_string(file) else {
        return false;
    };
    let lines: Vec<&str> = source.lines().map(str::trim).collect();
    let declaration = format!("mod {name};");
    lines.iter().enumerate().any(|(index, line)| {
        (*line == declaration
            || (line.starts_with("pub") && line.ends_with(&format!(" {declaration}"))))
            && lines[..index]
                .iter()
                .rev()
                .take_while(|above| above.starts_with("#[") || above.starts_with("//"))
                .any(|attribute| {
                    attribute.contains("cfg(test)") || attribute.contains("cfg(all(test")
                })
    })
}
