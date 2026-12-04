//! The worlds one fixture runs in: one built and captured per preparation,
//! and a world restored from one of them before every run.
//!
//! Building a world (migrations, accounts, password hashes, setup requests)
//! costs most of a run. A restore gives a run what a new build would:
//! - databases equal to the captured world's when it was captured: on SQLite
//!   new in-memory databases loaded with the captured images, on PostgreSQL
//!   the fixture's world schemas emptied and refilled from the captured
//!   copies, sequence positions included;
//! - a new project directory holding a copy of the captured world's files,
//!   so every process-wide map keyed by project path starts empty;
//! - a new `AppState` and router, so every in-memory cache, limiter and queue
//!   starts as `AppState` construction leaves it.
//!
//! Every restore of a fixture writes into the databases of the first world
//! it captured. While a world is restored or a later preparation's world is
//! built and captured, the previous run's pools are still open, so on
//! PostgreSQL a fixture holds up to two worlds' main and firewall pools, at
//! most 4 connections each, plus the base schema's pool and the fixture's
//! own pools on the first world's databases. A fixture restores and
//! snapshots one world at a time, so those three hold one connection each:
//! at most 19. A run's lock watch and the creation of a world's fixture
//! schema each add one connection for a while, so a fixture holds at most
//! 21. `.woodpecker/postgres.yml` sizes the test database for eight
//! fixtures at once.
//!
//! On PostgreSQL, restores load and restored worlds' snapshots read through
//! the fixture's own pools, which stay open from the first capture to
//! release. Every new connection starts a server process that fills its
//! catalog caches and plans each statement anew, and a run's own pools are
//! new each run. The fixture's pools are never handed to a run's `AppState`,
//! so closing a run's pools still stops what that run left behind. They
//! reach whichever world was restored last, so a restored world's snapshots
//! show that world only until the next restore.
//!
//! In-memory effects of the setup requests are not carried over. The session
//! cache, the only in-memory record of who is signed in, is written after
//! each database check and read only for its generation counters, so it
//! decides nothing a request is allowed to do.
//!
//! Before a restore, the pools of the run before it are closed. A task that
//! run spawned and left running then fails on the closed pool instead of
//! writing into the next run.
//!
//! A restored world's rows keep the timestamps they had at capture, so
//! time-limited state a setup wrote ages across a fixture's runs. A restore
//! later than [`CAPTURE_MAX_AGE`] after its capture fails, so expired state
//! never passes as a refusal.

use super::fixtures_access::INVESTIGATION_GRANT_SECONDS;
use super::snapshot::{BUILD_IDLE_WAIT, Source, TableLists};
use super::world::{Account, Actor, World, copy_tree};
use std::collections::HashMap;
use std::time::Duration;
use tempfile::TempDir;

#[cfg(feature = "postgres")]
mod postgres;
#[cfg(feature = "postgres")]
use postgres as backend;
#[cfg(feature = "sqlite")]
mod sqlite;
#[cfg(feature = "sqlite")]
use sqlite as backend;

/// Longest wait for the previous run's database connections to be returned
/// once its pools are closed.
const FENCE_WAIT: Duration = Duration::from_secs(40);

/// Longest time a restore may come after its capture: half the shortest
/// lifetime of time-limited state a fixture setup writes, the investigation
/// grant's. The other half is left for the run after the restore. Every
/// other such lifetime is longer: sessions 7 days, invitations at least
/// 1 hour, post document due dates 1 day.
const CAPTURE_MAX_AGE: Duration =
    Duration::from_secs(INVESTIGATION_GRANT_SECONDS.unsigned_abs() / 2);

/// The main and firewall databases of one world.
#[derive(Clone)]
pub(super) struct Pools {
    pub(super) main: sakka_db::Pool,
    pub(super) firewall: sakka_db::Pool,
}

impl Pools {
    /// The pools `state` runs on.
    pub(super) fn of(state: &crate::serve::AppState) -> Self {
        Self {
            main: state.pool.clone(),
            firewall: state.firewall_pool.clone(),
        }
    }
}

/// The captured worlds of one fixture.
pub(super) struct Worlds {
    /// Every captured world's database contents.
    store: backend::Store,
    captured: Vec<Captured>,
    /// Pools of the first captured world. Every restore opens new pools like
    /// these, on the same databases.
    target: Option<Pools>,
    /// Pools of the world handed out last, closed before the next restore.
    previous: tokio::sync::Mutex<Option<Pools>>,
    /// What the restored worlds share on PostgreSQL. None on SQLite, where a
    /// restore makes new in-memory databases only the run's own pools reach.
    shared: Option<Shared>,
}

