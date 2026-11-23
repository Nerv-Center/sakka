//! Whole-state snapshots: every row of every table in each database pool of
//! `AppState`, and every file under the project directory with a content
//! hash, taken once the site build queue is idle. Rows are rendered as text by the database and sorted, so two dumps of
//! the same state compare equal. A diff names the tables and files that
//! changed.

use crate::serve::AppState;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Columns left out of every dump, as `(table, column)`. An entry belongs
/// here only when the column changes during a request whose write was
/// refused.
///
/// - `api_tokens.last_used_at`: token authentication sets it on every
///   request it admits, before the handler runs.
const IGNORED_COLUMNS: &[(&str, &str)] = &[("api_tokens", "last_used_at")];

/// Tables left out of every dump, on the same rule. None so far.
const IGNORED_TABLES: &[&str] = &[];

/// Tables whose removed rows are not a change, on the same rule. Rows added
/// to them still count.
///
/// - `media_uploads`: a media request claims its file names before it
///   reaches its last check point, and releases the claims when it is
///   refused. The release is the refused request undoing its own claim.
const RELEASED_ON_REFUSAL: &[&str] = &["media_uploads"];

/// Files under the project directory left out of every dump, by path prefix
/// relative to the project directory, with `/` separators, on the same rule.
/// None so far.
const IGNORED_FILES: &[&str] = &[];

/// File names left out of every dump wherever they are, on the same rule.
///
/// - `.manifest.json`: the local media backend's best-effort checksum
///   manifest. A media copy undone after a refusal deletes the copied file
///   and rewrites the manifest without it. The copied file itself, its
///   variants and the `media` row are still compared.
const IGNORED_FILE_NAMES: &[&str] = &[".manifest.json"];

/// Longest wait for a background site build before a snapshot.
const BUILD_IDLE_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Snapshot {
    /// `pool name -> table -> sorted rendered rows`.
    tables: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    /// Relative path -> SHA-256 of the content.
    files: BTreeMap<String, String>,
}

/// What differs between two snapshots.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Changes {
    /// `pool.table: +added -removed`.
    pub(super) tables: Vec<String>,
    /// `+path`, `-path` or `~path`.
    pub(super) files: Vec<String>,
}

impl Changes {
    pub(super) fn is_empty(&self) -> bool {
        self.tables.is_empty() && self.files.is_empty()
    }
}

impl std::fmt::Display for Changes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_empty() {
            return f.write_str("-");
        }
        let all: Vec<&str> = self
            .tables
            .iter()
            .chain(self.files.iter())
            .map(String::as_str)
            .collect();
        f.write_str(&all.join(", "))
    }
}

impl Snapshot {
    /// Dump every table and file once no site build is running, so the
    /// files a background build writes and locks are settled first.
    pub(super) async fn take(state: &AppState) -> Self {
        tokio::time::timeout(BUILD_IDLE_WAIT, state.build_queue.idle())
            .await
            .expect("site build finished before the snapshot");
        let mut tables = BTreeMap::new();
        tables.insert("main".to_owned(), dump_pool(&state.pool).await);
        tables.insert("firewall".to_owned(), dump_pool(&state.firewall_pool).await);
        let project = state.project_dir.clone();
        let files = tokio::task::spawn_blocking(move || dump_files(&project))
            .await
            .expect("file snapshot task");
        Self { tables, files }
    }

    /// Changes from `self` to `after`.
    pub(super) fn diff(&self, after: &Snapshot) -> Changes {
        let mut changes = Changes::default();
        let pools: BTreeSet<&String> = self.tables.keys().chain(after.tables.keys()).collect();
        let empty = BTreeMap::new();
        for pool in pools {
            let before = self.tables.get(pool).unwrap_or(&empty);
            let now = after.tables.get(pool).unwrap_or(&empty);
            let names: BTreeSet<&String> = before.keys().chain(now.keys()).collect();
            for table in names {
                let old = before.get(table).map(Vec::as_slice).unwrap_or_default();
                let new = now.get(table).map(Vec::as_slice).unwrap_or_default();
                if old != new {
                    let (added, removed) = row_delta(old, new);
                    if added == 0 && RELEASED_ON_REFUSAL.contains(&table.as_str()) {
                        continue;
                    }
                    changes
                        .tables
                        .push(format!("{pool}.{table}: +{added} -{removed}"));
                }
            }
        }
        let paths: BTreeSet<&String> = self.files.keys().chain(after.files.keys()).collect();
        for path in paths {
            match (self.files.get(path), after.files.get(path)) {
                (None, Some(_)) => changes.files.push(format!("+{path}")),
                (Some(_), None) => changes.files.push(format!("-{path}")),
                (Some(old), Some(new)) if old != new => changes.files.push(format!("~{path}")),
                _ => {}
            }
        }
        changes
    }
}

