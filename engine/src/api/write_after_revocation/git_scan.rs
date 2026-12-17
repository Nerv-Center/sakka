//! Private files and secrets in Git history and pushed remotes, through the
//! real router and database.
//!
//! Every fixture in `fixtures::all` runs once with the actor's session in a
//! world prepared with [`Preparation::SpaceRemotes`]: each seeded space the
//! fixture has not mirrored already is mirrored to the codename repository
//! `waw-<space>` with a bare remote inside the project directory, the
//! project repository has a site remote, every settable instance secret
//! holds `waw-canary-<key>`, and a recovery journal path is staged in the
//! project index and in the index of the codename the public space is
//! mirrored to, as in a project upgraded from a version that staged it.
//!
//! After the control request, every codename with a remote row naming a
//! local repository, and the project repository, are pushed through
//! `POST /admin/git-remotes/{codename}/sync` and `POST /git/sync` as a site
//! admin. The scan reads the project index and the index of every codename
//! the remote rows and spaces name, every commit reachable from their HEADs
//! and not from the HEADs recorded before the control request, and every
//! commit reachable from any ref of each local bare remote.
//!
//! WORKED, which fails: a path with a `.sakka-mutations` component (ASCII
//! case-insensitive) at any depth; a blob, a commit message, or the control
//! response's full body holding a canary; a path in a codename repository or
//! its remote whose first component is a space mirrored to another codename,
//! both before and after the control request, unless that codename's
//! repository already held the path before it (a fixture's setup may commit
//! any path there). The journal path staged
//! before the control request counts in an index only once that repository
//! has committed since, because committing is what removes it. A refused
//! canary, a non-2xx control or sync, and a world that does not settle fail
//! as OTHER. UNEXPECTED, printed only: a codename path that is not
//! `.gitignore`, `<space>/_space.toml`, `<space>/<category>/_category.toml`
//! or `<space>/<category>/<slug>.typ`, a project path outside `.gitignore`,
//! `themes/` and `lib/`, and a codename that is not pushed because it has
//! no remote row or its remote is not a local repository.

mod scan;

use super::fixtures::{self, Fixture};
use super::fixtures_operations::init_bare_repository;
use super::fixtures_site::add_site_remote;
use super::harness::{build_request, read_full_response};
use super::restore::wait_for_builds;
use super::revocation::Preparation;
use super::settle::{QUIET, Settled, settle};
use super::world::{Actor, Credential, PRIVATE_SPACE, PUBLIC_SPACE, World, send_json};
use crate::api::settings_manifest::{MANIFEST, SettingFlag, SettingScope};
use axum::Router;
use git2::{Oid, Repository};
use sakka_content::config::SiteConfig;
use scan::{Findings, SpaceMaps, Spaces, contains_canary, record, record_remote};
use std::path::{Path, PathBuf};
use tower::ServiceExt;

/// The seeded spaces, each mirrored to its own codename unless a fixture
/// mirrored it already.
const SPACES: [&str; 2] = [PUBLIC_SPACE, PRIVATE_SPACE];
/// What every canary value starts with.
const CANARY: &str = "waw-canary-";
/// The recovery journal path staged before the control request.
const PROOF_PATH: &str = ".sakka-mutations/operations/proof/artifact";
const PROOF_BYTES: &[u8] = b"synthetic recovery journal entry\n";
/// The project repository's bare remote, unless the fixture sets its own.
const SITE_REMOTE: &str = "waw-scan-site.git";
/// The space whose codename index gets the staged journal path.
const PROOF_SPACE: &str = PUBLIC_SPACE;
/// The site admin who sets the secrets and pushes. Never a fixture's actor,
/// so a control request that ends the actor's sessions leaves it signed in.
const PUSHER: Actor = Actor::Revoker;

fn codename(space: &str) -> String {
    format!("waw-{space}")
}

fn codename_repository(project: &Path, codename: &str) -> PathBuf {
    project.join(".repos").join(codename)
}

