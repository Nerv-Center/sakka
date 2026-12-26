//! The drop-at-every-await mode: each fixture's request dropped after each
//! of its `Pending`s in turn, then the world settled and compared with the
//! states before and after the control run. A state listed in [`ACCEPTED`]
//! passes for its route.

use super::{CountPending, DropAfterPending, Ended, MAX_DROP_POINTS, journal_dir, request_future};
use crate::api::write_after_revocation::fixtures::{self, Fixture};
use crate::api::write_after_revocation::harness::{
    PreparedWorlds, RunWorld, build_request, run_world,
};
use crate::api::write_after_revocation::revocation::Preparation;
use crate::api::write_after_revocation::settle::{QUIET, RECHECK_QUIET, Settled, settle_admitted};
use crate::api::write_after_revocation::snapshot::{Changes, Snapshot};
use crate::api::write_after_revocation::world::{Credential, World};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

/// States a dropped request leaves by design, as `(route, state, why)`:
/// `route` as the table prints it, `state` a dropped run's changes rendered
/// by [`comparable`]. A dropped run of `route` that settles to exactly
/// `state` passes as ACCEPTED instead of PARTIAL. Each entry must be met by
/// a run of its route, so an entry whose state no longer occurs fails the
/// shard that runs the route.
const ACCEPTED: &[(&str, &str, &str)] = &[(
    "POST /spaces/{space}/table-sources/{id}/snapshot",
    "main.authoring_sessions: +1 -0",
    "the snapshot claims its authoring session in one commit, fetches the \
     source and stores the candidate in a second commit; a session left \
     without a candidate expires after a day, and its owner's next snapshot \
     deletes it",
)];

/// The index in [`ACCEPTED`] of the entry for `route` and `state`, if any.
fn accepted(route: &str, state: &str) -> Option<usize> {
    ACCEPTED
        .iter()
        .position(|(accepted_route, accepted_state, _)| {
            *accepted_route == route && *accepted_state == state
        })
}

