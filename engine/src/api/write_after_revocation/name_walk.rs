//! Every write route, sent names that a filesystem reads as something other
//! than one new file: `..`, two parts, a drive-relative or absolute path, a
//! trailing dot or space, a Windows device, 300 bytes, a NUL byte.
//!
//! Each fixture of `fixtures::all` and `fixtures::no_write_all` is a valid
//! request. The walk replaces one name in it at a time (`path_names`: each
//! path parameter, query value, JSON string and upload file name) and sends
//! it as the fixture's actor. A request that changed the world is followed
//! by a restored one, so every name meets the world the valid request met.
//!
//! The valid request and one with a harmless name in the same place show
//! what the route writes. A hostile name fails the test when
//!
//! - the request does not end, or ends in a panic, a server error or, with a
//!   fresh rate limit too, a 429;
//! - a file or folder appears outside the project;
//! - a file changes in a folder neither of the two requests changes, or the
//!   name makes more folders than they do. A file with the name a climbing one
//!   points at must lie where those requests change files with the name they
//!   give, not only files the server names. When the valid request removes a
//!   file, every folder first gets what the climbing names point at, so a
//!   name that removes one of those is found too. A request that refuses to
//!   remove a folder with files it does not know finds none in that folder;
//! - a space, category, post, page or media name, or a changed file, has a
//!   part that names no file or another one on some system;
//! - the site no longer builds, and does with the harmless name. The build
//!   runs when the name became part of an address or a path, or the request
//!   changed a setting the build reads.
//!
//! The walk does not cover names inside archives, names a request states in a
//! text such as a post's source, a removal by an absolute path, or a file that
//! a request only reads by a climbing name, such as the theme it copies. A file that
//! Windows stores under another name than the request gave shows only in the
//! rows there; the same request on Linux shows the file.

use super::fixtures::{self, Fixture, FixtureRequest, RequestBody};
use super::harness::{PreparedWorlds, build_request, read_response, run_world};
use super::revocation::Preparation;
use super::snapshot::{Changes, Snapshot};
use super::world::{Credential, DEFAULT_THEME, World};
use crate::api::path_names::{
    OWN_FOLDERS, Outside, Place, Slot, Target, as_files, file_name_slot, folders, hostile_names,
    is_tested_name, json_slots, plain_name, set_json_name, token, unsafe_path, uri_slots,
    with_file_name, with_uri_name,
};
use axum::http::StatusCode;
use sakka_db::test_support::HANG_LIMIT;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;
use tower::ServiceExt;

/// Tables whose rows name themes, pages or folders the site build opens.
const BUILD_SETTINGS: &[&str] = &[
    "main.settings",
    "main.spaces",
    "main.theme_configs",
    "main.theme_component_configs",
    "main.theme_assignments",
    "main.sidebar_assignments",
    "main.space_navigation",
    "main.space_portals",
    "main.home_portal",
    "main.addon_placements",
];

/// What one request did.
struct Answer {
    status: StatusCode,
    changes: Changes,
    /// Every stored address and media name after a change.
    names: Vec<String>,
    /// The build after a change, when one ran.
    build: Option<Result<(), String>>,
}

/// A request without an answer.
struct Unanswered {
    /// The request still runs and holds its database connection, so no
    /// further world can be restored for the fixture.
    stuck: bool,
    reason: String,
}

/// When a changed world is built.
#[derive(Clone, Copy, PartialEq)]
enum Build {
    Never,
    Always,
    /// When the name became part of an address or a path, or a setting the
    /// build reads changed.
    WhenNamed,
}

/// Where a changed file lies.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Lies {
    /// The folder above the first part that holds the tested name, or the
    /// file's own folder when none does. Parts that are ids are `*`.
    folder: String,
    /// How many parts hold the tested name.
    named_parts: usize,
}

fn lies(path: &str, token: &str) -> Lies {
    // The server names the files in its own folders and moves them with every
    // write, so any file in one counts as a change of that folder.
    if let Some(whole) = OWN_FOLDERS
        .iter()
        .find(|whole| path.split('/').next() == Some(**whole))
    {
        return Lies {
            folder: (*whole).to_owned(),
            named_parts: 0,
        };
    }
    let parts: Vec<&str> = path.split('/').collect();
    let holds = |part: &str| is_tested_name(part, token);
    let above = parts
        .iter()
        .position(|part| holds(part))
        .unwrap_or(parts.len() - 1);
    Lies {
        folder: folder_of(&parts[..above]),
        named_parts: parts.iter().filter(|part| holds(part)).count(),
    }
}

