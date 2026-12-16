//! Audit insert failure through the real router and database.
//!
//! For every fixture whose control run adds a row to `audit_log`, the same
//! request runs again in a restored world where every `audit_log` insert
//! fails, and the run is classified:
//!
//! - `ATOMIC`: a non-2xx answer and no change in the snapshot. The audit row
//!   shares the change's transaction, so neither commits.
//! - `LOUD`: a non-2xx answer while the change stands. Only routes whose
//!   change is a file or git write, which no database transaction can undo,
//!   may answer this way; they are listed in [`LOUD_BY_DESIGN`].
//! - `SILENT`: a 2xx answer. The change stands without the row that
//!   describes it.
//!
//! `SILENT` fails the test, and so does a `LOUD` route not in
//! `LOUD_BY_DESIGN` or a listed route that is no longer `LOUD`.
//!
//! The audit actions each route's control run writes are pinned in
//! [`PINNED_ACTIONS`]; a route not listed there must write none. A route
//! whose row goes missing, or is written after the response, then fails
//! here even where the source scan in `audit_write_tests` cannot see why.

use super::fixtures::{self, Fixture};
use super::harness::{PreparedWorlds, build_request, run_world, send};
use super::revocation::{Preparation, credentials};
use super::snapshot::Snapshot;
use super::world::World;

/// Tests the fixtures are split across. Each test classifies its fixtures
/// one at a time, so libtest's thread count bounds how many fixture worlds
/// hold database connections at once, as it does for every other harness
/// test.
const SHARDS: usize = 8;

/// Routes that answer non-2xx with their change in place when the audit
/// insert fails, as `(method, route, why)`. The change is a file or git
/// write the request has finished before it writes the audit row.
const LOUD_BY_DESIGN: &[(&str, &str, &str)] = &[
    (
        "POST",
        "/git/sync",
        "the push has reached the remote before the row is written",
    ),
    (
        "POST",
        "/media",
        "the bytes are stored before the metadata transaction; the claim stays for recovery",
    ),
    (
        "DELETE",
        "/media/{*filename}",
        "the bytes are deleted before the metadata transaction; the claim stays for recovery",
    ),
    (
        "POST",
        "/admin/media/bulk-delete",
        "each file's bytes are deleted before its metadata transaction; the claim stays for recovery",
    ),
    (
        "POST",
        "/admin/media/bulk-move",
        "the files are renamed before the batch's metadata transaction; the claims stay for recovery",
    ),
    (
        "POST",
        "/admin/media/move",
        "the bytes are renamed before the metadata transaction; the claim stays for recovery",
    ),
    (
        "POST",
        "/admin/media/migrate",
        "each file is copied before its metadata and audit transaction; the claim stays for recovery",
    ),
];