/// A failure for each entry of [`ACCEPTED`] for `route` whose index is not
/// in `met`: no dropped run left its state any more.
fn unmet(route: &str, met: &BTreeSet<usize>) -> Vec<String> {
    ACCEPTED
        .iter()
        .enumerate()
        .filter(|(entry, (accepted_route, ..))| *accepted_route == route && !met.contains(entry))
        .map(|(_, (_, state, _))| {
            format!(
                "{route}: no dropped run left the accepted state {state}; remove it from ACCEPTED"
            )
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DropVerdict {
    Clean,
    Whole,
    Completed,
    Partial,
    /// A partial state named in [`ACCEPTED`], by its index there.
    Accepted(usize),
    Journal,
    Unsettled,
    Other,
}

impl DropVerdict {
    fn name(self) -> &'static str {
        match self {
            DropVerdict::Clean => "CLEAN",
            DropVerdict::Whole => "WHOLE",
            DropVerdict::Completed => "COMPLETED",
            DropVerdict::Partial => "PARTIAL",
            DropVerdict::Accepted(_) => "ACCEPTED",
            DropVerdict::Journal => "JOURNAL",
            DropVerdict::Unsettled => "UNSETTLED",
            DropVerdict::Other => "OTHER",
        }
    }

    /// A verdict that is run again before it is reported.
    fn rechecked(self) -> bool {
        matches!(
            self,
            DropVerdict::Partial | DropVerdict::Journal | DropVerdict::Unsettled
        )
    }

    fn failed(self) -> bool {
        self.rechecked() || self == DropVerdict::Other
    }
}

/// The verdict of a settled run: `completed` when the request answered
/// before its drop point, `journal` when the settled state holds a recovery
/// journal, `diff` and `control` the changes of the run and of the control
/// run rendered by [`comparable`].
fn drop_verdict(completed: bool, journal: bool, diff: &str, control: &str) -> DropVerdict {
    if journal {
        DropVerdict::Journal
    } else if completed {
        if diff == control {
            DropVerdict::Completed
        } else {
            DropVerdict::Other
        }
    } else if diff == "-" {
        DropVerdict::Clean
    } else if diff == control {
        DropVerdict::Whole
    } else {
        DropVerdict::Partial
    }
}

/// The drop points for a request that was `Pending` `pending` times: every
/// one up to `MAX_DROP_POINTS`, else that many spread evenly, first and last
/// included.
fn drop_points(pending: usize) -> Vec<usize> {
    if pending <= MAX_DROP_POINTS {
        return (1..=pending).collect();
    }
    let steps = MAX_DROP_POINTS - 1;
    let mut points: Vec<usize> = (0..MAX_DROP_POINTS)
        .map(|i| 1 + (i * (pending - 1) + steps / 2) / steps)
        .collect();
    points.dedup();
    points
}

struct DropLine {
    n: String,
    verdict: String,
    status: String,
    changes: String,
}

/// `changes` rendered for comparing one run with another: as `Display`
/// renders them, except that the added and the removed files under the
/// `objects/` directory of each Git directory become one line each with a
/// count, and the site build's generation folder is written `*`. Git names
/// objects by their hash, and a commit's hash covers its time, so the same
/// commit made in another second adds other paths; each site build writes
/// its output to a newly named generation folder.
fn comparable(changes: &Changes) -> String {
    let mut lines = changes.tables.clone();
    let mut files = Vec::new();
    let mut objects: BTreeMap<String, usize> = BTreeMap::new();
    for file in &changes.files {
        let (sign, path) = file.split_at(1);
        match git_objects_dir(path) {
            Some(directory) if sign == "+" || sign == "-" => {
                *objects.entry(format!("{sign}{directory}")).or_default() += 1;
            }
            _ => files.push(format!("{sign}{}", without_generation(path))),
        }
    }
    files.sort();
    lines.extend(files);
    lines.extend(
        objects
            .into_iter()
            .map(|(directory, count)| format!("{directory} ({count} objects)")),
    );
    if lines.is_empty() {
        "-".to_owned()
    } else {
        lines.join(", ")
    }
}

/// Where the site build writes each generation, relative to the project.
const GENERATIONS: &str = "public/.sakka-public/generations/";

/// `path` with the generation folder of a site build output path written
/// `*`; any other path unchanged.
fn without_generation(path: &str) -> String {
    match path
        .strip_prefix(GENERATIONS)
        .and_then(|rest| rest.split_once('/'))
    {
        Some((_, rest)) => format!("{GENERATIONS}*/{rest}"),
        None => path.to_owned(),
    }
}

/// The `objects/` directory, with its trailing `/`, of the Git directory
/// (`.git` or a bare `*.git`) that `path` lies under, if any.
fn git_objects_dir(path: &str) -> Option<&str> {
    let parts: Vec<&str> = path.split('/').collect();
    let mut end = 0;
    for (i, pair) in parts.windows(2).enumerate() {
        end += pair[0].len() + 1;
        if pair[0].ends_with(".git") && pair[1] == "objects" && i + 2 < parts.len() {
            return Some(&path[..end + pair[1].len() + 1]);
        }
    }
    None
}

/// Settle `world` and compare it with `before`: the changes and whether a
/// recovery journal is left, or what was still changing at the limit.
async fn settled_changes(
    world: &World,
    before: &Snapshot,
    quiet: Duration,
) -> Result<(Changes, bool), Changes> {
    match settle_admitted(world, quiet).await {
        Settled::Unsettled(changes) => Err(changes),
        Settled::Stable(after) => Ok((before.diff(&after), after.has_file_under(&journal_dir()))),
    }
}

// Count and replay the request with the same connections ready. Otherwise
// SQLx can spend most of the sampled polls opening a PostgreSQL connection.
async fn before_request(world: &World) -> Snapshot {
    let before = Snapshot::admitted(world).await;
    #[cfg(feature = "postgres")]
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        tokio::join!(
            warm_pool(&world.state.pool),
            warm_pool(&world.state.firewall_pool)
        );
    })
    .await
    .expect("application pools did not become idle before the cancellation run");
    before
}

