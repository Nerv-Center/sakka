//! Every GET route but those in `coverage::EXEMPT`, sent names that a
//! filesystem reads as something other than one file (`path_names`), in each
//! path parameter and query value of its first case, as the actor of that
//! case's control.
//!
//! Before the names of a place are sent, what the climbing ones point at is
//! written into the folders of the project at most three deep, but not into
//! those `path_names::folders` leaves out, the built site among them: a file,
//! the same with each extension a handler adds, and a folder that can be read
//! as a theme. The file the absolute one points at is written into a folder
//! outside the project. All hold [`CONTENTS`]. A name fails the test when
//!
//! - the request does not end, or ends in a panic, a server error or a 429;
//! - the answer holds [`CONTENTS`] and the harmless one does not;
//! - a file with a hostile name appears in the project, or a file outside it
//!   is added, changed or removed.
//!
//! Requests run on a restored copy of the seeded world, one after another.
//! `get_writes.rs` covers what the valid requests change. The walk finds a
//! climb of one folder; a check that lets one through lets more through. It
//! does not find one through the name of a space or category, because the
//! folders written hold no post. The valid request of each route must be
//! answered beside the written files, so a refused name was refused for
//! itself.

use super::captured::restored_world;
use super::fixtures;
use super::markers::Actor;
use super::walk::Control;
use super::world::{Reply, World};
use crate::api::path_names::{
    Outside, Slot, Target, absolute_target, as_files, folders, hostile_names, plain_name, token,
    unsafe_path, uri_slots, with_uri_name,
};
use axum::http::{Method, StatusCode};
use sakka_db::test_support::HANG_LIMIT;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

const SHARDS: usize = 8;

/// The text of every file a hostile name points at.
const CONTENTS: &str = "a-file-no-request-names-0f7c2e";

/// The text of the target file `name`: [`CONTENTS`], in a post when it has the
/// extension of one, since one file that is no post stops every read of the
/// content folder.
fn contents(name: &str) -> String {
    if name.ends_with(".typ") {
        format!("---\ntitle = \"{CONTENTS}\"\ndate = \"2026-01-01\"\n---\n\n{CONTENTS}\n")
    } else {
        CONTENTS.to_owned()
    }
}

/// The files of a folder that routes can read as a theme, with [`CONTENTS`]
/// in every part an answer repeats: the file list, the tokens, the name and
/// the component settings.
fn theme_files() -> [(String, String); 3] {
    let scaffold =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("scaffold/themes/vanilla-base/tokens.json");
    let mut tokens: serde_json::Value =
        serde_json::from_slice(&std::fs::read(scaffold).expect("scaffold tokens"))
            .expect("scaffold tokens are JSON");
    tokens["color"]["probe"] = serde_json::json!({
        "$type": "color",
        "$value": "#5a4b3c",
        "$extensions": { "sakka": { "cssVar": format!("--{CONTENTS}") } }
    });
    [
        (format!("{CONTENTS}.css"), String::new()),
        ("tokens.json".to_owned(), tokens.to_string()),
        (
            "theme.toml".to_owned(),
            format!(
                "name = \"{CONTENTS}\"\n\n[components.spoiler]\nreveal_label = \"{CONTENTS}\"\n"
            ),
        ),
    ]
}

/// The route that reads the record of a build, which a restored world does not
/// have: its valid request is not found there either.
const NOT_RESTORED: &str = "/build/{id}";

/// The route that counts the posts of a category and refuses when its folder
/// holds anything else. The written files are such, so its valid request has
/// to be refused for them.
const COUNTS_POSTS: &str = "/spaces/{space}/categories/{slug}/deletion/count";

/// What the hostile names point at.
struct Targets {
    folders: Vec<PathBuf>,
    outside: TempDir,
    written: BTreeSet<String>,
    /// Those of `written` that are in `outside`.
    absolute: BTreeSet<String>,
}

