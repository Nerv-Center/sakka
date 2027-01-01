//! Whole-state snapshots: every row of every table in a world's main and
//! firewall databases, and every file under the project directory with a
//! content hash, taken once the site build queue is idle. Rows are rendered
//! as text by the database and sorted, so two dumps of the same state
//! compare equal. A diff names the tables and files that changed. On
//! PostgreSQL the restored worlds of one fixture dump the tables of a list
//! they share, which release checks (see [`TableLists`]).

use super::restore::Pools;
use super::world::World;
use crate::api::captured_worlds::BUILD_IDLE_WAIT;
use crate::project_lock::{LOCK_POLL, STORE};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::OnceCell;

/// Columns left out of every dump, as `(table, column)`. An entry belongs
/// here only when the column changes during a request whose write was
/// refused.
///
/// - `api_tokens.last_used_at`: token authentication sets it on every
///   request it admits, before the handler runs.
const IGNORED_COLUMNS: &[(&str, &str)] = &[("api_tokens", "last_used_at")];

/// Tables left out of every dump, on the same rule.
///
/// - `auth_quota`: a request that checks a password counts as a sign-in
///   attempt before its handler runs.
const IGNORED_TABLES: &[&str] = &["auth_quota"];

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

/// Pseudo-table of a complete dump that holds the database's sequence
/// positions, one `name=value` row each.
const SEQUENCES: &str = "(sequences)";

/// What a dump leaves out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    /// The columns, tables and files listed above, which a refused request
    /// may change. A diff of two such dumps also skips the removed rows of
    /// `RELEASED_ON_REFUSAL`.
    Compared,
    /// Only `IGNORED_COLUMNS` and `IGNORED_TABLES`, which change before the
    /// handler runs, for requests that should change nothing at all.
    Admitted,
    /// Nothing: every row, sequence position and file.
    Everything,
}

#[derive(Clone, PartialEq, Eq)]
pub(in crate::api) struct Snapshot {
    /// `pool name -> table -> sorted rendered rows`.
    tables: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    /// Relative path -> SHA-256 of the content.
    files: BTreeMap<String, String>,
    scope: Scope,
}

/// What differs between two snapshots.
#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::api) struct Changes {
    /// `pool.table: +added -removed`.
    pub(super) tables: Vec<String>,
    /// `+path`, `-path` or `~path`.
    pub(super) files: Vec<String>,
}

impl Changes {
    pub(in crate::api) fn is_empty(&self) -> bool {
        self.tables.is_empty() && self.files.is_empty()
    }

    /// Each changed table and file, as `Display` lists them.
    pub(in crate::api) fn lines(&self) -> impl Iterator<Item = &str> {
        self.tables
            .iter()
            .chain(self.files.iter())
            .map(String::as_str)
    }
}

impl std::fmt::Display for Changes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_empty() {
            return f.write_str("-");
        }
        f.write_str(&self.lines().collect::<Vec<_>>().join(", "))
    }
}

/// Where the snapshots of a world read its databases, and the table lists
/// they share, if any.
#[derive(Clone)]
pub(super) struct Source {
    pools: Pools,
    /// None: every snapshot lists the tables there are.
    tables: Option<TableLists>,
}

impl Source {
    /// A source reading `pools` whose every snapshot lists the tables there
    /// are, for a built world.
    pub(super) fn listing_each_time(pools: Pools) -> Self {
        Self {
            pools,
            tables: None,
        }
    }
}

