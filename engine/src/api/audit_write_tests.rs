//! No audit write runs in a spawned task or throws its result away.
//!
//! A row written from a spawned task commits after the response, or never
//! when its insert fails, while the change it describes stands and the
//! client got a 2xx. The test reads every non-test source file of the engine
//! and its crates and names each `audit::log` or `audit::log_in` call that
//! sits inside the argument of a `spawn`, `spawn_blocking` or `spawn_local`
//! call, or whose result is bound to `let _` or dropped with `.ok()`.

use std::path::{Path, PathBuf};

/// The audit writes, split so this file does not name them whole.
const CALLS: [&str; 2] = [concat!("audit::", "log_in("), concat!("audit::", "log(")];

/// Callees whose argument runs detached from the request.
const SPAWNS: [&str; 3] = ["spawn", "spawn_blocking", "spawn_local"];

#[derive(Debug, PartialEq, Eq)]
enum Finding {
    Spawned,
    Discarded,
}

impl Finding {
    fn describe(&self) -> &'static str {
        match self {
            Finding::Spawned => "audit write inside a spawned task",
            Finding::Discarded => "audit write result thrown away",
        }
    }
}

/// One open `(`, `[` or `{`.
struct Frame {
    delim: u8,
    /// The identifier right before a `(`, such as `spawn`.
    callee: String,
    /// Where the current statement inside this frame starts.
    statement: usize,
    /// The frame belongs to an item marked `#[cfg(test)]`.
    test: bool,
    /// The `(` of an audit call, with its line.
    audit_line: Option<usize>,
}

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The identifier that ends right before `end`, skipping whitespace.
fn ident_before(src: &[u8], end: usize) -> String {
    let mut stop = end;
    while stop > 0 && src[stop - 1].is_ascii_whitespace() {
        stop -= 1;
    }
    let mut start = stop;
    while start > 0 && is_ident(src[start - 1]) {
        start -= 1;
    }
    String::from_utf8_lossy(&src[start..stop]).into_owned()
}