impl Targets {
    fn new(project: &Path) -> Self {
        Self {
            folders: folders(project),
            outside: TempDir::new().expect("outside folder"),
            written: BTreeSet::new(),
            absolute: BTreeSet::new(),
        }
    }

    /// Write `target` into every folder, once.
    fn write_in_folders(&mut self, target: &Target) {
        match target {
            Target::File(name) => {
                for name in as_files(name) {
                    if self.written.insert(name.clone()) {
                        for folder in &self.folders {
                            std::fs::write(folder.join(&name), contents(&name))
                                .expect("write a target");
                        }
                    }
                }
            }
            Target::Folder(name) => {
                if self.written.insert(name.clone()) {
                    let files = theme_files();
                    for folder in &self.folders {
                        let theme = folder.join(name);
                        std::fs::create_dir(&theme).expect("make a target folder");
                        for (file, text) in &files {
                            std::fs::write(theme.join(file), text).expect("write a target");
                        }
                    }
                }
            }
        }
    }

    fn write_outside(&mut self, name: &str) {
        for name in as_files(name) {
            if self.written.insert(name.clone()) {
                std::fs::write(self.outside.path().join(&name), CONTENTS).expect("write a target");
                self.absolute.insert(name);
            }
        }
    }

    /// The files requests added, changed or removed in the folder the absolute
    /// names point into.
    fn changed_outside(&self) -> Vec<String> {
        let mut removed = self.absolute.clone();
        let mut changed = Vec::new();
        for entry in std::fs::read_dir(self.outside.path()).expect("read the outside folder") {
            let entry = entry.expect("read the outside folder");
            let name = entry.file_name().to_string_lossy().into_owned();
            let kept = std::fs::read(entry.path()).is_ok_and(|text| text == CONTENTS.as_bytes());
            if !(removed.remove(&name) && kept) {
                changed.push(name);
            }
        }
        changed.extend(removed);
        changed
    }

    /// Files in `project` with an unsafe name, or with `token` in their name
    /// that are none of the targets.
    fn strangers(&self, project: &Path, token: &str) -> Vec<String> {
        walkdir::WalkDir::new(project)
            .min_depth(1)
            .into_iter()
            .map(|entry| entry.expect("walk the project"))
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let made_here = name.contains(token) && !self.written.contains(&name);
                (made_here || unsafe_path(&name).is_some())
                    .then(|| entry.path().to_string_lossy().into_owned())
            })
            .collect()
    }
}

/// Send a GET as a task of its own, so a handler that never returns leaves
/// this one free to report it.
async fn get(world: &Arc<World>, actor: Actor, uri: &str, site: bool) -> Result<Reply, String> {
    let request = world.request(actor, Method::GET, uri, None);
    let world = Arc::clone(world);
    let task = tokio::spawn(async move { world.send(request, site).await });
    match tokio::time::timeout(HANG_LIMIT, task).await {
        Ok(Ok(reply)) => Ok(reply),
        Ok(Err(error)) => Err(format!("the request task failed: {error}")),
        Err(_) => Err(format!("no answer within {HANG_LIMIT:?}")),
    }
}

/// Whether `status` says nothing about the name: the server failed, or a rate
/// limit refused the request before its handler ran.
fn is_no_verdict(status: StatusCode) -> bool {
    status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS
}

/// Whether the body or a header of `reply` holds [`CONTENTS`].
fn shows_contents(reply: &Reply) -> bool {
    let mut headers = reply.headers.values().map(|value| value.as_bytes());
    reply.text().contains(CONTENTS)
        || headers.any(|value| String::from_utf8_lossy(value).contains(CONTENTS))
}

/// Whether `reply` to the valid request of `route` shows that the request
/// reached its files, beside the written ones.
fn is_answered(route: &str, reply: &Reply) -> bool {
    if route == COUNTS_POSTS {
        return reply.status == StatusCode::CONFLICT && reply.text().contains("non-post files");
    }
    reply.status.is_success()
}

