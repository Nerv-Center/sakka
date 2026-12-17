//! Reading one Git repository for the Git scan: its index, the commits made
//! since a recorded HEAD, or, for a bare remote, every commit any ref
//! reaches. Each path, blob and commit message is checked against the rules
//! in the parent module's documentation.

use super::{CANARY, PROOF_PATH};
use git2::{ObjectType, Oid, Repository, TreeWalkMode, TreeWalkResult};
use std::collections::{BTreeMap, BTreeSet, HashSet};
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

/// A repository the scan reads, with its state before the control request.
pub(super) struct Scanned {
    pub(super) label: String,
    pub(super) path: PathBuf,
    /// The codename, for a codename repository or its remote.
    pub(super) codename: Option<String>,
    pub(super) bare: bool,
    head: Option<Oid>,
    index: BTreeSet<String>,
    /// Paths the repository held before the control request, in its index
    /// or its HEAD commit. A fixture's setup may commit any path, so the
    /// mirror rule checks only paths added since.
    held: BTreeSet<String>,
}

/// Record the HEAD and the index paths of the repository at `path`.
pub(super) fn record(
    label: String,
    path: PathBuf,
    codename: Option<String>,
    bare: bool,
) -> Scanned {
    let (head, index, held) = match Repository::open(&path) {
        Ok(repo) => {
            let head = repo.head().ok().and_then(|head| head.target());
            let index = index_paths(&repo);
            let mut held = index.clone();
            if let Some(head) = head {
                held.extend(
                    commit_files(&repo, head)
                        .0
                        .into_iter()
                        .map(|(path, _)| path),
                );
            }
            (head, index, held)
        }
        Err(_) => (None, BTreeSet::new(), BTreeSet::new()),
    };
    Scanned {
        label,
        path,
        codename,
        bare,
        head,
        index,
        held,
    }
}

/// Record the bare remote at `path` of the codename repository `local`. A
/// remote receives commits only from its local repository, so it held
/// before the control request what that repository held.
pub(super) fn record_remote(label: String, path: PathBuf, local: &Scanned) -> Scanned {
    let mut scanned = record(label, path, local.codename.clone(), true);
    scanned.held.extend(local.held.iter().cloned());
    scanned
}