/// The path made of `parts`, with `*` for those that are ids.
fn folder_of(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| if is_id(part) { "*" } else { *part })
        .collect::<Vec<_>>()
        .join("/")
}

/// Whether a path part is a hash, a number or a UUID, which differs between
/// two runs of one request.
fn is_id(part: &str) -> bool {
    part.len() >= 8
        && part.bytes().any(|byte| byte.is_ascii_digit())
        && part
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

/// The folders a route writes to.
#[derive(Default)]
struct Folders {
    /// Each folder with the most named parts seen in it.
    most: BTreeMap<String, usize>,
    /// Those where the valid request changed a file with the name it gives.
    given: BTreeSet<String>,
}

impl Folders {
    fn add(&mut self, changes: &Changes, token: &str) {
        for file in &changes.files {
            let lies = lies(&file[1..], token);
            let most = self.most.entry(lies.folder).or_default();
            *most = (*most).max(lies.named_parts);
        }
    }

    /// Note where the valid request, whose changes these are, changed files
    /// named `original`, with or without an extension added.
    fn add_given(&mut self, changes: &Changes, original: &str) {
        let name = original.rsplit('/').next().unwrap_or_default();
        if name.is_empty() {
            return;
        }
        let holds = |part: &&str| {
            part.strip_prefix(name)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        };
        for file in &changes.files {
            let parts: Vec<&str> = file[1..].split('/').collect();
            if let Some(above) = parts.iter().position(holds) {
                self.given.insert(folder_of(&parts[..above]));
            }
        }
    }

    /// The changed files outside these folders, or deeper than the route
    /// goes unless the place `takes_a_path`. A name that `climbs` out of a
    /// folder may change a file with its name only where the route puts files
    /// with the name it is given.
    fn misplaced(
        &self,
        changes: &Changes,
        token: &str,
        takes_a_path: bool,
        climbs: bool,
    ) -> Vec<String> {
        changes
            .files
            .iter()
            .filter(|file| {
                let lies = lies(&file[1..], token);
                let Some(most) = self.most.get(&lies.folder) else {
                    return true;
                };
                let named_here = *most > 0 || self.given.contains(&lies.folder);
                (climbs && lies.named_parts > 0 && !named_here)
                    || (!takes_a_path && lies.named_parts > (*most).max(1))
            })
            .cloned()
            .collect()
    }
}

/// Whether `status` says nothing about the name: the server failed, or a rate
/// limit refused the request before its handler ran.
fn is_no_verdict(status: StatusCode) -> bool {
    status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS
}

/// What is wrong with the answer to a hostile name, which `climbs` out of a
/// folder or not, given the folders the route writes to. The site build is
/// compared by [`Walk::walk_slot`].
fn problems(
    slot: &Slot,
    climbs: bool,
    folders: &Folders,
    answer: &Answer,
    token: &str,
) -> Vec<String> {
    let mut found = Vec::new();
    if is_no_verdict(answer.status) {
        found.push(format!("answered {}", answer.status));
    }
    for file in folders.misplaced(&answer.changes, token, slot.takes_a_path(), climbs) {
        found.push(format!("changed a file in another folder: {file}"));
    }
    let files = answer.changes.files.iter().map(|file| &file[1..]);
    let names = answer.names.iter().map(String::as_str);
    for unsafe_name in files.chain(names).filter_map(unsafe_path) {
        found.push(format!("stored {unsafe_name}"));
    }
    found
}

/// Write each of `targets` into every folder of `project` but `spared`.
fn write_targets(project: &Path, targets: &BTreeSet<String>, spared: &BTreeSet<String>) {
    let spared: Vec<_> = spared.iter().map(|folder| project.join(folder)).collect();
    for folder in folders(project) {
        if spared.contains(&folder) {
            continue;
        }
        for target in targets {
            let path = folder.join(target);
            std::fs::create_dir_all(path.parent().expect("a folder")).expect("target folder");
            std::fs::write(path, b"target").expect("write a target");
        }
    }
}

/// Remove what [`write_targets`] left in `project` before the site is built,
/// which would read some of it as content.
fn remove_targets(project: &Path, targets: &BTreeSet<String>) {
    for folder in folders(project) {
        for target in targets {
            let path = folder.join(target);
            if !path.is_file() {
                continue;
            }
            match target.split_once('/') {
                Some((theme, _)) => std::fs::remove_dir_all(folder.join(theme)),
                None => std::fs::remove_file(path),
            }
            .expect("remove a target");
        }
    }
}

/// The files the climbing names of `slots` point at, relative to the folder
/// they end in.
fn target_files(slots: &[Slot], token: &str, outside: &Path) -> BTreeSet<String> {
    slots
        .iter()
        .flat_map(|slot| hostile_names(&slot.original, token, outside))
        .filter_map(|name| name.target)
        .flat_map(|target| match target {
            Target::File(name) => as_files(&name).collect(),
            Target::Folder(name) => vec![format!("{name}/theme.toml")],
        })
        .collect()
}

/// Whether the tested name became part of a stored address, a media name or
/// a changed file's path.
fn became_a_name(answer: &Answer, token: &str) -> bool {
    let holds = |path: &str| path.split('/').any(|part| is_tested_name(part, token));
    answer.names.iter().any(|name| holds(name))
        || answer.changes.files.iter().any(|file| holds(&file[1..]))
}

/// Whether the request changed a row the site build takes a name from.
fn changed_a_setting(changes: &Changes) -> bool {
    changes.tables.iter().any(|change| {
        change
            .split(':')
            .next()
            .is_some_and(|table| BUILD_SETTINGS.contains(&table))
    })
}

/// Every stored space, category, post and page address and media name.
async fn stored_names(world: &World) -> Vec<String> {
    let mut names = Vec::new();
    for query in [
        "SELECT slug FROM spaces",
        "SELECT space || '/' || slug FROM categories",
        "SELECT space || '/' || category || '/' || slug FROM posts",
        "SELECT slug FROM pages",
        "SELECT space_slug || '/' || draft_slug FROM space_pages",
        "SELECT space_slug || '/' || slug FROM space_page_routes",
        "SELECT 'media/' || filename FROM media",
    ] {
        let rows: Vec<String> = sqlx::query_scalar(query)
            .fetch_all(&world.state.pool)
            .await
            .expect("stored names");
        names.extend(rows);
    }
    names
}

/// Build the whole site, with the default theme when the world has none.
async fn build(world: &World) -> Result<(), String> {
    let themes = world.state.project_dir.join("themes");
    if !themes.join(DEFAULT_THEME).exists() {
        world.install_default_theme(DEFAULT_THEME);
    }
    world
        .state
        .build_queue
        .build()
        .await
        .map(drop)
        .map_err(|error| format!("{error:#}"))
}

/// The names in `request`, a request to the route `template`.
fn slots(template: &str, request: &FixtureRequest) -> Vec<Slot> {
    let mut slots = uri_slots(template, &request.uri);
    match &request.body {
        RequestBody::Empty => {}
        RequestBody::Json(body) => slots.extend(json_slots(body)),
        RequestBody::Raw { bytes, .. } => slots.extend(file_name_slot(bytes)),
    }
    slots
}

/// `request` with `name` in the place of `slot`.
fn with_name(mut request: FixtureRequest, slot: &Slot, name: &str) -> FixtureRequest {
    match (&slot.place, &mut request.body) {
        (Place::Segment(_) | Place::Rest(_) | Place::Query(_), _) => {
            request.uri = with_uri_name(&request.uri, &slot.place, name);
        }
        (Place::Json(_) | Place::Key(..), RequestBody::Json(body)) => {
            set_json_name(body, &slot.place, name);
        }
        (Place::FileName, RequestBody::Raw { bytes, .. }) => {
            *bytes = with_file_name(bytes, name);
        }
        (place, _) => panic!("the request has no {place:?}"),
    }
    request
}

struct Walk<'a> {
    fixture: &'a Fixture,
    prepared: PreparedWorlds<'a>,
    token: &'a str,
    outside: &'a Outside,
    /// The files climbing names point at, when the route removes files.
    targets: BTreeSet<String>,
    /// The folders that get none of them.
    spared: BTreeSet<String>,
    /// The world the last request left unchanged, and its snapshot.
    unchanged: Option<(World, Snapshot)>,
    walked: Walked,
}