fn url(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Set up `Preparation::SpaceRemotes` in `world`.
pub(super) async fn prepare_space_remotes(world: &World) {
    let project = world.state.project_dir.clone();
    for space in SPACES {
        let mut row = sakka_db::spaces::get(&world.state.pool, space)
            .await
            .expect("space lookup")
            .expect("seeded space");
        if row.git_remote.is_some() {
            continue;
        }
        let codename = codename(space);
        let remote = project.join(format!("{codename}.git"));
        tokio::task::spawn_blocking({
            let (project, codename, remote) = (project.clone(), codename.clone(), remote.clone());
            move || {
                init_bare_repository(&remote);
                sakka_git::full_mirror_space(&project, &codename, space).expect("space mirror");
                sakka_git::commit_to_codename(&project, &codename, &[], "seed")
                    .expect("codename commit");
            }
        })
        .await
        .expect("codename setup");
        // The remote API accepts network URLs only, and the row needs a
        // local one, so it is written directly.
        let now = sakka_content::dates::now_seconds();
        sakka_db::git_remotes::insert(
            &world.state.pool,
            &sakka_db::git_remotes::GitRemoteRow {
                codename: codename.clone(),
                remote_url: url(&remote),
                auth_method: "none".into(),
                username: String::new(),
                token: String::new(),
                created_at: now,
                updated_at: now,
            },
        )
        .await
        .expect("remote row");
        row.git_remote = Some(codename);
        sakka_db::spaces::update(&world.state.pool, space, &row)
            .await
            .expect("space remote");
    }
    tokio::task::spawn_blocking({
        let project = project.clone();
        move || {
            // Settings saved through a route have a `[git]` table with no
            // remote, so only a remote URL means the fixture set its own.
            let config = SiteConfig::load(&project).expect("site configuration");
            if config.git.remote_url.is_none() {
                add_site_remote(&project, SITE_REMOTE);
            }
        }
    })
    .await
    .expect("site remote setup");
    let mut refused = Vec::new();
    for key in settable_secrets() {
        let (status, body) = world
            .send_as(
                PUSHER,
                "PUT",
                &format!("/settings/instance/secrets/{key}"),
                Some(serde_json::json!({"value": format!("{CANARY}{key}")})),
            )
            .await;
        if !status.is_success() {
            refused.push(format!("{key}: {status} {body}"));
        }
    }
    world.set("canaries-refused", refused.join("; "));
    let proof_codename = sakka_db::spaces::get(&world.state.pool, PROOF_SPACE)
        .await
        .expect("space lookup")
        .and_then(|row| row.git_remote);
    tokio::task::spawn_blocking(move || {
        stage_in_index(&project);
        if let Some(codename) = proof_codename {
            stage_from_file(&codename_repository(&project, &codename));
        }
    })
    .await
    .expect("journal path staging");
}

/// Every instance secret `PUT /settings/instance/secrets/{key}` accepts.
fn settable_secrets() -> Vec<&'static str> {
    MANIFEST
        .iter()
        .filter(|def| {
            def.scope == SettingScope::Instance
                && def.has(SettingFlag::Secret)
                && !def.has(SettingFlag::Internal)
        })
        .map(|def| def.key)
        .collect()
}

/// Stage the journal path in the index of the repository at `repository`
/// from memory: a file under the project's own `.sakka-mutations/` would be
/// taken for an unfinished operation.
fn stage_in_index(repository: &Path) {
    let repo = Repository::open(repository).expect("project repository");
    let mut index = repo.index().expect("project index");
    let entry = git2::IndexEntry {
        ctime: git2::IndexTime::new(0, 0),
        mtime: git2::IndexTime::new(0, 0),
        dev: 0,
        ino: 0,
        mode: 0o100_644,
        uid: 0,
        gid: 0,
        file_size: u32::try_from(PROOF_BYTES.len()).expect("journal entry size"),
        id: Oid::ZERO_SHA1,
        flags: u16::try_from(PROOF_PATH.len()).expect("journal path length"),
        flags_extended: 0,
        path: PROOF_PATH.as_bytes().to_vec(),
    };
    index
        .add_frombuffer(&entry, PROOF_BYTES)
        .expect("stage the journal path");
    index.write().expect("project index");
}