/// What is wrong with `reply` to a hostile name, given the reply to the
/// harmless name in the same place.
fn problems(plain: &Reply, reply: &Reply) -> Vec<String> {
    let mut found = Vec::new();
    if is_no_verdict(reply.status) {
        found.push(format!("answered {}", reply.status));
    }
    if shows_contents(reply) && !shows_contents(plain) {
        found.push(format!(
            "answered {} with a file the name climbs to",
            reply.status
        ));
    }
    found
}

/// One request to a route, without the `site:` mark of the reader routes.
struct RouteRequest {
    route: &'static str,
    uri: String,
    actor: Actor,
    site: bool,
}

/// What the names in one place showed.
struct Walked {
    /// A line for the table.
    row: String,
    failed: Vec<String>,
}

/// Send every hostile name in the place of `slot`.
async fn walk_slot(
    world: &Arc<World>,
    targets: &mut Targets,
    request: &RouteRequest,
    slot: &Slot,
    token: &str,
) -> Walked {
    let what = format!("GET {} {}", request.route, slot.label);
    let mut failed = Vec::new();
    let send = async |name: &str| {
        let uri = with_uri_name(&request.uri, &slot.place, name);
        get(world, request.actor, &uri, request.site).await
    };
    // Written before the harmless request too, so a route that shows a file
    // whatever name it gets shows it there as well.
    targets.write_outside(&absolute_target(&slot.original, token));
    let names = hostile_names(&slot.original, token, targets.outside.path());
    for target in names.iter().filter_map(|name| name.target.as_ref()) {
        targets.write_in_folders(target);
    }
    let plain = match send(&plain_name(&slot.original, token)).await {
        Ok(plain) => plain,
        Err(reason) => {
            return Walked {
                row: what.clone(),
                failed: vec![format!("{what} harmless name: {reason}")],
            };
        }
    };
    if is_no_verdict(plain.status) {
        failed.push(format!("{what} harmless name: answered {}", plain.status));
    }
    let mut answered = Vec::new();
    for name in names {
        match send(&name.value).await {
            Ok(reply) => {
                for problem in problems(&plain, &reply) {
                    failed.push(format!("{what} {}: {problem}", name.label));
                }
                if reply.status.is_success() {
                    answered.push(format!("{} {}", name.label, reply.status.as_u16()));
                }
            }
            Err(reason) => failed.push(format!("{what} {}: {reason}", name.label)),
        }
    }
    let answered = if answered.is_empty() {
        "none".to_owned()
    } else {
        answered.join(", ")
    };
    Walked {
        row: format!(
            "{what} | harmless {} | answered {answered}",
            plain.status.as_u16()
        ),
        failed,
    }
}

async fn walk(shard: usize) -> (Vec<String>, Vec<String>) {
    let token = token(shard);
    let outside = Outside::new(&token);
    let world = Arc::new(restored_world().await);
    let project = world.state.project_dir.clone();
    let mut targets = Targets::new(&project);
    let (mut table, mut failed) = (Vec::new(), Vec::new());
    for fixture in fixtures::all().into_iter().skip(shard).step_by(SHARDS) {
        let Some(case) = (fixture.cases)(&world).into_iter().next() else {
            failed.push(format!("GET {} has no case to walk", fixture.route));
            continue;
        };
        let actor = match case.control {
            Control::Shows(actor, _) | Control::Answers(actor, _) => actor,
        };
        let (uri, site) = match case.uri.strip_prefix("site:") {
            Some(path) => (path.to_owned(), true),
            None => (case.uri, false),
        };
        let request = RouteRequest {
            route: fixture.route,
            uri,
            actor,
            site,
        };
        let template = fixture.route.strip_prefix("site:").unwrap_or(fixture.route);
        for slot in uri_slots(template, &request.uri) {
            let walked = walk_slot(&world, &mut targets, &request, &slot, &token).await;
            table.push(walked.row);
            failed.extend(walked.failed);
        }
        if fixture.route == NOT_RESTORED {
            continue;
        }
        match get(&world, actor, &request.uri, site).await {
            Ok(valid) if is_answered(fixture.route, &valid) => {}
            Ok(valid) => failed.push(format!(
                "GET {} valid request: answered {}",
                request.route, valid.status
            )),
            Err(reason) => failed.push(format!("GET {} valid request: {reason}", request.route)),
        }
    }
    for stranger in targets.strangers(&project, &token) {
        failed.push(format!("a GET left {stranger} in the project"));
    }
    for escaped in outside.take_escaped() {
        failed.push(format!("a GET left {escaped} outside the project"));
    }
    for changed in targets.changed_outside() {
        failed.push(format!(
            "a GET changed the file {changed} by an absolute name"
        ));
    }
    (table, failed)
}

