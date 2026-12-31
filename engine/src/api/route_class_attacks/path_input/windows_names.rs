//! Names that Win32 maps to another file: a device name as the last part of
//! a path (`NUL`, `CON`, `AUX`, `COM1`), and a trailing dot, which Win32
//! strips. Compiled only on Windows.
//!
//! The reads of theme files and preview assets named after a device must
//! answer with a 4xx within five seconds; a read that opens the console waits
//! for input. Restoring a trashed post under `rb-public.` and restoring a Git
//! version whose category is `con` must be refused with 400, with no post row
//! or folder under the aliased name.

use super::support::{PUBLIC_SPACE, Site, device_named_entries, send};
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use serde_json::json;
use std::time::Duration;

/// How long a read of a device name may take.
const ANSWER_LIMIT: Duration = Duration::from_secs(5);

fn get_request(session: Option<&str>, uri: &str) -> Request<Body> {
    let mut builder = Request::builder().method("GET").uri(uri);
    if let Some(session) = session {
        builder = builder.header(header::COOKIE, format!("sakka_session={session}"));
    }
    builder.body(Body::empty()).expect("request")
}

/// Each read runs as its own task on a runtime this test owns, so a read
/// that never ends is reported as a failure and its thread is left behind
/// when the runtime shuts down, instead of holding the test open.
#[test]
fn reading_a_theme_file_named_after_a_device_answers_quickly_with_a_client_error() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .expect("runtime");
    let answers = runtime.block_on(async {
        let site = Site::open().await;
        site.install_default_theme();
        site.install_theme_copy("x");
        let preview = site
            .call(
                &site.admin,
                "POST",
                "/preview/html",
                json!({ "html": "<p>preview</p>", "theme": "x" }),
            )
            .await;
        assert!(preview.status.is_success(), "preview stored: {preview:?}");
        let token = serde_json::from_str::<serde_json::Value>(&preview.body)
            .expect("preview answer is JSON")["token"]
            .as_str()
            .expect("preview token")
            .to_owned();

        let mut reads = Vec::new();
        for name in ["NUL", "CON", "AUX", "COM1", "CON.css"] {
            reads.push((Some(site.admin.clone()), format!("/themes/x/files/{name}")));
            reads.push((None, format!("/preview/assets/{token}/x/{name}")));
        }
        let mut answers = Vec::new();
        for (session, uri) in reads {
            let app = site.app.clone();
            let request = get_request(session.as_deref(), &uri);
            let task = tokio::spawn(async move { send(&app, request).await });
            let answer = match tokio::time::timeout(ANSWER_LIMIT, task).await {
                Ok(Ok(reply)) if reply.status.is_client_error() => Ok(()),
                Ok(Ok(reply)) => Err(format!("{} {}", reply.status, reply.body)),
                Ok(Err(error)) => Err(format!("the request task failed: {error}")),
                Err(_) => Err(format!("no answer within {ANSWER_LIMIT:?}")),
            };
            answers.push((uri, answer));
        }
        answers
    });
    runtime.shutdown_timeout(Duration::from_secs(1));

    let failures: Vec<String> = answers
        .into_iter()
        .filter_map(|(uri, answer)| answer.err().map(|error| format!("GET {uri}: {error}")))
        .collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

async fn posts_in_space(site: &Site, space: &str) -> i64 {
    sqlx::query_scalar(sakka_db::sq("SELECT COUNT(*) FROM posts WHERE space = $1"))
        .bind(space)
        .fetch_one(&site.state.pool)
        .await
        .expect("count posts")
}

#[tokio::test]
async fn restoring_from_trash_refuses_a_space_name_with_a_trailing_dot() {
    let site = Site::open().await;
    let created = site
        .call(
            &site.author,
            "POST",
            &format!("/spaces/{PUBLIC_SPACE}/general/posts"),
            json!({ "title": "P", "slug": "p", "body": "Body" }),
        )
        .await;
    assert!(created.status.is_success(), "p is created: {created:?}");
    let trashed = site
        .call(
            &site.author,
            "DELETE",
            &format!("/spaces/{PUBLIC_SPACE}/general/posts/p"),
            serde_json::Value::Null,
        )
        .await;
    assert!(trashed.status.is_success(), "p is trashed: {trashed:?}");
    assert!(
        site.project
            .join(".trash")
            .join(PUBLIC_SPACE)
            .join("general/p.typ")
            .is_file(),
        "p is in the trash"
    );

    let reply = site
        .call(
            &site.admin,
            "POST",
            &format!("/trash/{PUBLIC_SPACE}./general/p"),
            serde_json::Value::Null,
        )
        .await;

    let aliased = posts_in_space(&site, &format!("{PUBLIC_SPACE}.")).await;
    assert!(
        reply.status.is_client_error() && aliased == 0,
        "restore under {PUBLIC_SPACE}.: {} {}, post rows under that space: {aliased}",
        reply.status,
        reply.body
    );
}

/// Commit `content/<PUBLIC_SPACE>/con/p.typ` to the project's repository
/// without writing it to disk, as a commit made on another system would
/// hold it. Returns the commit id.
fn commit_device_named_post(project: &std::path::Path) -> String {
    let repository = git2::Repository::open(project)
        .or_else(|_| git2::Repository::init(project))
        .expect("project repository");
    let mut oid = repository
        .blob(b"---\ntitle = \"p\"\ndate = \"2026-01-01\"\n---\n= p\n")
        .expect("post blob");
    let mut mode = 0o100_644;
    for name in ["p.typ", "con", PUBLIC_SPACE, "content"] {
        let mut builder = repository.treebuilder(None).expect("tree builder");
        builder.insert(name, oid, mode).expect("tree entry");
        oid = builder.write().expect("tree");
        mode = 0o040_000;
    }
    let tree = repository.find_tree(oid).expect("root tree");
    let signature =
        git2::Signature::now("path-input", "path-input@example.invalid").expect("signature");
    repository
        .commit(
            None,
            &signature,
            &signature,
            "A post in a category named con",
            &tree,
            &[],
        )
        .expect("commit")
        .to_string()
}

#[tokio::test]
async fn restoring_a_git_version_refuses_a_category_named_after_a_device() {
    let site = Site::open().await;
    // The rows a site whose category `con` was created on another system
    // holds.
    sakka_db::categories::insert(
        &site.state.pool,
        &sakka_db::categories::CategoryRow {
            space: PUBLIC_SPACE.into(),
            slug: "con".into(),
            name: "Con".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .expect("category row");
    let author: i64 = sqlx::query_scalar(sakka_db::sq("SELECT id FROM users WHERE username = $1"))
        .bind("pi-author")
        .fetch_one(&site.state.pool)
        .await
        .expect("author id");
    crate::api::posts::tests::create_post_in_db(&site.state.pool, PUBLIC_SPACE, "con", "p", author)
        .await;
    let version = commit_device_named_post(&site.project);

    let reply = site
        .call(
            &site.admin,
            "POST",
            "/git/restore",
            json!({
                "space": PUBLIC_SPACE,
                "category": "con",
                "slug": "p",
                "version_id": version,
            }),
        )
        .await;

    let entries = device_named_entries(&site.project.join("content"));
    assert!(
        reply.status == StatusCode::BAD_REQUEST && entries.is_empty(),
        "restore of {PUBLIC_SPACE}/con/p: {} {}, content entries named after a device: \
         {entries:?}",
        reply.status,
        reply.body
    );
}