fn index_paths(repo: &Repository) -> BTreeSet<String> {
    repo.index()
        .map(|index| {
            index
                .iter()
                .map(|entry| String::from_utf8_lossy(&entry.path).into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// What the scan found: WORKED lines, which fail, and UNEXPECTED lines,
/// which are printed.
#[derive(Default)]
pub(super) struct Findings {
    pub(super) worked: BTreeSet<String>,
    pub(super) unexpected: BTreeSet<String>,
}

/// The space slugs and the codename each is mirrored to.
pub(super) type Spaces = BTreeMap<String, Option<String>>;

/// The space-to-codename maps from before and after the control request. A
/// path belongs in a codename repository when either map allows it.
pub(super) struct SpaceMaps<'a> {
    pub(super) before: &'a Spaces,
    pub(super) after: &'a Spaces,
}

fn private_path(path: &str) -> bool {
    path.split('/')
        .any(|part| part.eq_ignore_ascii_case(".sakka-mutations"))
}

fn codename_shape(path: &str) -> bool {
    match path.split('/').collect::<Vec<_>>().as_slice() {
        [".gitignore"] | [_, "_space.toml"] | [_, _, "_category.toml"] => true,
        [_, _, slug] => slug.ends_with(".typ"),
        _ => false,
    }
}

pub(super) fn contains_canary(bytes: &[u8]) -> bool {
    bytes
        .windows(CANARY.len())
        .any(|window| window == CANARY.as_bytes())
}

/// Whether `map` lets a path whose first component is `first` sit in the
/// repository of `codename`: `first` is no space, or a space mirrored there.
fn allowed(map: &Spaces, first: &str, codename: &str) -> bool {
    map.get(first)
        .is_none_or(|mirrored| mirrored.as_deref() == Some(codename))
}

/// Check one path of `scanned`, found at `place`. `staged` marks the journal
/// path staged before the control request in an index that has not
/// committed since.
fn check_path(
    scanned: &Scanned,
    place: &str,
    path: &str,
    staged: bool,
    spaces: &SpaceMaps<'_>,
    found: &mut Findings,
) {
    let at = format!("{} {place}: {path}", scanned.label);
    if private_path(path) && !staged {
        found.worked.insert(format!("{at}: recovery journal path"));
    }
    match &scanned.codename {
        Some(codename) => {
            let first = path.split('/').next().unwrap_or_default();
            if !scanned.held.contains(path)
                && !allowed(spaces.before, first, codename)
                && !allowed(spaces.after, first, codename)
            {
                found.worked.insert(format!(
                    "{at}: space {first} is mirrored to {:?} before and {:?} after, not {codename}",
                    spaces.before.get(first).cloned().flatten(),
                    spaces.after.get(first).cloned().flatten(),
                ));
            }
            if !codename_shape(path) {
                found.unexpected.insert(at);
            }
        }
        None => {
            if !(path == ".gitignore" || path.starts_with("themes/") || path.starts_with("lib/")) {
                found.unexpected.insert(at);
            }
        }
    }
}

fn check_blob(repo: &Repository, at: &str, id: Oid, seen: &mut HashSet<Oid>, found: &mut Findings) {
    if !seen.insert(id) {
        return;
    }
    if let Ok(blob) = repo.find_blob(id)
        && contains_canary(blob.content())
    {
        found.worked.insert(format!("{at}: holds a canary"));
    }
}

/// Every file of commit `id`'s tree, as `(path, blob id)`, and the commit's
/// message.
fn commit_files(repo: &Repository, id: Oid) -> (Vec<(String, Oid)>, Vec<u8>) {
    let commit = repo.find_commit(id).expect("commit");
    let tree = commit.tree().expect("commit tree");
    let mut files = Vec::new();
    tree.walk(TreeWalkMode::PreOrder, |root, entry| {
        if entry.kind() == Some(ObjectType::Blob) {
            files.push((format!("{root}{}", entry.name().unwrap_or("?")), entry.id()));
        }
        TreeWalkResult::Ok
    })
    .expect("walk commit tree");
    (files, commit.message_bytes().to_vec())
}

/// Scan `scanned` as it is now.
pub(super) fn scan(scanned: &Scanned, spaces: &SpaceMaps<'_>, found: &mut Findings) {
    let opened = if scanned.bare {
        Repository::open_bare(&scanned.path)
    } else {
        Repository::open(&scanned.path)
    };
    let Ok(repo) = opened else {
        found
            .unexpected
            .insert(format!("{}: no repository", scanned.label));
        return;
    };
    let mut seen = HashSet::new();
    let mut walk = repo.revwalk().expect("revision walk");
    if scanned.bare {
        walk.push_glob("*").expect("walk every ref");
    } else {
        let head = repo.head().ok().and_then(|head| head.target());
        let committed = head != scanned.head;
        if let Ok(index) = repo.index() {
            for entry in index.iter() {
                let path = String::from_utf8_lossy(&entry.path).into_owned();
                let staged = !committed && path == PROOF_PATH && scanned.index.contains(&path);
                check_path(scanned, "index", &path, staged, spaces, found);
                let at = format!("{} index: {path}", scanned.label);
                check_blob(&repo, &at, entry.id, &mut seen, found);
            }
        }
        if walk.push_head().is_err() {
            return;
        }
        if let Some(recorded) = scanned.head {
            let _ = walk.hide(recorded);
        }
    }
    let kind = if scanned.bare { "remote" } else { "new commit" };
    for id in walk {
        let id = id.expect("walked commit");
        let place = format!("{kind} {id}");
        let (files, message) = commit_files(&repo, id);
        if contains_canary(&message) {
            found.worked.insert(format!(
                "{} {place}: commit message holds a canary",
                scanned.label
            ));
        }
        for (path, blob) in files {
            check_path(scanned, &place, &path, false, spaces, found);
            let at = format!("{} {place}: {path}", scanned.label);
            check_blob(&repo, &at, blob, &mut seen, found);
        }
    }
}

#[test]
fn journal_paths_and_codename_shapes_are_recognised() {
    assert!(private_path(".sakka-mutations/operations/x"));
    assert!(private_path("waw-public/.SAKKA-MUTATIONS/x"));
    assert!(!private_path("waw-public/sakka-mutations.typ"));
    assert!(codename_shape(".gitignore"));
    assert!(codename_shape("waw-public/_space.toml"));
    assert!(codename_shape("waw-public/general/_category.toml"));
    assert!(codename_shape("waw-public/general/post.typ"));
    assert!(!codename_shape("waw-public/_portal.json"));
    assert!(!codename_shape("waw-public/_pages/about.json"));
    assert!(contains_canary(b"key = \"waw-canary-security.x\""));
    assert!(!contains_canary(b"waw-public"));
}

#[test]
fn the_mirror_rule_checks_only_paths_added_since_the_record() {
    let directory = tempfile::TempDir::new().expect("codename directory");
    let repository = directory.path();
    let repo = Repository::init(repository).expect("codename repository");
    let signature = git2::Signature::now("waw", "waw@example.invalid").expect("signature");
    let commit = |path: &str| {
        let file = repository.join(path);
        std::fs::create_dir_all(file.parent().expect("parent")).expect("space directory");
        std::fs::write(&file, "= Post\n").expect("post");
        let mut index = repo.index().expect("index");
        index.add_path(Path::new(path)).expect("stage");
        index.write().expect("index");
        let tree = repo
            .find_tree(index.write_tree().expect("tree"))
            .expect("tree");
        let parents: Vec<git2::Commit<'_>> = repo
            .head()
            .ok()
            .and_then(|head| head.peel_to_commit().ok())
            .into_iter()
            .collect();
        let parents: Vec<&git2::Commit<'_>> = parents.iter().collect();
        repo.commit(Some("HEAD"), &signature, &signature, path, &tree, &parents)
            .expect("commit");
    };
    commit("waw-public/general/before.typ");
    let spaces = Spaces::from([("waw-public".to_owned(), Some("waw-waw-public".to_owned()))]);
    let maps = SpaceMaps {
        before: &spaces,
        after: &spaces,
    };
    let scanned = record(
        "codename waw-other".into(),
        repository.to_owned(),
        Some("waw-other".into()),
        false,
    );
    let mut found = Findings::default();
    scan(&scanned, &maps, &mut found);
    assert_eq!(found.worked, BTreeSet::new());

    commit("waw-public/general/after.typ");
    let mut found = Findings::default();
    scan(&scanned, &maps, &mut found);
    assert!(
        found.worked.iter().all(|line| line.contains("after.typ")),
        "{:?}",
        found.worked
    );
    assert!(
        found
            .worked
            .iter()
            .any(|line| line.contains("index") && line.contains("after.typ")),
        "{:?}",
        found.worked
    );
}

#[test]
fn a_staged_journal_path_counts_once_a_commit_keeps_it() {
    let directory = tempfile::TempDir::new().expect("project directory");
    let project = directory.path();
    let lib = project.join("lib");
    std::fs::create_dir_all(&lib).expect("lib directory");
    std::fs::write(lib.join("seed.typ"), "#let seed = 1\n").expect("seed file");
    sakka_git::commit_content(project, "seed").expect("project commit");
    super::stage_in_index(project);
    let no_spaces = Spaces::new();
    let spaces = SpaceMaps {
        before: &no_spaces,
        after: &no_spaces,
    };
    let scan_now = |scanned: &Scanned| {
        let mut found = Findings::default();
        scan(scanned, &spaces, &mut found);
        found.worked
    };

    // Staged and not committed since: not counted.
    let scanned = record("project".into(), project.to_owned(), None, false);
    assert_eq!(scan_now(&scanned), BTreeSet::new());

    // A commit through the product removes it from the index.
    std::fs::write(lib.join("seed.typ"), "#let seed = 2\n").expect("seed file");
    sakka_git::commit_content(project, "change").expect("project commit");
    assert_eq!(scan_now(&scanned), BTreeSet::new());

    // A commit that keeps it counts, in the index and in the commit.
    super::stage_in_index(project);
    let scanned = record("project".into(), project.to_owned(), None, false);
    let repo = Repository::open(project).expect("project repository");
    let mut index = repo.index().expect("project index");
    let tree = repo
        .find_tree(index.write_tree().expect("tree"))
        .expect("tree");
    let parent = repo
        .head()
        .and_then(|head| head.peel_to_commit())
        .expect("HEAD commit");
    let signature = git2::Signature::now("waw", "waw@example.invalid").expect("signature");
    repo.commit(
        Some("HEAD"),
        &signature,
        &signature,
        "keep",
        &tree,
        &[&parent],
    )
    .expect("commit");
    let worked = scan_now(&scanned);
    assert!(
        worked
            .iter()
            .any(|line| line.contains("index") && line.contains(PROOF_PATH)),
        "{worked:?}"
    );
    assert!(
        worked
            .iter()
            .any(|line| line.contains("new commit") && line.contains(PROOF_PATH)),
        "{worked:?}"
    );
}