/// The audit actions each route's control run writes, in order, as
/// `(method, route, actions)`. Every other fixture's control run writes none.
const PINNED_ACTIONS: &[(&str, &str, &[&str])] = &[
    ("PATCH", "/admin/users/{id}/role", &["user.role_change"]),
    ("DELETE", "/admin/users/{id}", &["user.delete"]),
    (
        "PUT",
        "/admin/users/{id}/upload-allowance",
        &["user.upload_allowance_change"],
    ),
    (
        "PUT",
        "/admin/spaces/{space}/invite-policy",
        &["space.role_ceiling_update"],
    ),
    (
        "PUT",
        "/admin/spaces/{space}/customization-policy",
        &["space.customization_policy_update"],
    ),
    ("POST", "/spaces/{space}/invitations", &["invite.create"]),
    ("POST", "/admin/settings/import", &["settings.update"]),
    ("POST", "/admin/git-remotes", &["git_remote.create"]),
    (
        "PUT",
        "/admin/git-remotes/{codename}",
        &["git_remote.update"],
    ),
    (
        "DELETE",
        "/admin/git-remotes/{codename}",
        &["git_remote.delete"],
    ),
    (
        "POST",
        "/admin/git-remotes/{codename}/sync",
        &["git_remote.sync"],
    ),
    ("POST", "/admin/media/bulk-delete", &["media.delete"]),
    ("POST", "/admin/media/bulk-move", &["media.move"]),
    ("POST", "/admin/media/move", &["media.move"]),
    ("POST", "/admin/media/migrate", &["settings.update"]),
    (
        "DELETE",
        "/admin/honeypot/{ip}",
        &["crawler.honeypot_unblock"],
    ),
    ("POST", "/spaces", &["space.create"]),
    ("PUT", "/spaces/{space}", &["space.update"]),
    ("POST", "/spaces/{space}/categories", &["category.create"]),
    (
        "PUT",
        "/spaces/{space}/categories/{slug}",
        &["category.update"],
    ),
    (
        "DELETE",
        "/spaces/{space}/categories/{slug}",
        &["category.delete"],
    ),
    ("POST", "/spaces/{space}/{category}/posts", &["post.create"]),
    (
        "PUT",
        "/spaces/{space}/{category}/posts/{slug}",
        &["post.update"],
    ),
    (
        "DELETE",
        "/spaces/{space}/{category}/posts/{slug}",
        &["post.delete"],
    ),
    ("PUT", "/post-documents/{postId}", &["post.update"]),
    (
        "POST",
        "/post-documents/{postId}/publish",
        &["post.publish"],
    ),
    (
        "POST",
        "/post-documents/{postId}/unpublish",
        &["post.update"],
    ),
    ("POST", "/spaces/{space}/post-documents", &["post.create"]),
    (
        "POST",
        "/spaces/{space}/post-documents/resolve/{category}/{document_slug}",
        &["post.update"],
    ),
    (
        "POST",
        "/spaces/{space}/post-documents/import",
        &["post.create"],
    ),
    ("PUT", "/post-documents/{postId}/schedule", &["post.update"]),
    (
        "DELETE",
        "/post-documents/{postId}/schedule",
        &["post.update"],
    ),
    ("POST", "/post-documents/{postId}/restore", &["post.update"]),
    ("POST", "/post-documents/{postId}/discard", &["post.update"]),
    ("PUT", "/post-documents/{postId}/location", &["post.update"]),
    ("DELETE", "/post-documents/{postId}", &["post.delete"]),
    (
        "POST",
        "/spaces/{space}/{category}/posts/{slug}/move",
        &["post.update"],
    ),
    ("POST", "/media", &["media.upload"]),
    ("DELETE", "/media/{*filename}", &["media.delete"]),
    ("PATCH", "/settings/instance", &["settings.update"]),
    (
        "PUT",
        "/settings/instance/secrets/{key}",
        &["settings.update"],
    ),
    (
        "DELETE",
        "/settings/instance/secrets/{key}",
        &["settings.update"],
    ),
    ("PATCH", "/settings/space/{space}", &["space.update"]),
    ("POST", "/themes", &["theme.create"]),
    ("DELETE", "/themes/{name}", &["theme.delete"]),
    ("PUT", "/themes/{name}/files/{*path}", &["theme.update"]),
    ("PUT", "/themes/{name}/tokens", &["theme.update"]),
    ("PUT", "/themes/{name}/structure", &["theme.update"]),
    ("PUT", "/themes/{name}/background", &["theme.update"]),
    ("PUT", "/auth/password", &["user.password_change"]),
    ("POST", "/auth/logout", &["user.logout"]),
    ("DELETE", "/auth/passkeys/{id}", &["passkey.delete"]),
    ("DELETE", "/auth/totp", &["user.totp.remove"]),
    ("PUT", "/lib/{name}", &["lib.update"]),
    ("DELETE", "/lib/{name}", &["lib.delete"]),
    ("PUT", "/git/config", &["git.config"]),
    ("POST", "/git/sync", &["git.sync"]),
    ("PUT", "/themes/{name}/decoration", &["theme.update"]),
    ("POST", "/themes/{name}/export", &["theme.export"]),
    ("POST", "/themes/import", &["theme.import"]),
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Class {
    /// The control run wrote no audit row.
    NoAudit,
    Atomic,
    Loud,
    Silent,
    /// The control run did not answer 2xx.
    Broken(String),
}

impl Class {
    fn name(&self) -> &'static str {
        match self {
            Class::NoAudit => "NO-AUDIT",
            Class::Atomic => "ATOMIC",
            Class::Loud => "LOUD",
            Class::Silent => "SILENT",
            Class::Broken(_) => "BROKEN",
        }
    }
}

