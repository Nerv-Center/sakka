//! Source scan: rows in `sessions`, `users` and `api_tokens` are inserted only
//! by the admission module, outside test code.

use std::path::{Path, PathBuf};

const TABLES: [&str; 3] = ["sessions", "users", "api_tokens"];

/// Whether `path` (relative, with `/`) may insert these rows.
fn allowed(path: &str) -> bool {
    path.contains("/admission/")
        || path.ends_with("/admission.rs")
        || path.contains("test_support")
        || path.ends_with("/tests.rs")
        || path.contains("/tests/")
        || path.ends_with("_tests.rs")
}

/// The insert statements in `text` that name one of [`TABLES`]: `insert into`,
/// `insert or <word> into` or `replace into`. The text is read as identifier
/// tokens, so whitespace, quotes and a statement starting inside a string
/// literal, as in `sq("INSERT`, do not hide one.
fn inserts(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .collect();
    let mut found = Vec::new();
    for i in 0..words.len() {
        let target = match words[i] {
            "insert" if words.get(i + 1) == Some(&"into") => words.get(i + 2),
            "insert" if words.get(i + 1) == Some(&"or") && words.get(i + 3) == Some(&"into") => {
                words.get(i + 4)
            }
            "replace" if words.get(i + 1) == Some(&"into") => words.get(i + 2),
            _ => None,
        };
        if let Some(target) = target
            && TABLES.contains(target)
        {
            found.push(words[i..(i + 5).min(words.len())].join(" "));
        }
    }
    found
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            walk(&path, out);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("rs" | "sql")
        ) {
            out.push(path);
        }
    }
}

#[test]
fn scanner_finds_each_insert_form() {
    assert_eq!(inserts("INSERT INTO sessions (token) VALUES ($1)").len(), 1);
    assert_eq!(
        inserts(r#"sqlx::query(crate::sq("INSERT INTO sessions (token)"#).len(),
        1
    );
    assert_eq!(inserts(r#"query(sq("INSERT INTO api_tokens"#).len(), 1);
    assert_eq!(inserts("insert\n   into\tusers(id)").len(), 1);
    assert_eq!(inserts("INSERT OR IGNORE INTO api_tokens").len(), 1);
    assert_eq!(inserts("REPLACE INTO \"users\" VALUES").len(), 1);
    assert!(inserts("INSERT INTO user_profiles (id)").is_empty());
    assert!(inserts("INSERT INTO sessions_archive").is_empty());
}

#[test]
fn only_the_admission_module_inserts_credentials_or_accounts() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let roots = [
        crate_dir.join("src"),
        crate_dir.join("migrations-sqlite"),
        crate_dir.join("migrations-pg"),
        crate_dir.join("../../src"),
    ];
    let mut files = Vec::new();
    for root in &roots {
        assert!(root.is_dir(), "{} is missing", root.display());
        walk(root, &mut files);
    }
    assert!(files.len() > 100, "scanned {} files", files.len());
    let mut offending = Vec::new();
    for file in files {
        let relative = file
            .strip_prefix(crate_dir)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        let relative = format!("/{relative}");
        if allowed(&relative) {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        for statement in inserts(&text) {
            offending.push(format!("{relative}: {statement}"));
        }
    }
    assert!(
        offending.is_empty(),
        "inserts outside the admission module:\n{}",
        offending.join("\n")
    );
}