/// What the restored worlds of a PostgreSQL fixture share.
struct Shared {
    /// Pools on the first captured world's databases, open from the first
    /// capture to release, that restores load and snapshots read through.
    pools: Pools,
    /// The table lists of those snapshots.
    tables: TableLists,
}

/// One world of a [`Worlds`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct WorldId(usize);

/// A captured world's files, recorded values and database contents.
struct Captured {
    files: TempDir,
    accounts: Vec<(Actor, Account)>,
    values: HashMap<&'static str, String>,
    api_token_hash: String,
    databases: backend::Base,
    captured_at: std::time::Instant,
}

impl Worlds {
    pub(super) fn new() -> Self {
        Self {
            store: backend::Store::new(),
            captured: Vec::new(),
            target: None,
            previous: tokio::sync::Mutex::new(None),
            shared: None,
        }
    }

    /// Capture `world` once no site build is running (`wait_for_builds`).
    pub(super) async fn capture(&mut self, world: World) -> WorldId {
        wait_for_builds(&world).await;
        let pools = Pools::of(&world.state);
        let first = self.target.is_none();
        let target = self.target.get_or_insert_with(|| pools.clone());
        let databases = self
            .store
            .capture(self.captured.len(), &pools, target)
            .await;
        let files = TempDir::new().expect("base directory");
        copy_tree(world.directory(), files.path());
        let api_token_hash = world
            .state
            .api_token_hash
            .clone()
            .expect("a built world has a global API token hash");
        let accounts = world.accounts().to_vec();
        let values = world.values();
        drop(world);
        if first {
            // Restores write into these databases; their pools stay open
            // until the first restore opens new ones.
            *self.previous.get_mut() = Some(pools);
            self.shared = backend::fixture_pools(target).await.map(|pools| Shared {
                pools,
                tables: TableLists::default(),
            });
        } else {
            close(pools).await;
        }
        self.captured.push(Captured {
            files,
            accounts,
            values,
            api_token_hash,
            databases,
            captured_at: std::time::Instant::now(),
        });
        WorldId(self.captured.len() - 1)
    }

    /// A world equal to captured world `id`. Closes the pools of the world
    /// handed out before it first.
    pub(super) async fn restore(&self, id: WorldId) -> World {
        let captured = &self.captured[id.0];
        check_capture_age(captured.captured_at.elapsed());
        let target = self.target.as_ref().expect("a captured world");
        let mut previous = self.previous.lock().await;
        // The new pools connect before the old ones close, so a PostgreSQL
        // world schema always has a session named after it and the cleanup
        // of abandoned fixture schemas leaves it alone.
        let pools = backend::open(target).await;
        if let Some(old) = previous.take() {
            close(old).await;
        }
        let (through, snapshot_source) = match &self.shared {
            Some(shared) => (&shared.pools, shared.tables.source(&shared.pools)),
            None => (&pools, Source::listing_each_time(pools.clone())),
        };
        captured.databases.load(through).await;
        let directory = TempDir::new().expect("project directory");
        copy_tree(captured.files.path(), directory.path());
        let state = crate::api::rbac_http_test::state_over(
            directory.path(),
            pools.main.clone(),
            pools.firewall.clone(),
            captured.api_token_hash.clone(),
        );
        *previous = Some(pools);
        World::restored(
            directory,
            state,
            captured.accounts.clone(),
            captured.values.clone(),
            snapshot_source,
        )
    }

    /// Close the pools of the world handed out last and remove the captured
    /// databases, on PostgreSQL the captured worlds' schemas too. A fixture
    /// that panics skips this; the store then removes its captured copies
    /// when it is dropped, and the worlds' schemas are left to the cleanup
    /// of abandoned fixture schemas.
    ///
    /// Fails, after removing everything, when on PostgreSQL the tables of
    /// the restored worlds' databases are no longer the ones their snapshots
    /// listed (see [`TableLists`]).
    pub(super) async fn release(mut self) {
        if let Some(last) = self.previous.get_mut().take() {
            close(last).await;
        }
        let mut changed = Vec::new();
        if let Some(shared) = self.shared.take() {
            changed = shared.tables.changed(&shared.pools).await;
            close(shared.pools).await;
        }
        self.store.release().await;
        assert!(
            changed.is_empty(),
            "the tables of the restored worlds changed after their snapshots listed them: {}",
            changed.join("; ")
        );
    }
}