/// What the walk of some places showed.
#[derive(Default)]
struct Walked {
    /// One line per place.
    table: Vec<String>,
    failed: Vec<String>,
}

impl<'a> Walk<'a> {
    fn new(fixture: &'a Fixture, token: &'a str, outside: &'a Outside) -> Self {
        Self {
            fixture,
            prepared: PreparedWorlds::new(fixture),
            token,
            outside,
            targets: BTreeSet::new(),
            spared: BTreeSet::new(),
            unchanged: None,
            walked: Walked::default(),
        }
    }

    fn route(&self) -> String {
        format!("{} {}", self.fixture.method, self.fixture.route)
    }

    async fn world(&mut self) -> (World, Snapshot) {
        if let Some(unchanged) = self.unchanged.take() {
            return unchanged;
        }
        let run = self.prepared.get(Preparation::Seeded).await;
        let world = run_world(self.fixture, &self.prepared.worlds, run).await;
        write_targets(&world.state.project_dir, &self.targets, &self.spared);
        let snapshot = Snapshot::admitted(&world).await;
        (world, snapshot)
    }

    /// Send the fixture's request, with a name in one place when given. One
    /// that a rate limit refuses is sent once more to a new world, since many
    /// requests share one.
    async fn answer(
        &mut self,
        named: Option<(&Slot, &str)>,
        when: Build,
    ) -> Result<Answer, Unanswered> {
        let answer = self.send(named, when).await?;
        if answer.status != StatusCode::TOO_MANY_REQUESTS {
            return Ok(answer);
        }
        self.unchanged = None;
        self.send(named, when).await
    }