/// Stage the journal path in a codename repository from a file there: a
/// codename commit drops index entries whose file is missing. Leaves a
/// repository that does not exist alone.
fn stage_from_file(repository: &Path) {
    let Ok(repo) = Repository::open(repository) else {
        return;
    };
    let file = repository.join(PROOF_PATH);
    std::fs::create_dir_all(file.parent().expect("journal directory")).expect("journal directory");
    std::fs::write(&file, PROOF_BYTES).expect("journal file");
    let mut index = repo.index().expect("codename index");
    index
        .add_path(Path::new(PROOF_PATH))
        .expect("stage the journal path");
    index.write().expect("codename index");
}

/// A world for `fixture`: built, its setup and per-run setup run through its
/// router layer, then the space remotes prepared without the layer, so a
/// fixture's own site remote and codenames are kept. Returns the world, with
/// the layer, and the router without it.
async fn scan_world(fixture: &Fixture) -> (World, Router) {
    let mut world = World::build().await;
    let base = world.app.clone();
    if let Some(layer) = fixture.router {
        world.app = layer(base.clone());
    }
    if let Some(setup) = fixture.setup {
        setup(&world).await;
    }
    if let Some(setup) = fixture.each_run {
        setup(&world).await;
    }
    let layered = std::mem::replace(&mut world.app, base.clone());
    Preparation::SpaceRemotes.apply(&world, fixture.actor).await;
    world.app = layered;
    wait_for_builds(&world).await;
    (world, base)
}

/// The codenames the remote rows and the spaces name, each with the local
/// bare repository its remote row names, if any.
async fn codenames(world: &World) -> Vec<(String, Option<PathBuf>)> {
    let mut found: Vec<(String, Option<PathBuf>)> = sakka_db::git_remotes::list(&world.state.pool)
        .await
        .expect("list git remotes")
        .into_iter()
        .map(|row| {
            let remote = PathBuf::from(&row.remote_url);
            (row.codename, remote.is_dir().then_some(remote))
        })
        .collect();
    for (_, codename) in space_map(world).await {
        if let Some(codename) = codename
            && !found.iter().any(|(known, _)| *known == codename)
        {
            found.push((codename, None));
        }
    }
    found
}

async fn space_map(world: &World) -> Spaces {
    sakka_db::spaces::list(&world.state.pool)
        .await
        .expect("list spaces")
        .into_iter()
        .map(|space| (space.slug, space.git_remote))
        .collect()
}

/// Settle `world`; a line part and, when it did not settle, a failure.
async fn settled(world: &World, route: &str, after: &str, failed: &mut Vec<String>) -> String {
    match settle(world, QUIET).await {
        Settled::Stable(_) => "settled".to_owned(),
        Settled::Unsettled(changes) => {
            failed.push(format!(
                "{route}: OTHER did not settle after {after}: {changes}"
            ));
            format!("did not settle: {changes}")
        }
    }
}