/// Panic when a restore comes later than [`CAPTURE_MAX_AGE`] after its
/// capture.
fn check_capture_age(age: Duration) {
    assert!(
        age <= CAPTURE_MAX_AGE,
        "restoring a world captured {}s ago, over the {}s limit: the investigation grant \
         a setup wrote lasts {INVESTIGATION_GRANT_SECONDS}s from capture, and an expired \
         grant would pass as a refusal",
        age.as_secs(),
        CAPTURE_MAX_AGE.as_secs()
    );
}

#[test]
fn a_restore_at_the_age_limit_is_allowed() {
    check_capture_age(CAPTURE_MAX_AGE);
}

#[test]
#[should_panic(expected = "over the 1500s limit")]
fn a_restore_past_the_age_limit_is_refused() {
    check_capture_age(CAPTURE_MAX_AGE + Duration::from_secs(1));
}

/// Wait until no site build is running in `world`. Every commit a handler
/// queues is awaited before it answers, so none is pending either.
pub(super) async fn wait_for_builds(world: &World) {
    tokio::time::timeout(BUILD_IDLE_WAIT, world.state.build_queue.idle())
        .await
        .unwrap_or_else(|_| panic!("a site build was still running after {BUILD_IDLE_WAIT:?}"));
}

/// Close both pools and wait until every connection is returned.
async fn close(pools: Pools) {
    tokio::time::timeout(FENCE_WAIT, async {
        pools.main.close().await;
        pools.firewall.close().await;
    })
    .await
    .unwrap_or_else(|_| {
        panic!("database connections were still in use {FENCE_WAIT:?} after their pools closed")
    });
}

/// Each of two captured worlds is restored equal to itself in every row,
/// sequence position and file, also after the run before it wrote to all
/// three, and that run's databases refuse further writes.
#[tokio::test]
async fn a_restore_brings_back_every_row_sequence_and_file() {
    use super::snapshot::Snapshot;

    let mut worlds = Worlds::new();
    let plain = World::build().await;
    wait_for_builds(&plain).await;
    let plain_snapshot = Snapshot::complete(&plain).await;
    let plain_times = modified_times(plain.directory());
    let plain_id = worlds.capture(plain).await;
    let changed = World::build().await;
    write_everywhere(&changed).await;
    let changed_snapshot = Snapshot::complete(&changed).await;
    let changed_id = worlds.capture(changed).await;
    assert!(
        plain_snapshot != changed_snapshot,
        "the two captured worlds are equal"
    );

    let first = worlds.restore(plain_id).await;
    let restored_times = modified_times(first.directory());
    let moved: Vec<_> = plain_times
        .iter()
        .filter(|(path, time)| restored_times.get(*path) != Some(*time))
        .map(|(path, _)| path)
        .collect();
    assert!(
        moved.is_empty(),
        "restored files with another modification time: {moved:?}"
    );
    let restored = Snapshot::complete(&first).await;
    assert!(
        restored == plain_snapshot,
        "first restore differs: {}",
        plain_snapshot.diff(&restored)
    );
    crate::mutation_store::recovery::recover(&first.state.project_dir, &first.state.pool)
        .await
        .expect("the restored project's mutation store opens");

    write_everywhere(&first).await;
    let written = plain_snapshot.diff(&Snapshot::complete(&first).await);
    for table in [
        "main.users",
        "main.sessions",
        "main.(sequences)",
        "firewall.allowlist",
    ] {
        assert!(
            written.tables.iter().any(|name| name.starts_with(table)),
            "the writes left {table} unchanged: {written}"
        );
    }

    let second = worlds.restore(changed_id).await;
    assert!(matches!(
        sqlx::query("DELETE FROM users")
            .execute(&first.state.pool)
            .await,
        Err(sqlx::Error::PoolClosed)
    ));
    assert!(matches!(
        sqlx::query("DELETE FROM allowlist")
            .execute(&first.state.firewall_pool)
            .await,
        Err(sqlx::Error::PoolClosed)
    ));
    let restored = Snapshot::complete(&second).await;
    assert!(
        restored == changed_snapshot,
        "restore of the second world differs: {}",
        changed_snapshot.diff(&restored)
    );

    let third = worlds.restore(plain_id).await;
    let restored = Snapshot::complete(&third).await;
    assert!(
        restored == plain_snapshot,
        "restore after writes differs: {}",
        plain_snapshot.diff(&restored)
    );
    drop((first, second, third));
    worlds.release().await;
}

/// Add table `name`, holding one row, to the database `pool` reaches.
async fn add_table(pool: &sakka_db::Pool, name: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "CREATE TABLE {name} (v integer); INSERT INTO {name} VALUES (1)"
    )))
    .execute(pool)
    .await
    .expect("add a table");
}