    async fn send(
        &mut self,
        named: Option<(&Slot, &str)>,
        when: Build,
    ) -> Result<Answer, Unanswered> {
        let (world, before) = self.world().await;
        let mut request = (self.fixture.request)(&world);
        if let Some((slot, name)) = named {
            request = with_name(request, slot, name);
        }
        let request = build_request(self.fixture, &world, Credential::Session, request);
        let app = world.app.clone();
        // A task of its own, so a handler that never returns leaves this
        // one free to report it.
        let task = tokio::spawn(async move {
            read_response(app.oneshot(request).await.expect("router")).await
        });
        let status = match tokio::time::timeout(HANG_LIMIT, task).await {
            Ok(Ok((status, _))) => status,
            Ok(Err(error)) => {
                return Err(Unanswered {
                    stuck: false,
                    reason: format!("the request task failed: {error}"),
                });
            }
            Err(_) => {
                return Err(Unanswered {
                    stuck: true,
                    reason: format!("no answer within {HANG_LIMIT:?}"),
                });
            }
        };
        let after = Snapshot::admitted(&world).await;
        let changes = before.diff(&after);
        let mut answer = Answer {
            status,
            changes,
            names: Vec::new(),
            build: None,
        };
        if answer.changes.is_empty() {
            self.unchanged = Some((world, after));
            return Ok(answer);
        }
        answer.names = stored_names(&world).await;
        let builds = match when {
            Build::Never => false,
            Build::Always => true,
            Build::WhenNamed => {
                became_a_name(&answer, self.token) || changed_a_setting(&answer.changes)
            }
        };
        if builds {
            remove_targets(&world.state.project_dir, &self.targets);
            answer.build = Some(build(&world).await);
        }
        Ok(answer)
    }

    fn fail(&mut self, what: &str, why: &str) {
        let line = format!("{} {what}: {why}", self.route());
        self.walked.failed.push(line);
    }

    /// Whether the site builds after a harmless request that ended in
    /// `build`.
    fn builds(&mut self, place: &str, build: &Result<(), String>) -> bool {
        if let Err(error) = build {
            let why = format!("the site does not build after a harmless name: {error}");
            self.fail(place, &why);
        }
        build.is_ok()
    }

