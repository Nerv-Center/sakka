//! Whole-state snapshots: every row of every table in a world's main and
//! firewall databases, and every file under the project directory with a
//! content hash, taken once the site build queue is idle. Rows are rendered
//! as text by the database and sorted, so two dumps of the same state
//! compare equal. A diff names the tables and files that changed.

use super::restore::Pools;
use super::world::World;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use tokio::sync::OnceCell;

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
pub(super) const BUILD_IDLE_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

/// Pseudo-table of a complete dump that holds the database's sequence
/// positions, one `name=value` row each.
const SEQUENCES: &str = "(sequences)";

/// What a dump leaves out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// The columns, tables and files listed above, which a refused request
    /// may change.
    Compared,
    /// Nothing: every row, sequence position and file.
    Everything,
}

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

/// Where the snapshots of a world read its databases, and the table lists
/// they share.
#[derive(Clone)]
pub(super) struct Source {
    pools: Pools,
    tables: TableLists,
}

/// The tables of a world's main and firewall databases, each listed by the
/// first dump that reads it. Only migrations create tables, and they run
/// when a world is built, so every world one fixture restores holds the
/// tables of the first; [`TableLists::changed`] checks that when the fixture
/// ends.
#[derive(Clone, Default)]
pub(super) struct TableLists {
    main: Arc<OnceCell<Vec<String>>>,
    firewall: Arc<OnceCell<Vec<String>>>,
}

impl TableLists {
    /// A source reading `pools` with these table lists.
    pub(super) fn source(&self, pools: &Pools) -> Source {
        Source {
            pools: pools.clone(),
            tables: self.clone(),
        }
    }

    /// For each listed database whose tables in `pools` differ from its
    /// list, a line naming both. A table added after the list was taken is
    /// in no snapshot, so a write to it would pass unseen.
    pub(super) async fn changed(&self, pools: &Pools) -> Vec<String> {
        let mut changed = Vec::new();
        for (name, listed, pool) in [
            ("main", &self.main, &pools.main),
            ("firewall", &self.firewall, &pools.firewall),
        ] {
            if let Some(listed) = listed.get() {
                let now = table_names(pool).await;
                if &now != listed {
                    changed.push(format!("{name}: listed {listed:?}, now {now:?}"));
                }
            }
        }
        changed
    }
}

impl Snapshot {
    /// Dump every table and file once no site build is running, so the
    /// files a background build writes and locks are settled first.
    pub(super) async fn take(world: &World) -> Self {
        Self::dump(world, Scope::Compared).await
    }

    /// Dump everything: the ignored columns, tables and files, and each
    /// database's sequence positions.
    pub(super) async fn complete(world: &World) -> Self {
        Self::dump(world, Scope::Everything).await
    }