/// Count rows only in `new` and rows only in `old`; both inputs are sorted.
fn row_delta(old: &[String], new: &[String]) -> (usize, usize) {
    let (mut i, mut j, mut added, mut removed) = (0, 0, 0, 0);
    while i < old.len() && j < new.len() {
        match old[i].cmp(&new[j]) {
            std::cmp::Ordering::Equal => {
                i += 1;
                j += 1;
            }
            std::cmp::Ordering::Less => {
                removed += 1;
                i += 1;
            }
            std::cmp::Ordering::Greater => {
                added += 1;
                j += 1;
            }
        }
    }
    (added + new.len() - j, removed + old.len() - i)
}

fn ignored_columns(table: &str) -> Vec<String> {
    IGNORED_COLUMNS
        .iter()
        .filter(|(t, _)| *t == table)
        .map(|(_, column)| (*column).to_owned())
        .collect()
}

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

async fn dump_pool(pool: &sakka_db::Pool) -> BTreeMap<String, Vec<String>> {
    let mut dump = BTreeMap::new();
    for table in table_names(pool).await {
        if IGNORED_TABLES.contains(&table.as_str()) {
            continue;
        }
        let rows = table_rows(pool, &table).await;
        dump.insert(table, rows);
    }
    dump
}

#[cfg(feature = "sqlite")]
async fn table_names(pool: &sakka_db::Pool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' \
         AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )
    .fetch_all(pool)
    .await
    .expect("list tables")
}

#[cfg(feature = "sqlite")]
async fn table_rows(pool: &sakka_db::Pool, table: &str) -> Vec<String> {
    let ignored = ignored_columns(table);
    let columns: Vec<String> =
        sqlx::query_scalar("SELECT name FROM pragma_table_info(?) ORDER BY cid")
            .bind(table)
            .fetch_all(pool)
            .await
            .expect("list columns");
    let rendered: Vec<String> = columns
        .iter()
        .filter(|column| !ignored.contains(column))
        .map(|column| format!("quote({})", quote_ident(column)))
        .collect();
    if rendered.is_empty() {
        return Vec::new();
    }
    let sql = format!(
        "SELECT {} AS r FROM {} ORDER BY r",
        rendered.join(" || ',' || "),
        quote_ident(table)
    );
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .fetch_all(pool)
        .await
        .expect("dump table")
}

#[cfg(feature = "postgres")]
async fn table_names(pool: &sakka_db::Pool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables \
         WHERE table_schema = current_schema() AND table_type = 'BASE TABLE' \
         ORDER BY table_name",
    )
    .fetch_all(pool)
    .await
    .expect("list tables")
}

#[cfg(feature = "postgres")]
async fn table_rows(pool: &sakka_db::Pool, table: &str) -> Vec<String> {
    let sql = format!(
        "SELECT (to_jsonb(t) - $1::text[])::text AS r FROM {} t ORDER BY r",
        quote_ident(table)
    );
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(ignored_columns(table))
        .fetch_all(pool)
        .await
        .expect("dump table")
}

fn dump_files(project: &Path) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    for entry in walkdir::WalkDir::new(project).sort_by_file_name() {
        let entry = entry.expect("walk project directory");
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(project)
            .expect("path under project")
            .to_string_lossy()
            .replace('\\', "/");
        if IGNORED_FILES
            .iter()
            .any(|prefix| relative.starts_with(prefix))
            || IGNORED_FILE_NAMES
                .iter()
                .any(|name| relative.rsplit('/').next() == Some(*name))
        {
            continue;
        }
        let bytes = std::fs::read(entry.path()).expect("read project file");
        let digest = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        files.insert(relative, digest);
    }
    files
}

#[test]
fn row_delta_counts_rows_on_each_side() {
    let old = ["a".to_owned(), "b".to_owned(), "c".to_owned()];
    let new = [
        "b".to_owned(),
        "c".to_owned(),
        "d".to_owned(),
        "e".to_owned(),
    ];
    assert_eq!(row_delta(&old, &new), (2, 1));
    assert_eq!(row_delta(&old, &old), (0, 0));
}

#[test]
fn released_claims_are_not_a_change_but_new_claims_are() {
    let snapshot = |rows: &[&str]| Snapshot {
        tables: BTreeMap::from([(
            "main".to_owned(),
            BTreeMap::from([(
                "media_uploads".to_owned(),
                rows.iter().map(|row| (*row).to_owned()).collect(),
            )]),
        )]),
        files: BTreeMap::new(),
    };
    assert!(snapshot(&["a", "b"]).diff(&snapshot(&[])).is_empty());
    assert_eq!(
        snapshot(&["a"]).diff(&snapshot(&["a", "b"])).tables,
        ["main.media_uploads: +1 -0"]
    );
}