struct Row {
    method: String,
    route: &'static str,
    /// Audit actions the control run wrote.
    actions: Vec<String>,
    class: Class,
    /// Status of the run with failing audit inserts.
    status: String,
    /// Snapshot changes of the run with failing audit inserts.
    changes: String,
}

/// Every audit row, as `(id, action)`.
async fn audit_rows(world: &World) -> Vec<(i64, String)> {
    sqlx::query_as::<_, (i64, String)>("SELECT id, action FROM audit_log ORDER BY id")
        .fetch_all(&world.state.pool)
        .await
        .expect("read audit_log")
}

/// The actions of audit rows added after `before`. The rows are read once,
/// right after the response: no audit write may outlive its request (see
/// `audit_write_tests`), so a row that is missing then was never written.
async fn added_actions(world: &World, before: &[(i64, String)]) -> Vec<String> {
    let last = before.last().map_or(0, |(id, _)| *id);
    audit_rows(world)
        .await
        .into_iter()
        .filter(|(id, _)| *id > last)
        .map(|(_, action)| action)
        .collect()
}

async fn classify(fixture: &Fixture) -> Row {
    let mut prepared = PreparedWorlds::new(fixture);
    let run = prepared.get(Preparation::Seeded).await;
    let credential = credentials(fixture.actor)[0];
    let mut row = Row {
        method: fixture.method.to_string(),
        route: fixture.route,
        actions: Vec::new(),
        class: Class::NoAudit,
        status: "-".into(),
        changes: "-".into(),
    };

    let world = run_world(fixture, &prepared.worlds, run).await;
    let before = audit_rows(&world).await;
    let request = build_request(fixture, &world, credential, (fixture.request)(&world));
    let (status, body) = send(&world, request).await;
    if !status.is_success() {
        row.class = Class::Broken(format!("control returned {status}: {body}"));
        prepared.worlds.release().await;
        return row;
    }
    row.actions = added_actions(&world, &before).await;
    if row.actions.is_empty() {
        prepared.worlds.release().await;
        return row;
    }

    let world = run_world(fixture, &prepared.worlds, run).await;
    sakka_db::test_support::reject_write(&world.state.pool, "audit_log", "INSERT").await;
    let request = build_request(fixture, &world, credential, (fixture.request)(&world));
    let before = Snapshot::take(&world).await;
    let (status, body) = send(&world, request).await;
    let after = Snapshot::take(&world).await;
    sakka_db::test_support::allow_write(&world.state.pool, "audit_log", "INSERT").await;
    let changes = before.diff(&after);
    row.status = status.as_u16().to_string();
    row.class = if status.is_success() {
        Class::Silent
    } else if changes.is_empty() {
        Class::Atomic
    } else {
        Class::Loud
    };
    row.changes = if row.class == Class::Atomic {
        changes.to_string()
    } else {
        let mut body = body;
        body.truncate(120);
        format!("{changes}; body: {body}")
    };
    prepared.worlds.release().await;
    row
}

/// The fixtures of shard `shard`, classified one at a time, in fixture
/// order.
async fn classify_shard(shard: usize) -> Vec<Row> {
    let mut rows = Vec::new();
    for fixture in fixtures::all().iter().skip(shard).step_by(SHARDS) {
        rows.push(classify(fixture).await);
    }
    rows
}