    async fn dump(world: &World, scope: Scope) -> Self {
        let state = &world.state;
        tokio::time::timeout(BUILD_IDLE_WAIT, state.build_queue.idle())
            .await
            .expect("site build finished before the snapshot");
        let Source { pools, tables: lists } = world.snapshot_source();
        let mut tables = BTreeMap::new();
        tables.insert(
            "main".to_owned(),
            dump_pool(&pools.main, &lists.main, scope).await,
        );
        tables.insert(
            "firewall".to_owned(),
            dump_pool(&pools.firewall, &lists.firewall, scope).await,
        );
        let project = state.project_dir.clone();
        let files = tokio::task::spawn_blocking(move || dump_files(&project, scope))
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

fn ignored_columns(table: &str, scope: Scope) -> Vec<String> {
    if scope == Scope::Everything {
        return Vec::new();
    }
    IGNORED_COLUMNS
        .iter()
        .filter(|(t, _)| *t == table)
        .map(|(_, column)| (*column).to_owned())
        .collect()
}

pub(super) fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

async fn dump_pool(
    pool: &sakka_db::Pool,
    listed: &OnceCell<Vec<String>>,
    scope: Scope,
) -> BTreeMap<String, Vec<String>> {
    let tables: Vec<String> = listed
        .get_or_init(|| table_names(pool))
        .await
        .iter()
        .filter(|table| scope == Scope::Everything || !IGNORED_TABLES.contains(&table.as_str()))
        .cloned()
        .collect();
    let mut dump = table_rows(pool, &tables, scope).await;
    if scope == Scope::Everything {
        dump.insert(SEQUENCES.to_owned(), sequence_positions(pool).await);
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

/// Every row of each of `tables`, sorted, in two queries: the columns of
/// every table, then the rows of every table. Each query is a round trip to
/// the connection's worker thread, and two queries per table made the dumps
/// the largest cost of a SQLite fixture run.
#[cfg(feature = "sqlite")]
async fn table_rows(
    pool: &sakka_db::Pool,
    tables: &[String],
    scope: Scope,
) -> BTreeMap<String, Vec<String>> {
    let mut dump: BTreeMap<String, Vec<String>> = tables
        .iter()
        .map(|table| (table.clone(), Vec::new()))
        .collect();
    let columns: Vec<(String, String)> = sqlx::query_as(
        "SELECT m.name, p.name FROM sqlite_master m, pragma_table_info(m.name) p \
         WHERE m.type = 'table' ORDER BY m.name, p.cid",
    )
    .fetch_all(pool)
    .await
    .expect("list columns");
    let mut rendered: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (table, column) in &columns {
        if dump.contains_key(table) && !ignored_columns(table, scope).contains(column) {
            rendered
                .entry(table)
                .or_default()
                .push(format!("quote({})", quote_ident(column)));
        }
    }
    if rendered.is_empty() {
        return dump;
    }
    let selects: Vec<String> = rendered
        .iter()
        .map(|(table, columns)| {
            format!(
                "SELECT {} AS n, {} AS r FROM {}",
                quote_literal(table),
                columns.join(" || ',' || "),
                quote_ident(table)
            )
        })
        .collect();
    // Within each table the rows sort by `r` alone, as a query per table
    // sorts them.
    let sql = format!("{} ORDER BY n, r", selects.join(" UNION ALL "));
    let rows: Vec<(String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_all(pool)
        .await
        .expect("dump tables");
    for (table, row) in rows {
        dump.get_mut(&table).expect("a listed table").push(row);
    }
    dump
}

/// `sqlite_sequence`, which exists once a table with `AUTOINCREMENT` does.
#[cfg(feature = "sqlite")]
async fn sequence_positions(pool: &sakka_db::Pool) -> Vec<String> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'sqlite_sequence')",
    )
    .fetch_one(pool)
    .await
    .expect("look for sqlite_sequence");
    if !exists {
        return Vec::new();
    }
    sqlx::query_scalar("SELECT name || '=' || seq AS r FROM sqlite_sequence ORDER BY r")
        .fetch_all(pool)
        .await
        .expect("read sqlite_sequence")
}

#[cfg(feature = "postgres")]
async fn table_names(pool: &sakka_db::Pool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT tablename::text FROM pg_tables WHERE schemaname = current_schema() ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .expect("list tables")
}

/// Every row of each of `tables`, sorted, in one query: one round trip per
/// database instead of one per table.
#[cfg(feature = "postgres")]
async fn table_rows(
    pool: &sakka_db::Pool,
    tables: &[String],
    scope: Scope,
) -> BTreeMap<String, Vec<String>> {
    let mut dump: BTreeMap<String, Vec<String>> = tables
        .iter()
        .map(|table| (table.clone(), Vec::new()))
        .collect();
    if tables.is_empty() {
        return dump;
    }
    let selects: Vec<String> = tables
        .iter()
        .map(|table| {
            let ignored: Vec<String> = ignored_columns(table, scope)
                .iter()
                .map(|column| quote_literal(column))
                .collect();
            let row = if ignored.is_empty() {
                "to_jsonb(t)".to_owned()
            } else {
                format!("(to_jsonb(t) - ARRAY[{}]::text[])", ignored.join(", "))
            };
            format!(
                "SELECT {}::text AS n, {row}::text AS r FROM {} t",
                quote_literal(table),
                quote_ident(table)
            )
        })
        .collect();
    // Within each table the rows sort by `r` alone, as a query per table
    // sorts them.
    let sql = format!("{} ORDER BY n, r", selects.join(" UNION ALL "));
    let rows: Vec<(String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_all(pool)
        .await
        .expect("dump tables");
    for (table, row) in rows {
        dump.get_mut(&table).expect("a listed table").push(row);
    }
    dump
}

pub(super) fn quote_literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// Each sequence's last value and whether it was handed out, read from the
/// sequence itself: `pg_sequences` shows no value once `setval(.., false)`
/// ran.
#[cfg(feature = "postgres")]
async fn sequence_positions(pool: &sakka_db::Pool) -> Vec<String> {
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT sequencename::text FROM pg_sequences \
         WHERE schemaname = current_schema() ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .expect("list sequences");
    let mut positions = Vec::new();
    for name in names {
        let (value, called): (i64, bool) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT last_value, is_called FROM {}",
            quote_ident(&name)
        )))
        .fetch_one(pool)
        .await
        .expect("read a sequence");
        positions.push(format!("{name}={value},{called}"));
    }
    positions
}

fn dump_files(project: &Path, scope: Scope) -> BTreeMap<String, String> {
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
        if scope == Scope::Compared
            && (IGNORED_FILES
                .iter()
                .any(|prefix| relative.starts_with(prefix))
                || IGNORED_FILE_NAMES
                    .iter()
                    .any(|name| relative.rsplit('/').next() == Some(*name)))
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
