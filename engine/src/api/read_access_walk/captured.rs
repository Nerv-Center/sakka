//! The world of the tests that change their world. Once per test process a
//! seeded world is built and captured once its site builds are idle; each
//! such test gets a restored copy of it. A copy has databases equal to the
//! captured ones, a new project directory holding a copy of the captured
//! files, and a new `AppState` and routers; the values the seeding recorded
//! (sessions, ids, operation ids) are the captured world's.
//!
//! A copy lacks the captured world's in-memory state. Of that, the seeding
//! leaves only the build queue's record of its own builds, which
//! `GET /build/{id}` reads. The route checks, which call it, run on the
//! shared built world (`walk.rs`); the tests given a copy read only builds
//! they start themselves.
//!
//! Rows keep the time they were written, so a copy is refused more than
//! [`CAPTURE_MAX_AGE`] after the capture: the investigation grant the
//! seeding writes would expire during the test.

use super::walk::{panic_message, runtime};
use super::world::{INVESTIGATION_GRANT_SECONDS, World};
use crate::api::captured_worlds::{check_capture_age, copy_tree, wait_for_builds};
use sakka_db::test_support::{CapturedDatabase, capture_database, copy_captured_database};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::sync::OnceCell;

/// Longest time a copy may come after the capture: half the seeded
/// investigation grant, the shortest-lived state the seeding writes. The
/// other half is left for the test. Sessions last 7 days, and the
/// scheduled post is dated 2099.
const CAPTURE_MAX_AGE: Duration =
    Duration::from_secs(INVESTIGATION_GRANT_SECONDS.unsigned_abs() / 2);

/// Longest wait for the captured world's database connections to be
/// returned once its pools are closed.
const CLOSE_WAIT: Duration = Duration::from_secs(40);

/// The captured world.
struct Captured {
    /// The seeded world, its database pools closed. Every copy takes the
    /// values it recorded.
    world: World,
    /// A copy of its project directory, taken at the capture.
    files: TempDir,
    main: CapturedDatabase,
    firewall: CapturedDatabase,
    /// Its global API token hash, which every copy's `AppState` takes.
    token_hash: String,
    captured_at: Instant,
}

/// Build a seeded world and capture it once no site build is running.
async fn capture() -> Captured {
    let world = World::build().await;
    wait_for_builds(&world.state).await;
    let files = tempfile::Builder::new()
        .prefix("sakka-read-walk-")
        .tempdir()
        .expect("captured files");
    copy_tree(&world.state.project_dir, files.path());
    let token_hash = world
        .state
        .api_token_hash
        .clone()
        .expect("a built world has a global API token hash");
    let (main, firewall) = tokio::time::timeout(CLOSE_WAIT, async {
        let main = capture_database(world.state.pool.clone()).await;
        let firewall = capture_database(world.state.firewall_pool.clone()).await;
        (main, firewall)
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "database connections were still in use {CLOSE_WAIT:?} after the captured world's pools closed"
        )
    });
    Captured {
        world,
        files,
        main,
        firewall,
        token_hash,
        captured_at: Instant::now(),
    }
}

/// The captured world, built the first time on the walk's runtime. A
/// failed build is kept, so every test reports it at once instead of
/// building again.
async fn captured() -> &'static Captured {
    static CAPTURED: OnceCell<Result<Captured, String>> = OnceCell::const_new();
    let built = CAPTURED
        .get_or_init(|| async { runtime().spawn(capture()).await.map_err(panic_message) })
        .await;
    match built {
        Ok(captured) => captured,
        Err(message) => panic!("captured world build failed: {message}"),
    }
}

/// A new world equal to the captured one.
pub(super) async fn restored_world() -> World {
    let captured = captured().await;
    check_capture_age(captured.captured_at.elapsed(), CAPTURE_MAX_AGE);
    let main = copy_captured_database(&captured.main).await;
    let firewall = copy_captured_database(&captured.firewall).await;
    let directory = tempfile::Builder::new()
        .prefix("sakka-read-walk-")
        .tempdir()
        .expect("project directory");
    copy_tree(captured.files.path(), directory.path());
    let state = Arc::new(crate::api::rbac_http_test::state_over(
        directory.path(),
        main,
        firewall,
        captured.token_hash.clone(),
    ));
    captured.world.with_state(directory, state)
}

async fn session_count(world: &World) -> i64 {
    sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM sessions")
        .fetch_one(&world.state.pool)
        .await
        .expect("session count")
}

#[tokio::test(flavor = "multi_thread")]
async fn restored_worlds_share_no_writes() {
    let first = restored_world().await;
    let second = restored_world().await;
    let before = session_count(&second).await;
    assert!(before > 0, "control: a restored world has no session");
    sqlx::query("DELETE FROM sessions")
        .execute(&first.state.pool)
        .await
        .expect("remove the sessions");
    std::fs::write(first.state.project_dir.join("added.txt"), "added").expect("add a file");
    std::fs::write(
        first.state.project_dir.join("sakka.toml"),
        "title = \"Changed\"\n",
    )
    .expect("change sakka.toml");
    assert_eq!(
        session_count(&first).await,
        0,
        "control: the sessions were removed"
    );
    assert_eq!(
        session_count(&second).await,
        before,
        "a database write in one restored world shows in another"
    );
    assert!(
        !second.state.project_dir.join("added.txt").exists(),
        "a file added in one restored world shows in another"
    );
    assert_eq!(
        std::fs::read(second.state.project_dir.join("sakka.toml")).expect("read second sakka.toml"),
        std::fs::read(captured().await.files.path().join("sakka.toml"))
            .expect("read captured sakka.toml"),
        "a file changed in one restored world changed in another"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restored_world_names_no_path_of_the_captured_one() {
    let captured = captured().await;
    let path = captured.world.state.project_dir.display().to_string();
    let forms = [path.clone(), path.replace('\\', "/")];
    let world = restored_world().await;
    let mut failures = Vec::new();
    for (database, pool) in [
        ("main", &world.state.pool),
        ("firewall", &world.state.firewall_pool),
    ] {
        for row in crate::api::write_after_revocation::snapshot::every_row(pool).await {
            if forms.iter().any(|form| row.contains(form)) {
                failures.push(format!("{database} row: {row}"));
            }
        }
    }
    let root = world.state.project_dir.clone();
    let mut directories = vec![root.clone()];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory).expect("read project directory") {
            let entry = entry.expect("project directory entry");
            let file = entry.path();
            if file.is_dir() {
                directories.push(file);
                continue;
            }
            let bytes = std::fs::read(&file).expect("read restored project file");
            let text = String::from_utf8_lossy(&bytes);
            if forms.iter().any(|form| text.contains(form)) {
                let relative = file.strip_prefix(&root).expect("relative project file");
                failures.push(format!("file {}", relative.display()));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "the restored world names {path}:\n{}",
        failures.join("\n")
    );
}