    /// The answer to the valid request, or what ends the walk.
    async fn control(&mut self) -> Result<Answer, Next> {
        match self.answer(None, Build::Never).await {
            Ok(answer) if answer.status.is_success() => Ok(answer),
            Ok(answer) => {
                self.fail("valid request", &format!("answered {}", answer.status));
                Err(Next::Continue)
            }
            Err(unanswered) => {
                self.fail("valid request", &unanswered.reason);
                Err(Next::Stop)
            }
        }
    }

    async fn run(mut self) -> Walked {
        if self.walk().await == Next::Continue {
            drop(self.unchanged);
            self.prepared.worlds.release().await;
        }
        self.walked
    }

    async fn walk(&mut self) -> Next {
        let mut control = match self.control().await {
            Ok(control) => control,
            Err(next) => return next,
        };
        let (world, snapshot) = self.world().await;
        let slots = slots(self.fixture.route, &(self.fixture.request)(&world));
        let removed_from: BTreeSet<String> = control
            .changes
            .files
            .iter()
            .filter_map(|file| file.strip_prefix('-'))
            .map(|file| file.rsplit_once('/').map_or("", |(folder, _)| folder))
            .map(str::to_owned)
            .collect();
        if !removed_from.is_empty() {
            drop((world, snapshot));
            self.targets = target_files(&slots, self.token, self.outside.path());
            match self.answer(None, Build::Never).await {
                Ok(refused) if refused.status == StatusCode::CONFLICT => {
                    self.unchanged = None;
                    self.spared = removed_from;
                }
                Ok(_) => {}
                Err(unanswered) => {
                    self.fail("valid request", &unanswered.reason);
                    return Next::Stop;
                }
            }
            // What the route removes with a folder shows only once there is
            // something in it.
            control = match self.control().await {
                Ok(control) => control,
                Err(next) => return next,
            };
        } else {
            self.unchanged = Some((world, snapshot));
        }
        for slot in &slots {
            if self.walk_slot(slot, &control).await == Next::Stop {
                return Next::Stop;
            }
        }
        Next::Continue
    }

    /// Send the harmless name and every hostile one in the place of `slot`.
    async fn walk_slot(&mut self, slot: &Slot, control: &Answer) -> Next {
        let harmless = plain_name(&slot.original, self.token);
        let plain = match self.answer(Some((slot, &harmless)), Build::WhenNamed).await {
            Ok(plain) => plain,
            Err(unanswered) => {
                self.fail(&format!("{} harmless name", slot.label), &unanswered.reason);
                return Next::after(&unanswered);
            }
        };
        if is_no_verdict(plain.status) {
            self.fail(
                &format!("{} harmless name", slot.label),
                &format!("answered {}", plain.status),
            );
        }
        // Whether the site builds with the harmless name. A place where the
        // name goes nowhere is built only once a hostile name broke the build.
        let mut plain_builds = match &plain.build {
            Some(build) => Some(self.builds(&slot.label, build)),
            None => None,
        };
        let mut folders = Folders::default();
        folders.add(&control.changes, self.token);
        folders.add_given(&control.changes, &slot.original);
        folders.add(&plain.changes, self.token);
        // A place whose harmless name becomes a path is built after every
        // hostile name too, also one such as `..` that leaves no trace.
        let when = if became_a_name(&plain, self.token) {
            Build::Always
        } else {
            Build::WhenNamed
        };

        let (mut refused, mut accepted) = (0, Vec::new());
        for name in hostile_names(&slot.original, self.token, self.outside.path()) {
            let what = format!("{} {}", slot.label, name.label);
            let answer = match self.answer(Some((slot, &name.value)), when).await {
                Ok(answer) => answer,
                Err(unanswered) => {
                    self.fail(&what, &unanswered.reason);
                    if Next::after(&unanswered) == Next::Stop {
                        return Next::Stop;
                    }
                    continue;
                }
            };
            let climbs = name.target.is_some();
            for problem in problems(slot, climbs, &folders, &answer, self.token) {
                self.fail(&what, &problem);
            }
            if let Some(Err(error)) = &answer.build {
                if plain_builds.is_none() {
                    let again = self.answer(Some((slot, &harmless)), Build::Always).await;
                    plain_builds = Some(match again.map(|answer| answer.build) {
                        Ok(Some(build)) => self.builds(&slot.label, &build),
                        _ => true,
                    });
                }
                if plain_builds == Some(true) {
                    self.fail(&what, &format!("the site no longer builds: {error}"));
                }
            }
            for escaped in self.outside.take_escaped() {
                self.fail(&what, &format!("left {escaped} outside the project"));
            }
            if answer.changes.is_empty() && !answer.status.is_success() {
                refused += 1;
            } else {
                accepted.push(format!("{} {}", name.label, answer.status.as_u16()));
            }
        }
        let row = format!(
            "{} | {} | harmless {} | refused {refused} | accepted {}",
            self.route(),
            slot.label,
            plain.status.as_u16(),
            if accepted.is_empty() {
                "none".to_owned()
            } else {
                accepted.join(", ")
            }
        );
        self.walked.table.push(row);
        Next::Continue
    }
}

