//! The drop-at-every-await mode: each fixture's request dropped after each
//! of its `Pending`s in turn, then the world settled and compared with the
//! states before and after the control run.

use super::{CountPending, DropAfterPending, Ended, MAX_DROP_POINTS, journal_dir, request_future};
use crate::api::write_after_revocation::fixtures::{self, Fixture};
use crate::api::write_after_revocation::harness::{
    PreparedWorlds, RunWorld, build_request, run_world,
};
use crate::api::write_after_revocation::revocation::Preparation;
use crate::api::write_after_revocation::settle::{QUIET, RECHECK_QUIET, Settled, settle_admitted};
use crate::api::write_after_revocation::snapshot::{Changes, Snapshot};
use crate::api::write_after_revocation::world::{Credential, World};
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DropVerdict {
    Clean,
    Whole,
    Completed,
    Partial,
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
    let before = Snapshot::admitted(&world).await;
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
    let before = Snapshot::admitted(&world).await;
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
                drop_verdict(completed, journal, &comparable(&changes), control)
            }
        }
    };
    line.verdict = verdict.name().to_owned();
    (verdict, line)
}

/// The control run and every drop run of `fixture`; the table lines and the
/// failed runs.
async fn part_way(fixture: &Fixture) -> (String, Vec<String>) {
    let route = format!("{} {}", fixture.method, fixture.route);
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
        for n in drop_points(pending) {
            let (first, line) = drop_run(fixture, &prepared, run, n, QUIET, &key).await;
            let line = if first.rechecked() {
                let (again, mut line) =
                    drop_run(fixture, &prepared, run, n, RECHECK_QUIET, &key).await;
                if !again.rechecked() {
                    line.verdict = format!(
                        "{} (first run {}, not repeated)",
                        again.name(),
                        first.name()
                    );
                }
                if again.failed() {
                    failed.push(format!("{route} n={n} of P={pending}: {}", again.name()));
                }
                line
            } else {
                if first.failed() {
                    failed.push(format!("{route} n={n} of P={pending}: {}", first.name()));
                }
                line
            };
            push(&line);
        }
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