/// The index just past a string literal that starts with the `"` at `at`.
fn skip_string(src: &[u8], at: usize) -> usize {
    let mut i = at + 1;
    while i < src.len() {
        match src[i] {
            b'\\' => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    src.len()
}

/// The index just past a raw string `r#"..."#` that starts with the `r` at
/// `at`, or `None` when `at` does not start one.
fn skip_raw_string(src: &[u8], at: usize) -> Option<usize> {
    let mut i = at + 1;
    let mut hashes = 0;
    while i < src.len() && src[i] == b'#' {
        hashes += 1;
        i += 1;
    }
    if src.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    while i < src.len() {
        if src[i] == b'"'
            && src[i + 1..]
                .iter()
                .take(hashes)
                .filter(|b| **b == b'#')
                .count()
                == hashes
        {
            return Some(i + 1 + hashes);
        }
        i += 1;
    }
    Some(src.len())
}

/// The index just past a char literal at `at`, or `None` for a lifetime.
fn skip_char(source: &str, at: usize) -> Option<usize> {
    let src = source.as_bytes();
    if src.get(at + 1) == Some(&b'\\') {
        let mut i = at + 2;
        while i < src.len() && src[i] != b'\'' {
            i += 1;
        }
        return Some(i + 1);
    }
    let width = source[at + 1..].chars().next()?.len_utf8();
    (src.get(at + 1 + width) == Some(&b'\'')).then_some(at + 2 + width)
}

/// Does the `(` at `open` start an audit write? The path must not be the
/// tail of a longer name such as `myaudit::log(`.
fn is_audit_call(source: &str, open: usize) -> bool {
    let through = &source[..=open];
    CALLS.iter().any(|call| {
        through
            .strip_suffix(call)
            .is_some_and(|before| !before.ends_with(|c: char| c.is_alphanumeric() || c == '_'))
    })
}

/// After the `)` at `close`, does the call end in `.ok()`, with or without
/// `.await` first?
fn dropped_with_ok(src: &[u8], close: usize) -> bool {
    let rest: String = String::from_utf8_lossy(&src[close + 1..])
        .chars()
        .take(200)
        .filter(|c| !c.is_whitespace())
        .collect();
    let rest = rest.strip_prefix(".await").unwrap_or(&rest);
    rest.starts_with(".ok()")
}

/// Every audit write in `source` that is spawned or discarded, with its
/// 1-based line. Items marked `#[cfg(test)]` are skipped.
fn scan(source: &str) -> Vec<(usize, Finding)> {
    let src = source.as_bytes();
    let mut findings = Vec::new();
    let mut stack = vec![Frame {
        delim: 0,
        callee: String::new(),
        statement: 0,
        test: false,
        audit_line: None,
    }];
    let mut test_item_pending = false;
    let mut line = 1;
    let mut i = 0;
    while i < src.len() {
        let byte = src[i];
        let next = src.get(i + 1).copied();
        let after_ident = i > 0 && is_ident(src[i - 1]);
        match byte {
            b'\n' => {
                line += 1;
                i += 1;
                continue;
            }
            b'/' if next == Some(b'/') => {
                while i < src.len() && src[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if next == Some(b'*') => {
                let end = source[i + 2..]
                    .find("*/")
                    .map_or(src.len(), |at| i + 4 + at);
                line += source[i..end].matches('\n').count();
                i = end;
                continue;
            }
            b'"' => {
                let end = skip_string(src, i);
                line += source[i..end].matches('\n').count();
                i = end;
                continue;
            }
            b'r' if !after_ident && matches!(next, Some(b'"' | b'#')) => {
                if let Some(end) = skip_raw_string(src, i) {
                    line += source[i..end].matches('\n').count();
                    i = end;
                    continue;
                }
            }
            b'\'' => {
                if let Some(end) = skip_char(source, i) {
                    i = end;
                    continue;
                }
            }
            b'#' if source[i..].starts_with("#[cfg(test)]") => {
                test_item_pending = true;
                i += "#[cfg(test)]".len();
                continue;
            }
            b'(' | b'[' | b'{' => {
                let parent_test = stack.last().is_some_and(|frame| frame.test);
                let test = parent_test || (byte == b'{' && test_item_pending);
                if byte == b'{' {
                    test_item_pending = false;
                }
                let audit_line = (byte == b'(' && is_audit_call(source, i)).then_some(line);
                if let Some(at) = audit_line
                    && !test
                {
                    let current = stack.last().expect("root frame");
                    let statement = source[current.statement..i].trim_start();
                    if stack
                        .iter()
                        .any(|frame| frame.delim == b'(' && SPAWNS.contains(&frame.callee.as_str()))
                    {
                        findings.push((at, Finding::Spawned));
                    } else if statement.starts_with("let _") {
                        findings.push((at, Finding::Discarded));
                    }
                }
                stack.push(Frame {
                    delim: byte,
                    callee: if byte == b'(' {
                        ident_before(src, i)
                    } else {
                        String::new()
                    },
                    statement: i + 1,
                    test,
                    audit_line,
                });
            }
            b')' | b']' | b'}' => {
                if stack.len() > 1 {
                    let frame = stack.pop().expect("open frame");
                    if let Some(at) = frame.audit_line
                        && !frame.test
                        && dropped_with_ok(src, i)
                        && !findings.contains(&(at, Finding::Spawned))
                        && !findings.contains(&(at, Finding::Discarded))
                    {
                        findings.push((at, Finding::Discarded));
                    }
                }
                if byte == b'}'
                    && let Some(parent) = stack.last_mut()
                {
                    parent.statement = i + 1;
                }
            }
            b';' => {
                test_item_pending = false;
                if let Some(frame) = stack.last_mut() {
                    frame.statement = i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    findings
}

/// A file or directory that holds only test code, by its name.
fn is_test_path(path: &Path) -> bool {
    path.components().any(|component| {
        let name = component.as_os_str().to_string_lossy();
        let stem = name.strip_suffix(".rs").unwrap_or(&name);
        stem == "tests"
            || stem == "test_support"
            || stem.ends_with("_tests")
            || stem.ends_with("_test")
            || stem.starts_with("tests_")
    })
}

/// Every `.rs` file under `root` that is not test code by its path.
fn sources(root: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(root).expect("source directory") {
        let path = entry.expect("source entry").path();
        let relative = path.strip_prefix(root).unwrap_or(&path);
        if is_test_path(relative) {
            continue;
        }
        if path.is_dir() {
            sources(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

#[test]
fn no_audit_write_is_spawned_or_discarded() {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut roots = vec![engine.join("src")];
    for entry in std::fs::read_dir(engine.join("crates")).expect("crates directory") {
        let src = entry.expect("crate entry").path().join("src");
        if src.is_dir() {
            roots.push(src);
        }
    }
    let mut files = Vec::new();
    for root in &roots {
        sources(root, &mut files);
    }
    let mut found = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("source file");
        for (line, finding) in scan(&source) {
            let shown = file.strip_prefix(engine).unwrap_or(&file);
            found.push(format!(
                "{}:{line}: {}",
                shown.display().to_string().replace('\\', "/"),
                finding.describe()
            ));
        }
    }
    found.sort();
    assert!(
        found.is_empty(),
        "{} audit writes can be lost while their change stands:\n{}",
        found.len(),
        found.join("\n")
    );
}

#[test]
fn the_scan_names_spawned_and_discarded_audit_writes() {
    let call = CALLS[1];
    let call_in = CALLS[0];
    let source = format!(
        "fn handler() {{
    tokio::spawn(async move {{
        sakka_db::{call}&pool, None).await.unwrap();
    }});
    let _ = sakka_db::{call}&pool, None).await;
    let _ignored = {call}&pool).await;
    sakka_db::{call}&pool).await.ok();
    tokio::task::spawn_blocking(move || {call}&pool));
    sakka_db::{call}&pool).await?;
    sakka_db::{call_in}&mut tx, None).await?;
    if let Err(error) = {call}&pool).await {{ warn(error); }}
    let text = \"tokio::spawn({call}x))\";
    // let _ = {call}&pool).await;
    myaudit::log(&pool).await;
}}
#[cfg(test)]
mod tests {{
    fn t() {{ let _ = {call}&pool).await; }}
}}
"
    );
    assert_eq!(
        scan(&source),
        [
            (3, Finding::Spawned),
            (5, Finding::Discarded),
            (6, Finding::Discarded),
            (7, Finding::Discarded),
            (8, Finding::Spawned),
        ]
    );
}

#[test]
fn test_paths_are_skipped_by_name() {
    for path in [
        "api/tests.rs",
        "api/auth/lifetime_tests.rs",
        "api/private_space_authority_tests/administration.rs",
        "api/rbac_http_test/admin_controls.rs",
        "test_support.rs",
    ] {
        assert!(is_test_path(Path::new(path)), "{path}");
    }
    for path in ["api/auth.rs", "api/testing_tools.rs", "api/latest.rs"] {
        assert!(!is_test_path(Path::new(path)), "{path}");
    }
}