/// What the walk does after a request without an answer.
#[derive(PartialEq)]
enum Next {
    Continue,
    Stop,
}

impl Next {
    fn after(unanswered: &Unanswered) -> Self {
        if unanswered.stuck {
            Self::Stop
        } else {
            Self::Continue
        }
    }
}

/// Runs on a runtime of its own: a handler that never returns is left behind
/// when the runtime shuts down, instead of holding the test open.
fn check_shard(shard: usize) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime");
    let walked = runtime.block_on(async {
        let token = token(shard);
        let outside = Outside::new(&token);
        let mut fixtures = fixtures::all();
        fixtures.extend(fixtures::no_write_all());
        let mut all = Walked::default();
        for fixture in fixtures.iter().skip(shard).step_by(super::SHARDS) {
            let walked = Walk::new(fixture, &token, &outside).run().await;
            all.table.extend(walked.table);
            all.failed.extend(walked.failed);
        }
        all
    });
    runtime.shutdown_timeout(Duration::from_secs(1));
    println!("{}", walked.table.join("\n"));
    assert!(
        walked.failed.is_empty(),
        "names that reached the filesystem:\n{}",
        walked.failed.join("\n")
    );
}

mod a_hostile_name_reaches_no_other_file_and_leaves_the_site_buildable {
    /// One test per shard, named `shard_<n>`.
    macro_rules! shards {
        ($($test:ident => $shard:literal,)*) => {
            const _: () = assert!(
                [$($shard),*].len() == crate::api::write_after_revocation::SHARDS,
                "one test per shard"
            );
            $(
                #[test]
                fn $test() {
                    super::check_shard($shard);
                }
            )*
        };
    }

    shards! {
        shard_0 => 0,
        shard_1 => 1,
        shard_2 => 2,
        shard_3 => 3,
        shard_4 => 4,
        shard_5 => 5,
        shard_6 => 6,
        shard_7 => 7,
    }
}

mod self_tests {
    use super::*;

    fn changed(files: &[&str]) -> Changes {
        Changes {
            tables: Vec::new(),
            files: files.iter().map(|file| (*file).to_owned()).collect(),
        }
    }

    fn answer(status: StatusCode, files: &[&str]) -> Answer {
        Answer {
            status,
            changes: changed(files),
            names: Vec::new(),
            build: None,
        }
    }

    fn slot(original: &str) -> Slot {
        Slot {
            place: Place::Json("/slug".to_owned()),
            label: "/slug".to_owned(),
            original: original.to_owned(),
        }
    }

    /// The problems of `answer` in a place where the harmless name `wlkplain`
    /// made `content/news/wlkplain.typ` and answered 200.
    fn found(original: &str, answer: &Answer) -> Vec<String> {
        let mut folders = Folders::default();
        folders.add(&changed(&["+content/news/wlkplain.typ"]), "wlk");
        problems(&slot(original), false, &folders, answer, "wlk")
    }

    #[test]
    fn a_file_beside_the_harmless_one_is_no_problem() {
        let beside = answer(StatusCode::OK, &["+content/news/wlkdot.typ"]);
        assert_eq!(found("a", &beside), Vec::<String>::new());
        let refused = answer(StatusCode::BAD_REQUEST, &[]);
        assert_eq!(found("a", &refused), Vec::<String>::new());
    }