/// Runs on a runtime of its own: a handler that never returns is left behind
/// when the runtime shuts down, instead of holding the test open.
fn check_shard(shard: usize) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .expect("runtime");
    let (table, failed) = runtime.block_on(walk(shard));
    runtime.shutdown_timeout(Duration::from_secs(1));
    println!("{}", table.join("\n"));
    assert!(
        failed.is_empty(),
        "names that reached the filesystem:\n{}",
        failed.join("\n")
    );
}

mod a_hostile_name_in_a_get_reads_no_other_file {
    /// One test per shard, named `shard_<n>`.
    macro_rules! shards {
        ($($test:ident => $shard:literal,)*) => {
            const _: () = assert!([$($shard),*].len() == super::SHARDS, "one test per shard");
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
    use axum::body::Bytes;
    use axum::http::HeaderMap;

    fn reply(status: StatusCode, body: &str) -> Reply {
        Reply {
            status,
            headers: HeaderMap::new(),
            body: Bytes::from(body.to_owned()),
        }
    }

    #[test]
    fn a_target_file_and_a_new_server_error_are_problems() {
        let missing = reply(StatusCode::NOT_FOUND, "");
        let read = reply(StatusCode::OK, &format!("x {CONTENTS}"));
        assert_eq!(problems(&missing, &read).len(), 1);
        assert_eq!(problems(&read, &read), Vec::<String>::new());
        let failed = reply(StatusCode::INTERNAL_SERVER_ERROR, "");
        assert_eq!(problems(&failed, &failed).len(), 1);
        for status in [StatusCode::BAD_GATEWAY, StatusCode::TOO_MANY_REQUESTS] {
            let no_verdict = reply(status, "");
            assert_eq!(problems(&missing, &no_verdict).len(), 1);
            assert_eq!(problems(&no_verdict, &no_verdict).len(), 1);
        }
        assert_eq!(problems(&missing, &missing), Vec::<String>::new());
    }

    #[test]
    fn an_unchecked_name_reaches_a_target_with_an_added_extension_or_as_a_theme() {
        let project = TempDir::new().expect("project");
        for folder in ["lib", "themes/x"] {
            std::fs::create_dir_all(project.path().join(folder)).expect("folder");
        }
        let mut targets = Targets::new(project.path());
        let outside = TempDir::new().expect("outside");
        let names = hostile_names("news", "wlk", outside.path());
        for target in names.iter().filter_map(|name| name.target.as_ref()) {
            targets.write_in_folders(target);
        }
        let reads = |path: &dyn Fn(&str) -> PathBuf| {
            names.iter().any(|name| {
                std::fs::read_to_string(path(&name.value)).is_ok_and(|text| text.contains(CONTENTS))
            })
        };
        let project = project.path();
        assert!(reads(&|name| project
            .join("lib")
            .join(format!("{name}.typ"))));
        for file in ["theme.toml", "tokens.json"] {
            assert!(
                reads(&|name| project.join("themes").join(name).join(file)),
                "{file}"
            );
        }
        assert!(targets.strangers(project, "wlk").is_empty());
        std::fs::write(project.join("themes/wlkother.css"), "").expect("write");
        assert_eq!(targets.strangers(project, "wlk").len(), 1);
    }
}