#[cfg(feature = "postgres")]
async fn warm_pool(pool: &sakka_db::Pool) {
    let capacity = pool.options().get_max_connections() as usize;
    // Keep every checkout until the pool is full so none can be reused.
    let mut connections = Vec::with_capacity(capacity);
    for _ in 0..capacity {
        connections.push(pool.acquire().await.expect("open a fixture connection"));
    }
    drop(connections);
    // SQLx returns dropped connections to the idle queue asynchronously.
    while pool.num_idle() < capacity {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

/// The control run, counting its `Pending`s: the verdict (COMPLETED when it
/// answered 2xx and settled with no journal), the line, P, and C rendered
/// by [`comparable`].
async fn control_run(
    fixture: &Fixture,
    prepared: &PreparedWorlds<'_>,
    run: RunWorld,
) -> (DropVerdict, DropLine, usize, String) {
    let world = run_world(fixture, &prepared.worlds, run).await;
    let request = build_request(
        fixture,
        &world,
        Credential::Session,
        (fixture.request)(&world),
    );
    let before = before_request(&world).await;
    let (status, body, pending) =
        match tokio::spawn(CountPending::new(request_future(&world, request))).await {
            Ok(((status, body), pending)) => (Some(status), body, pending),
            Err(error) => (None, error.to_string(), 0),
        };
    let mut line = DropLine {
        n: "control".to_owned(),
        verdict: String::new(),
        status: status.map_or_else(
            || format!("request task failed: {body}"),
            |status| status.as_u16().to_string(),
        ),
        changes: "-".into(),
    };
    let (verdict, key) = match settled_changes(&world, &before, QUIET).await {
        Err(changes) => {
            line.changes = changes.to_string();
            (DropVerdict::Unsettled, String::new())
        }
        Ok((changes, journal)) => {
            line.changes = changes.to_string();
            let verdict = if journal {
                DropVerdict::Journal
            } else if status.is_some_and(|status| status.is_success()) {
                DropVerdict::Completed
            } else {
                line.changes = format!("{}; body: {body}", line.changes);
                DropVerdict::Other
            };
            (verdict, comparable(&changes))
        }
    };
    line.verdict = verdict.name().to_owned();
    (verdict, line, pending, key)
}

/// One run dropped right after its `n`-th `Pending`, settled with `quiet`
/// and compared with `control`, the control run's changes rendered by
/// [`comparable`].
async fn drop_run(
    fixture: &Fixture,
    prepared: &PreparedWorlds<'_>,
    run: RunWorld,
    n: usize,
    quiet: Duration,
    control: &str,
) -> (DropVerdict, DropLine) {
    let world = run_world(fixture, &prepared.worlds, run).await;
    let request = build_request(
        fixture,
        &world,
        Credential::Session,
        (fixture.request)(&world),
    );
    let before = before_request(&world).await;
    let ended = tokio::spawn(DropAfterPending::new(request_future(&world, request), n)).await;
    let mut line = DropLine {
        n: format!("n={n}"),
        verdict: String::new(),
        status: "dropped".into(),
        changes: "-".into(),
    };
    let completed = match &ended {
        Ok(Ended::Completed((status, _))) => {
            line.status = status.as_u16().to_string();
            true
        }
        Ok(Ended::Dropped) => false,
        Err(error) => {
            line.status = format!("request task failed: {error}");
            false
        }
    };
    let verdict = match settled_changes(&world, &before, quiet).await {
        Err(changes) => {
            line.changes = changes.to_string();
            DropVerdict::Unsettled
        }
        Ok((changes, journal)) => {
            line.changes = changes.to_string();
            if ended.is_err() {
                DropVerdict::Other
            } else {
                let state = comparable(&changes);
                match drop_verdict(completed, journal, &state, control) {
                    DropVerdict::Partial => accepted(&route_of(fixture), &state)
                        .map_or(DropVerdict::Partial, DropVerdict::Accepted),
                    verdict => verdict,
                }
            }
        }
    };
    line.verdict = verdict.name().to_owned();
    (verdict, line)
}

/// `fixture`'s route as the table prints it: the method, then the template.
fn route_of(fixture: &Fixture) -> String {
    format!("{} {}", fixture.method, fixture.route)
}

/// The control run and every drop run of `fixture`; the table lines and the
/// failed runs.
async fn part_way(fixture: &Fixture) -> (String, Vec<String>) {
    let route = route_of(fixture);
    let mut prepared = PreparedWorlds::new(fixture);
    let run = prepared.get(Preparation::Seeded).await;
    let (verdict, control, pending, key) = control_run(fixture, &prepared, run).await;
    let c = control.changes.clone();
    let mut table = String::new();
    let mut failed = Vec::new();
    let mut push = |line: &DropLine| {
        table.push_str(&format!(
            "{route} | {} of P={pending} | {} | {} | {} | C: {c}\n",
            line.n, line.verdict, line.status, line.changes
        ));
    };
    push(&control);
    if verdict != DropVerdict::Completed {
        failed.push(format!("{route} control: {}", control.verdict));
    } else {
        let mut met = BTreeSet::new();
        for n in drop_points(pending) {
            let (first, line) = drop_run(fixture, &prepared, run, n, QUIET, &key).await;
            let (verdict, line) = if first.rechecked() {
                let (again, mut line) =
                    drop_run(fixture, &prepared, run, n, RECHECK_QUIET, &key).await;
                if !again.rechecked() {
                    line.verdict = format!(
                        "{} (first run {}, not repeated)",
                        again.name(),
                        first.name()
                    );
                }
                (again, line)
            } else {
                (first, line)
            };
            if verdict.failed() {
                failed.push(format!("{route} n={n} of P={pending}: {}", verdict.name()));
            }
            if let DropVerdict::Accepted(entry) = verdict {
                met.insert(entry);
            }
            push(&line);
        }
        failed.extend(unmet(&route, &met));
    }
    prepared.worlds.release().await;
    (table, failed)
}

async fn part_way_shard(shard: usize) {
    let mut table = String::new();
    let mut failed = Vec::new();
    for fixture in fixtures::all()
        .iter()
        .skip(shard)
        .step_by(crate::api::write_after_revocation::SHARDS)
    {
        let (lines, fixture_failed) = part_way(fixture).await;
        table.push_str(&lines);
        failed.extend(fixture_failed);
    }
    println!("{table}");
    assert!(
        failed.is_empty(),
        "dropped requests left a state that is neither before nor after:\n{}\n\n{table}",
        failed.join("\n")
    );
}

shards! {
    part_way_shard;
    a_request_dropped_at_any_await_leaves_the_before_or_after_state_0 => 0,
    a_request_dropped_at_any_await_leaves_the_before_or_after_state_1 => 1,
    a_request_dropped_at_any_await_leaves_the_before_or_after_state_2 => 2,
    a_request_dropped_at_any_await_leaves_the_before_or_after_state_3 => 3,
    a_request_dropped_at_any_await_leaves_the_before_or_after_state_4 => 4,
    a_request_dropped_at_any_await_leaves_the_before_or_after_state_5 => 5,
    a_request_dropped_at_any_await_leaves_the_before_or_after_state_6 => 6,
    a_request_dropped_at_any_await_leaves_the_before_or_after_state_7 => 7,
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn both_application_pools_are_ready_before_counting_or_replaying() {
    use crate::api::write_after_revocation::restore::{Worlds, wait_for_builds};

    let mut worlds = Worlds::new();
    let world = World::build().await;
    wait_for_builds(&world).await;
    let id = worlds.capture(world).await;
    for _ in 0..2 {
        let world = worlds.restore(id).await;
        let _before = before_request(&world).await;
        for pool in [&world.state.pool, &world.state.firewall_pool] {
            assert_eq!(
                pool.num_idle(),
                pool.options().get_max_connections() as usize
            );
        }
    }
    worlds.release().await;
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn a_cold_pool_still_grows_after_a_cancelled_checkout() {
    let pool = sakka_db::test_support::empty_pool().await;
    let first = pool.acquire().await.unwrap();
    // Hold the only idle connection so the next checkout has to open one.
    assert_eq!(pool.size(), 1);
    let ended = DropAfterPending::new(pool.acquire(), 1).await;
    assert!(matches!(ended, Ended::Dropped));
    let second = pool.acquire().await.unwrap();
    drop((first, second));
    sakka_db::test_support::cleanup(pool).await;
}

#[test]
fn drop_points_cover_every_pending_or_spread_over_them() {
    assert_eq!(drop_points(0), Vec::<usize>::new());
    assert_eq!(drop_points(3), [1, 2, 3]);
    assert_eq!(drop_points(64).len(), 64);
    let spread = drop_points(1000);
    assert_eq!(spread.len(), MAX_DROP_POINTS);
    assert_eq!(spread.first(), Some(&1));
    assert_eq!(spread.last(), Some(&1000));
    assert!(spread.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn a_settled_drop_run_is_classified_by_its_state() {
    let c = "main.posts: +1 -0";
    assert_eq!(drop_verdict(false, false, "-", c), DropVerdict::Clean);
    assert_eq!(drop_verdict(false, false, c, c), DropVerdict::Whole);
    assert_eq!(drop_verdict(true, false, c, c), DropVerdict::Completed);
    assert_eq!(drop_verdict(true, false, "-", c), DropVerdict::Other);
    assert_eq!(
        drop_verdict(false, false, "main.media_uploads: +1 -0", c),
        DropVerdict::Partial
    );
    assert_eq!(drop_verdict(false, true, c, c), DropVerdict::Journal);
}

#[test]
fn an_accepted_state_passes_only_for_its_route_and_must_still_occur() {
    let (route, state, _) = ACCEPTED[0];
    assert_eq!(accepted(route, state), Some(0));
    assert_eq!(accepted(route, "main.authoring_sessions: +2 -0"), None);
    assert_eq!(accepted("POST /spaces/{space}/post-documents", state), None);
    assert!(unmet(route, &BTreeSet::from([0])).is_empty());
    assert_eq!(unmet(route, &BTreeSet::new()).len(), 1);
    assert!(unmet("POST /git/sync", &BTreeSet::new()).is_empty());
}

#[test]
fn every_accepted_state_names_a_fixture_route() {
    let routes: BTreeSet<String> = fixtures::all().iter().map(route_of).collect();
    for (route, ..) in ACCEPTED {
        assert!(routes.contains(*route), "{route} is no fixture's route");
    }
}

#[test]
fn git_objects_compare_by_count_per_objects_directory() {
    let run = |files: &[&str]| Changes {
        tables: vec!["main.posts: +1 -0".to_owned()],
        files: files.iter().map(|file| (*file).to_owned()).collect(),
    };
    let first = run(&[
        "+.git/objects/ab/cdef",
        "+.git/objects/12/3456",
        "~.git/refs/heads/main",
        "+.repos/waw-codename/.git/objects/9f/0000",
        "+waw-site.git/objects/ab/cdef",
    ]);
    let second = run(&[
        "+.git/objects/cd/0000",
        "+.git/objects/ef/1111",
        "~.git/refs/heads/main",
        "+.repos/waw-codename/.git/objects/aa/1111",
        "+waw-site.git/objects/77/0000",
    ]);
    assert_eq!(comparable(&first), comparable(&second));
    let rendered = comparable(&first);
    assert!(
        rendered.contains("+.git/objects/ (2 objects)"),
        "{rendered}"
    );
    assert!(
        rendered.contains("+waw-site.git/objects/ (1 objects)"),
        "{rendered}"
    );
    assert!(rendered.contains("~.git/refs/heads/main"), "{rendered}");
    let fewer = run(&[
        "+.git/objects/ab/cdef",
        "~.git/refs/heads/main",
        "+.repos/waw-codename/.git/objects/9f/0000",
        "+waw-site.git/objects/ab/cdef",
    ]);
    assert_ne!(comparable(&first), comparable(&fewer));
    assert!(comparable(&run(&["+media/objects/a.png"])).contains("+media/objects/a.png"));
    assert_eq!(comparable(&Changes::default()), "-");
}

#[test]
fn site_build_generations_compare_by_path_inside_the_generation() {
    let run = |files: &[&str]| Changes {
        tables: vec!["main.public_build_state: +1 -1".to_owned()],
        files: files.iter().map(|file| (*file).to_owned()).collect(),
    };
    let first = run(&[
        "+public/.sakka-public/generations/2d624f0689da5f325e20b4f3e5340591/404.html",
        "+public/.sakka-public/generations/2d624f0689da5f325e20b4f3e5340591/index.html",
        "~public/.sakka-public/current.json",
    ]);
    let second = run(&[
        "+public/.sakka-public/generations/972c0add37bc3738a16fdb58678c9b0e/404.html",
        "+public/.sakka-public/generations/972c0add37bc3738a16fdb58678c9b0e/index.html",
        "~public/.sakka-public/current.json",
    ]);
    assert_eq!(comparable(&first), comparable(&second));
    assert!(
        comparable(&first).contains("+public/.sakka-public/generations/*/404.html"),
        "{}",
        comparable(&first)
    );
    let fewer = run(&[
        "+public/.sakka-public/generations/972c0add37bc3738a16fdb58678c9b0e/404.html",
        "~public/.sakka-public/current.json",
    ]);
    assert_ne!(comparable(&first), comparable(&fewer));
    let unbuilt = run(&["~public/.sakka-public/current.json"]);
    assert_ne!(comparable(&first), comparable(&unbuilt));
}