/// Failures in `rows`: every `SILENT` or broken run, every `LOUD` route not
/// in `loud_by_design`, every listed route that is not `LOUD`, and every
/// control run whose actions differ from `pinned`. Routes no fixture sends
/// are [`unsent`]'s.
fn failures(
    rows: &[Row],
    loud_by_design: &[(&str, &str, &str)],
    pinned: &[(&str, &str, &[&str])],
) -> Vec<String> {
    let listed = |row: &Row| {
        loud_by_design
            .iter()
            .any(|(method, route, _)| *method == row.method && *route == row.route)
    };
    let mut failed = Vec::new();
    for row in rows {
        if !matches!(row.class, Class::Broken(_)) {
            let expected = pinned
                .iter()
                .find(|(method, route, _)| *method == row.method && *route == row.route)
                .map_or(&[][..], |(_, _, actions)| *actions);
            if row.actions != expected {
                failed.push(format!(
                    "{} {}: the control run wrote {:?}, pinned {expected:?}",
                    row.method, row.route, row.actions
                ));
            }
        }
        match &row.class {
            Class::Silent => failed.push(format!(
                "{} {}: SILENT, answered {} with audit inserts failing",
                row.method, row.route, row.status
            )),
            Class::Broken(reason) => {
                failed.push(format!("{} {}: {reason}", row.method, row.route));
            }
            Class::Loud if !listed(row) => failed.push(format!(
                "{} {}: LOUD on a route not listed as a file or git write",
                row.method, row.route
            )),
            Class::Atomic | Class::NoAudit if listed(row) => failed.push(format!(
                "{} {}: listed as LOUD by design but {}",
                row.method,
                row.route,
                row.class.name()
            )),
            _ => {}
        }
    }
    failed
}

fn render(rows: &[Row]) -> String {
    let mut table = String::new();
    for row in rows {
        table.push_str(&format!(
            "{} {} | {} | {} | {} | {}\n",
            row.method,
            row.route,
            if row.actions.is_empty() {
                "-".to_owned()
            } else {
                row.actions.join(",")
            },
            row.class.name(),
            row.status,
            row.changes
        ));
    }
    table
}

async fn check_shard(shard: usize) {
    let rows = classify_shard(shard).await;
    let table = render(&rows);
    println!("{table}");
    let failed = failures(&rows, LOUD_BY_DESIGN, PINNED_ACTIONS);
    assert!(
        failed.is_empty(),
        "audit insert failure:
{}

{table}",
        failed.join(
            "
"
        )
    );
}

/// One test per shard, named `shard_<n>`.
macro_rules! shards {
    ($($test:ident => $shard:literal,)*) => {
        const _: () = assert!([$($shard),*].len() == SHARDS, "one test per shard");
        $(
            #[tokio::test]
            async fn $test() {
                super::check_shard($shard).await;
            }
        )*
    };
}

mod a_failed_audit_insert_never_answers_success {
    use super::SHARDS;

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

#[test]
fn every_pinned_and_loud_route_has_a_fixture() {
    let sent: Vec<(String, &str)> = fixtures::all()
        .iter()
        .map(|fixture| (fixture.method.to_string(), fixture.route))
        .collect();
    let failed = unsent(&sent, LOUD_BY_DESIGN, PINNED_ACTIONS);
    assert!(
        failed.is_empty(),
        "{}",
        failed.join(
            "
"
        )
    );
}

/// Every pinned or `LOUD`-by-design route that no fixture in `sent` sends,
/// where `sent` is each fixture's `(method, route)`.
fn unsent(
    sent: &[(String, &str)],
    loud_by_design: &[(&str, &str, &str)],
    pinned: &[(&str, &str, &[&str])],
) -> Vec<String> {
    let sends = |method: &str, route: &str| {
        sent.iter()
            .any(|(sent_method, sent_route)| sent_method == method && *sent_route == route)
    };
    let mut failed = Vec::new();
    for (method, route, _) in loud_by_design {
        if !sends(method, route) {
            failed.push(format!(
                "{method} {route}: listed as LOUD by design, but no fixture sends it"
            ));
        }
    }
    for (method, route, _) in pinned {
        if !sends(method, route) {
            failed.push(format!("{method} {route}: pinned, but no fixture sends it"));
        }
    }
    failed
}

#[test]
fn a_pinned_or_loud_route_without_a_fixture_is_reported() {
    let sent = [("POST".to_owned(), "/sent")];
    let loud = [("POST", "/sent", "why"), ("DELETE", "/gone", "why")];
    let pinned: [(&str, &str, &[&str]); 2] = [("POST", "/sent", &["a"]), ("PUT", "/gone", &["b"])];
    assert_eq!(
        unsent(&sent, &loud, &pinned),
        [
            "DELETE /gone: listed as LOUD by design, but no fixture sends it",
            "PUT /gone: pinned, but no fixture sends it",
        ]
    );
}