/// The tables of the main and firewall databases that the restored worlds
/// of one fixture share on PostgreSQL, each listed by the first snapshot
/// that reads it. Only migrations create tables, and they run when a world
/// is built, so every world one fixture restores holds the tables of the
/// first. Every restore writes into the same schemas and refills only the
/// captured tables, so a table a run adds is still there when the fixture
/// ends, and [`TableLists::changed`] finds it then.
///
/// SQLite fixtures share no lists: a SQLite snapshot reads the tables with
/// their columns, in the query it needs anyway, and a SQLite restore makes
/// new databases, so a table a run adds is gone before the fixture ends.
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
            tables: Some(self.clone()),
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
        Self::dump(&world.state, world.snapshot_source(), Scope::Compared).await
    }

    /// Dump every table and file but the columns and tables that change before
    /// a handler runs, for requests that should change nothing at all.
    pub(super) async fn admitted(world: &World) -> Self {
        Self::dump(&world.state, world.snapshot_source(), Scope::Admitted).await
    }

    /// [`Self::admitted`] for a world this harness did not build, listing the
    /// tables there are.
    pub(in crate::api) async fn of_state(state: &crate::serve::AppState) -> Self {
        let source = Source::listing_each_time(Pools::of(state));
        Self::dump(state, &source, Scope::Admitted).await
    }

    /// Dump everything: the ignored columns, tables and files, and each
    /// database's sequence positions.
    pub(super) async fn complete(world: &World) -> Self {
        Self::dump(&world.state, world.snapshot_source(), Scope::Everything).await
    }

    async fn dump(state: &crate::serve::AppState, source: &Source, scope: Scope) -> Self {
        tokio::time::timeout(BUILD_IDLE_WAIT, state.build_queue.idle())
            .await
            .expect("site build finished before the snapshot");
        let Source {
            pools,
            tables: lists,
        } = source;
        let mut tables = BTreeMap::new();
        tables.insert(
            "main".to_owned(),
            dump_pool(&pools.main, lists.as_ref().map(|lists| &*lists.main), scope).await,
        );
        tables.insert(
            "firewall".to_owned(),
            dump_pool(
                &pools.firewall,
                lists.as_ref().map(|lists| &*lists.firewall),
                scope,
            )
            .await,
        );
        let project = state.project_dir.clone();
        let files = tokio::task::spawn_blocking(move || {
            dump_files(&project, scope, BUILD_IDLE_WAIT, std::thread::sleep)
        })
        .await
        .expect("file snapshot task")
        .expect("read project files under the shared writer lock");
        Self {
            tables,
            files,
            scope,
        }
    }

    /// Whether a file of this snapshot lies under `prefix`, a path relative
    /// to the project directory with `/` separators.
    pub(super) fn has_file_under(&self, prefix: &str) -> bool {
        self.files.keys().any(|path| path.starts_with(prefix))
    }

    /// Changes from `self` to `after`.
    pub(in crate::api) fn diff(&self, after: &Snapshot) -> Changes {
        debug_assert_eq!(self.scope, after.scope, "snapshots of different scopes");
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
                    if added == 0
                        && self.scope == Scope::Compared
                        && RELEASED_ON_REFUSAL.contains(&table.as_str())
                    {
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

/// Every row of every table in the database `pool` reaches, and with
/// [`Scope::Everything`] its sequence positions. `listed` is the table list
/// the snapshot shares with others, if any.
async fn dump_pool(
    pool: &sakka_db::Pool,
    listed: Option<&OnceCell<Vec<String>>>,
    scope: Scope,
) -> BTreeMap<String, Vec<String>> {
    let mut dump = table_rows(pool, listed, scope).await;
    if scope == Scope::Everything {
        dump.insert(SEQUENCES.to_owned(), sequence_positions(pool).await);
    }
    dump
}

/// Every row of every table in the database `pool` reaches and its
/// sequence positions, each rendered as text by the database.
pub(in crate::api) async fn every_row(pool: &sakka_db::Pool) -> Vec<String> {
    dump_pool(pool, None, Scope::Everything)
        .await
        .into_values()
        .flatten()
        .collect()
}

/// Whether a dump in `scope` reads `table`.
fn dumped(table: &str, scope: Scope) -> bool {
    scope == Scope::Everything || !IGNORED_TABLES.contains(&table)
}

/// On SQLite only [`TableLists::changed`] calls this, and SQLite fixtures
/// share no table lists: it exists so that code builds for both databases.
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

/// Every row of every table, sorted, in two queries: the columns of every
/// table, which also says which tables there are, then the rows of every
/// table. Each query is a round trip to the connection's worker thread, and
/// two queries per table made the dumps the largest cost of a SQLite fixture
/// run. `listed` is always None on SQLite (see [`TableLists`]).
#[cfg(feature = "sqlite")]
async fn table_rows(
    pool: &sakka_db::Pool,
    _listed: Option<&OnceCell<Vec<String>>>,
    scope: Scope,
) -> BTreeMap<String, Vec<String>> {
    let columns: Vec<(String, String)> = sqlx::query_as(
        "SELECT m.name, p.name FROM sqlite_master m, pragma_table_info(m.name) p \
         WHERE m.type = 'table' AND m.name NOT LIKE 'sqlite_%' ORDER BY m.name, p.cid",
    )
    .fetch_all(pool)
    .await
    .expect("list columns");
    let mut dump: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut rendered: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (table, column) in &columns {
        if !dumped(table, scope) {
            continue;
        }
        dump.entry(table.clone()).or_default();
        if !ignored_columns(table, scope).contains(column) {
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
        dump.get_mut(&table)
            .expect("a table the columns named")
            .push(row);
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

/// Every row of every table, sorted, in one query: one round trip per
/// database instead of one per table. The tables are the `listed` ones,
/// which the first dump that reads them lists, or else listed now.
#[cfg(feature = "postgres")]
async fn table_rows(
    pool: &sakka_db::Pool,
    listed: Option<&OnceCell<Vec<String>>>,
    scope: Scope,
) -> BTreeMap<String, Vec<String>> {
    let listed_now;
    let all: &[String] = match listed {
        Some(listed) => listed.get_or_init(|| table_names(pool)).await,
        None => {
            listed_now = table_names(pool).await;
            &listed_now
        }
    };
    let tables: Vec<&String> = all.iter().filter(|table| dumped(table, scope)).collect();
    let mut dump: BTreeMap<String, Vec<String>> = tables
        .iter()
        .map(|table| ((*table).clone(), Vec::new()))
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

fn lock_for_file_snapshot(
    project: &Path,
    wait: Duration,
    mut pause: impl FnMut(Duration),
) -> io::Result<Option<File>> {
    let file = match File::open(project.join(STORE).join("writer.lock")) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let started = Instant::now();
    loop {
        match fs2::FileExt::try_lock_shared(&file) {
            Ok(()) => return Ok(Some(file)),
            Err(error) => {
                let remaining = wait.saturating_sub(started.elapsed());
                if error.raw_os_error() != fs2::lock_contended_error().raw_os_error()
                    || remaining.is_zero()
                {
                    return Err(error);
                }
                pause(LOCK_POLL.min(remaining));
            }
        }
    }
}

fn dump_files(
    project: &Path,
    scope: Scope,
    lock_wait: Duration,
    pause: impl FnMut(Duration),
) -> io::Result<BTreeMap<String, String>> {
    // Queued Git can still hold the writer lock after builds go idle. On Windows,
    // its exclusive lock also prevents reading writer.lock for the snapshot.
    let _writer_lock = lock_for_file_snapshot(project, lock_wait, pause)?;
    let mut files = BTreeMap::new();
    for entry in walkdir::WalkDir::new(project).sort_by_file_name() {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(project)
            .map_err(io::Error::other)?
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
        let bytes = std::fs::read(entry.path()).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("read project file {relative}: {error}"),
            )
        })?;
        let digest = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        files.insert(relative, digest);
    }
    Ok(files)
}

#[test]
fn file_snapshot_respects_the_writer_lock_and_compares_its_contents() {
    let project = tempfile::tempdir().unwrap();
    let project = project.path();
    let relative = ".sakka-mutations/writer.lock";
    let lock_path = project.join(relative);
    let dump = || {
        dump_files(project, Scope::Compared, Duration::ZERO, |_| {
            panic!("a zero wait budget must not pause")
        })
    };

    assert!(dump().unwrap().is_empty());
    assert!(!project.join(".sakka-mutations").exists());

    std::fs::create_dir(lock_path.parent().unwrap()).unwrap();
    std::fs::write(&lock_path, b"before").unwrap();
    let writer = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&lock_path)
        .unwrap();
    fs2::FileExt::try_lock_exclusive(&writer).unwrap();
    let blocked = dump().unwrap_err();
    assert_eq!(
        blocked.raw_os_error(),
        fs2::lock_contended_error().raw_os_error()
    );
    let mut pauses = 0;
    let retried = dump_files(project, Scope::Compared, BUILD_IDLE_WAIT, |_| {
        pauses += 1;
        assert_eq!(pauses, 1);
        fs2::FileExt::unlock(&writer).unwrap();
    })
    .unwrap();
    assert_eq!(pauses, 1);

    fs2::FileExt::try_lock_shared(&writer).unwrap();
    let before = dump().unwrap();
    assert_eq!(retried, before);
    fs2::FileExt::unlock(&writer).unwrap();
    drop(writer);

    std::fs::write(&lock_path, b"after").unwrap();
    let after = dump().unwrap();
    assert_ne!(before[relative], after[relative]);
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

fn claims(rows: &[&str], scope: Scope) -> Snapshot {
    Snapshot {
        tables: BTreeMap::from([(
            "main".to_owned(),
            BTreeMap::from([(
                "media_uploads".to_owned(),
                rows.iter().map(|row| (*row).to_owned()).collect(),
            )]),
        )]),
        files: BTreeMap::new(),
        scope,
    }
}

#[test]
fn released_claims_are_not_a_change_but_new_claims_are() {
    let snapshot = |rows: &[&str]| claims(rows, Scope::Compared);
    assert!(snapshot(&["a", "b"]).diff(&snapshot(&[])).is_empty());
    assert_eq!(
        snapshot(&["a"]).diff(&snapshot(&["a", "b"])).tables,
        ["main.media_uploads: +1 -0"]
    );
}

#[test]
fn a_released_claim_is_a_change_when_nothing_was_refused() {
    let snapshot = |rows: &[&str]| claims(rows, Scope::Admitted);
    assert_eq!(
        snapshot(&["a", "b"]).diff(&snapshot(&["a"])).tables,
        ["main.media_uploads: +0 -1"]
    );
}