    #[test]
    fn a_file_in_another_folder_or_a_deeper_one_is_a_problem() {
        let climbed = answer(StatusCode::OK, &["+content/wlkclimb.typ"]);
        assert_eq!(found("a", &climbed).len(), 1);
        let parent = answer(StatusCode::OK, &["+content/index.typ"]);
        assert_eq!(found("a", &parent).len(), 1);
        let deeper = answer(StatusCode::OK, &["+content/news/wlkone/wlktwo.typ"]);
        assert_eq!(found("a", &deeper).len(), 1);
        assert!(found("a/b", &deeper).is_empty(), "the place takes a path");
    }

    /// The folder of the media files holds a list that every change of one
    /// rewrites.
    #[test]
    fn a_climb_into_a_folder_where_only_the_server_names_files_is_a_problem() {
        let place = slot("news/photo.png");
        let valid = changed(&["~media/.manifest.json", "-media/news/photo.png"]);
        let mut folders = Folders::default();
        folders.add(&valid, "wlk");
        folders.add_given(&valid, &place.original);
        let found = |climbs, file| {
            let answer = answer(StatusCode::OK, &["~media/.manifest.json", file]);
            problems(&place, climbs, &folders, &answer, "wlk").len()
        };
        assert_eq!(found(true, "-media/wlkclimb.png"), 1);
        assert_eq!(found(true, "-media/news/wlkclimb.png"), 0);
        assert_eq!(found(false, "+media/wlkone.png"), 0, "it takes a path");
        folders.add(&changed(&["+media/wlkplain.png"]), "wlk");
        let beside = answer(StatusCode::OK, &["+media/wlkclimb.png"]);
        let beside = problems(&place, true, &folders, &beside, "wlk");
        assert_eq!(beside, Vec::<String>::new());
    }

    #[test]
    fn a_removed_target_of_a_climbing_name_is_a_problem() {
        let slots = [slot("wlkpost")];
        let targets = target_files(&slots, "wlk", Path::new("outside"));
        let project = tempfile::TempDir::new().expect("project");
        std::fs::create_dir_all(project.path().join("lib")).expect("folder");
        write_targets(project.path(), &targets, &BTreeSet::new());
        let unchecked = hostile_names("wlkpost", "wlk", Path::new("outside"))
            .into_iter()
            .map(|name| format!("lib/{}.typ", name.value))
            .find(|path| project.path().join(path).is_file())
            .expect("an unchecked name reaches a target");
        assert_eq!(unchecked, "lib/../wlkclimb.typ");
        let removed = answer(StatusCode::OK, &["-wlkclimb.typ"]);
        assert_eq!(found("a", &removed).len(), 1);
        remove_targets(project.path(), &targets);
        assert!(!project.path().join("wlkclimb.typ").exists());
        write_targets(
            project.path(),
            &targets,
            &BTreeSet::from(["lib".to_owned()]),
        );
        assert!(project.path().join("wlkclimb.typ").exists());
        assert!(!project.path().join("lib/wlkclimb.typ").exists());
    }

    #[test]
    fn an_unsafe_name_and_a_server_error_are_problems() {
        let device = answer(StatusCode::OK, &["+content/news/CON.typ"]);
        assert_eq!(found("a", &device).len(), 1);
        let mut row = answer(StatusCode::OK, &[]);
        row.names = vec!["news/general/wlkdot.".to_owned()];
        assert_eq!(found("a", &row).len(), 1);
        row.names = vec!["media/news/CON.png".to_owned()];
        assert_eq!(found("a", &row).len(), usize::from(cfg!(windows)));
        row.names = vec!["media/news/..".to_owned()];
        assert_eq!(found("a", &row).len(), 1);
        for status in [
            StatusCode::INTERNAL_SERVER_ERROR,
            StatusCode::SERVICE_UNAVAILABLE,
            StatusCode::TOO_MANY_REQUESTS,
        ] {
            assert_eq!(found("a", &answer(status, &[])).len(), 1, "{status}");
        }
    }

    #[test]
    fn ids_in_a_path_compare_equal_and_words_do_not() {
        let one = lies("data/0f3a9c21-77aa-4b1e-9d10-52c1/x.json", "wlk");
        let other = lies("data/99999999-aaaa-4bbb-8ccc-1234/x.json", "wlk");
        assert_eq!(one, other);
        assert_ne!(lies("data/deadbeef/x", "wlk"), lies("data/facade/x", "wlk"));
    }
}