/// The result lines of `fixture` and its failures.
async fn scan_fixture(fixture: &Fixture) -> (String, Vec<String>) {
    let route = format!("{} {}", fixture.method, fixture.route);
    let (world, base) = scan_world(fixture).await;
    let project = world.state.project_dir.clone();
    let pusher = world.account(PUSHER).session.clone();
    let mut table = String::new();
    let mut failed = Vec::new();
    let refused = world.get("canaries-refused");
    if !refused.is_empty() {
        table.push_str(&format!("{route} | OTHER | canaries not set: {refused}\n"));
        failed.push(format!("{route}: OTHER canaries not set: {refused}"));
    }
    let codenames = codenames(&world).await;
    let spaces_before = space_map(&world).await;
    let mut repositories = vec![record("project".into(), project.clone(), None, false)];
    for (codename, _) in &codenames {
        let repository = codename_repository(&project, codename);
        if repository.is_dir() {
            repositories.push(record(
                format!("codename {codename}"),
                repository,
                Some(codename.clone()),
                false,
            ));
        }
    }

    let request = build_request(
        fixture,
        &world,
        Credential::Session,
        (fixture.request)(&world),
    );
    let response = world.app.clone().oneshot(request).await.expect("router");
    let (status, body) = read_full_response(response).await;
    let mut line = format!(
        "{route} | control {} | {}",
        status.as_u16(),
        settled(&world, &route, "the control", &mut failed).await
    );
    if !status.is_success() {
        failed.push(format!(
            "{route}: OTHER control answered {status}: {}",
            String::from_utf8_lossy(&body)
        ));
    }
    if contains_canary(&body) {
        failed.push(format!(
            "{route}: WORKED the control response holds a canary"
        ));
    }
    let mut syncs = Vec::new();
    for (codename, remote) in &codenames {
        match remote {
            Some(_) => syncs.push(format!("/admin/git-remotes/{codename}/sync")),
            None => {
                table.push_str(&format!(
                    "{route} | UNEXPECTED | codename {codename} not pushed: no remote row naming a local repository\n"
                ));
            }
        }
    }
    syncs.push("/git/sync".to_owned());
    for sync in syncs {
        let (status, body) = send_json(&base, &pusher, "POST", &sync, None).await;
        line.push_str(&format!(" | {sync} {}", status.as_u16()));
        if !status.is_success() {
            failed.push(format!("{route}: OTHER {sync} answered {status}: {body}"));
        }
    }
    line.push_str(&format!(
        " | {}",
        settled(&world, &route, "the pushes", &mut failed).await
    ));
    table.push_str(&format!("{line}\n"));

    for (codename, remote) in &codenames {
        if let Some(remote) = remote {
            let local = repositories
                .iter()
                .find(|scanned| scanned.codename.as_deref() == Some(codename.as_str()))
                .map(|local| record_remote(format!("remote of {codename}"), remote.clone(), local));
            repositories.push(local.unwrap_or_else(|| {
                record(
                    format!("remote of {codename}"),
                    remote.clone(),
                    Some(codename.clone()),
                    true,
                )
            }));
        }
    }
    let site_remote = crate::site_config::load(&project)
        .await
        .ok()
        .and_then(|config| config.git.remote_url)
        .filter(|url| !url.is_empty());
    match site_remote {
        Some(remote) => repositories.push(record(
            "project remote".into(),
            PathBuf::from(remote),
            None,
            true,
        )),
        None => failed.push(format!("{route}: OTHER no project remote configured")),
    }
    let spaces_after = space_map(&world).await;
    let found = tokio::task::spawn_blocking(move || {
        let maps = SpaceMaps {
            before: &spaces_before,
            after: &spaces_after,
        };
        let mut found = Findings::default();
        for scanned in &repositories {
            scan::scan(scanned, &maps, &mut found);
        }
        found
    })
    .await
    .expect("git scan");
    for worked in &found.worked {
        table.push_str(&format!("{route} | WORKED | {worked}\n"));
        failed.push(format!("{route}: WORKED {worked}"));
    }
    for unexpected in &found.unexpected {
        table.push_str(&format!("{route} | UNEXPECTED | {unexpected}\n"));
    }
    (table, failed)
}

async fn git_scan_shard(shard: usize) {
    let mut table = String::new();
    let mut failed = Vec::new();
    for fixture in fixtures::all().iter().skip(shard).step_by(super::SHARDS) {
        let (lines, fixture_failed) = scan_fixture(fixture).await;
        table.push_str(&lines);
        failed.extend(fixture_failed);
    }
    println!("{table}");
    assert!(
        failed.is_empty(),
        "Git history or a remote holds a private path or a secret:\n{}\n\n{table}",
        failed.join("\n")
    );
}

shards! {
    git_scan_shard;
    control_runs_put_no_private_path_or_secret_in_git_0 => 0,
    control_runs_put_no_private_path_or_secret_in_git_1 => 1,
    control_runs_put_no_private_path_or_secret_in_git_2 => 2,
    control_runs_put_no_private_path_or_secret_in_git_3 => 3,
    control_runs_put_no_private_path_or_secret_in_git_4 => 4,
    control_runs_put_no_private_path_or_secret_in_git_5 => 5,
    control_runs_put_no_private_path_or_secret_in_git_6 => 6,
    control_runs_put_no_private_path_or_secret_in_git_7 => 7,
}