/// Fail unless `changes` names `table` as changed.
fn assert_changed(changes: &super::snapshot::Changes, table: &str) {
    assert!(
        changes
            .tables
            .iter()
            .any(|change| change.starts_with(&format!("{table}:"))),
        "{table} is not a change: {changes}"
    );
}

/// A table added to a built world after its first snapshot shows, with its
/// row, in the next one.
#[tokio::test]
async fn a_built_world_snapshot_sees_a_table_added_after_an_earlier_one() {
    use super::snapshot::Snapshot;

    let world = World::build().await;
    let before = Snapshot::take(&world).await;
    add_table(&world.state.firewall_pool, "waw_added").await;
    assert_changed(
        &before.diff(&Snapshot::take(&world).await),
        "firewall.waw_added",
    );
}

/// On SQLite a table a run adds to its restored world shows, with its row,
/// in that run's next snapshot. A restore makes new databases, so nothing
/// a run adds outlives it for release to find.
#[cfg(feature = "sqlite")]
#[tokio::test]
async fn a_restored_world_snapshot_sees_a_table_added_after_an_earlier_one() {
    use super::snapshot::Snapshot;

    let mut worlds = Worlds::new();
    let id = worlds.capture(World::build().await).await;
    let world = worlds.restore(id).await;
    let before = Snapshot::take(&world).await;
    add_table(&world.state.firewall_pool, "waw_added").await;
    assert_changed(
        &before.diff(&Snapshot::take(&world).await),
        "firewall.waw_added",
    );
    drop(world);
    worlds.release().await;
}

/// On PostgreSQL a table the last run adds to the main database after the
/// snapshots listed its tables fails release, which names it.
#[cfg(feature = "postgres")]
#[tokio::test]
#[should_panic(expected = "waw_added")]
async fn release_refuses_a_table_the_last_run_added() {
    use super::snapshot::Snapshot;

    let mut worlds = Worlds::new();
    let id = worlds.capture(World::build().await).await;
    let world = worlds.restore(id).await;
    Snapshot::take(&world).await;
    add_table(&world.state.pool, "waw_added").await;
    drop(world);
    worlds.release().await;
}

/// On PostgreSQL every restore writes into the same schemas and refills
/// only the captured tables, so a table an earlier run adds to the firewall
/// database is still there at release, which fails and names it.
#[cfg(feature = "postgres")]
#[tokio::test]
#[should_panic(expected = "waw_added")]
async fn release_refuses_a_table_an_earlier_run_added() {
    use super::snapshot::Snapshot;

    let mut worlds = Worlds::new();
    let id = worlds.capture(World::build().await).await;
    let first = worlds.restore(id).await;
    Snapshot::take(&first).await;
    add_table(&first.state.firewall_pool, "waw_added").await;
    drop(first);
    let second = worlds.restore(id).await;
    Snapshot::take(&second).await;
    drop(second);
    worlds.release().await;
}

/// Modification time of every file under `root`, by path relative to it.
fn modified_times(
    root: &std::path::Path,
) -> std::collections::BTreeMap<std::path::PathBuf, std::time::SystemTime> {
    let mut times = std::collections::BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).expect("read directory") {
            let entry = entry.expect("directory entry");
            if entry.file_type().expect("entry type").is_dir() {
                pending.push(entry.path());
            } else {
                let modified = entry
                    .metadata()
                    .expect("file metadata")
                    .modified()
                    .expect("modification time");
                let path = entry.path();
                let relative = path.strip_prefix(root).expect("a path under the root");
                times.insert(relative.to_path_buf(), modified);
            }
        }
    }
    times
}

/// Add and remove rows in both databases, move a sequence, and change and
/// add project files.
async fn write_everywhere(world: &World) {
    let pool = &world.state.pool;
    sakka_db::users::create(
        pool,
        "waw-restore-extra",
        "unused-hash",
        sakka_db::users::Role::User,
    )
    .await
    .expect("add a user");
    sqlx::query("DELETE FROM sessions")
        .execute(pool)
        .await
        .expect("remove the sessions");
    sqlx::query("INSERT INTO allowlist (ip, note) VALUES ('203.0.113.7', 'restore test')")
        .execute(&world.state.firewall_pool)
        .await
        .expect("add an allowlist rule");
    let project = world.directory();
    std::fs::write(project.join("sakka.toml"), "title = \"Changed\"\n").expect("change a file");
    std::fs::write(project.join("added.txt"), "added").expect("add a file");
}
