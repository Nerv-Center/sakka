//! Theme and font saves return their committed data while the next writer holds the project.

use super::*;
use crate::builder::BuildStatus;
use std::io::{Cursor, Write};
use std::path::Path;
use std::time::Duration;

const REGULAR: &[u8] = include_bytes!(
    "../../../../scaffold/themes/vanilla-base/static/fonts/PlayfairDisplay-Regular.woff2"
);
const BOLD: &[u8] = include_bytes!(
    "../../../../scaffold/themes/vanilla-base/static/fonts/PlayfairDisplay-Bold.woff2"
);
const CINZEL: &[u8] =
    include_bytes!("../../../../scaffold/themes/vanilla-base/static/fonts/Cinzel-Regular.woff2");

pub(super) fn enable_git(project: &Path) {
    let path = project.join("sakka.toml");
    let mut config = std::fs::read_to_string(&path).unwrap();
    config.push_str("\n[git]\nenabled = true\n");
    std::fs::write(path, config).unwrap();
}

fn seed_theme(project: &Path) {
    crate::commands::restore_default_theme(project).unwrap();
    let source = project.join("themes/owned");
    std::fs::write(
        source.join("theme.toml"),
        "name = \"Owned\"\ninherits = \"vanilla-base\"\n",
    )
    .unwrap();
    std::fs::write(source.join("z-last.html"), "last").unwrap();
    std::fs::write(source.join("a-first.html"), "first").unwrap();
}

fn multipart_request(
    uri: &str,
    session: &str,
    filename: &str,
    content_type: &str,
    bytes: &[u8],
) -> Request<Body> {
    let mut body = format!(
        "--theme-save\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\
         Content-Type: {content_type}\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\r\n--theme-save--\r\n");
    Request::post(uri)
        .header("cookie", format!("sakka_session={session}"))
        .header("content-type", "multipart/form-data; boundary=theme-save")
        .body(Body::from(body))
        .unwrap()
}

fn theme_archive(palette: bool) -> Vec<u8> {
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let manifest = if palette {
        "name = \"Imported\"\ninherits = \"vanilla-base\"\n"
    } else {
        "name = \"Imported\"\n"
    };
    for (path, data) in [
        ("theme.toml", manifest.as_bytes()),
        ("z-last.html", b"last"),
        ("a-first.html", b"first"),
        ("partials/ignored.html", b"partial"),
    ] {
        archive.start_file(path, options).unwrap();
        archive.write_all(data).unwrap();
    }
    if palette {
        archive.start_file("theme-settings.json", options).unwrap();
        archive
            .write_all(
                br##"{"version":1,"settings":[{"scope":"default","key":"tokens","config":{"color.accent":"#265a9f"}}]}"##,
            )
            .unwrap();
    }
    archive.finish().unwrap().into_inner()
}

fn create_request(session: &str) -> Request<Body> {
    post_request(
        "/themes",
        Some(session),
        json!({"name": "Copied", "from": "owned", "copy_settings": true}),
    )
}

fn import_request(session: &str, palette: bool) -> Request<Body> {
    multipart_request(
        "/themes/import",
        session,
        "imported.zip",
        "application/zip",
        &theme_archive(palette),
    )
}

fn upload_request(session: &str) -> Request<Body> {
    multipart_request(
        "/themes/owned/fonts",
        session,
        "PlayfairDisplay-Regular.woff2",
        "font/woff2",
        REGULAR,
    )
}

fn assert_theme_answer(state: &AppState, body: &Value, slug: &str) -> String {
    assert_eq!(body["slug"], slug);
    assert_eq!(body["templates"], json!(["a-first.html", "z-last.html"]));
    let id = body["build_id"].as_str().expect("expected a tracked build");
    assert!(state.build_queue.operation(id).is_some());
    id.to_owned()
}

async fn finish_build(state: &AppState, id: &str) {
    let status = timeout(HANG_LIMIT, async {
        loop {
            let status = state.build_queue.operation(id).unwrap().status;
            if matches!(status, BuildStatus::Succeeded | BuildStatus::Failed) {
                return status;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("tracked rebuild must finish after the next writer releases the project");
    assert_eq!(status, BuildStatus::Succeeded);
}

pub(super) async fn assert_root_commit(project: &Path, path: &str, message: &str) {
    timeout(HANG_LIMIT, async {
        loop {
            let history = sakka_git::file_history(project, path, 2).unwrap();
            if let Some(first) = history.first() {
                assert_eq!(first.message, message);
                assert_eq!(history.len(), 1);
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("saved path must reach root Git history after the next writer releases the project");
}

#[tokio::test]
async fn created_theme_answers_under_contention() {
    let (tmp, state, _, session) = operator().await;
    seed_theme(tmp.path());
    enable_git(tmp.path());
    sakka_db::theme_configs::set(
        &state.pool,
        "owned",
        "default",
        "tokens",
        &json!({"color.accent": "#0f766e"}),
    )
    .await
    .unwrap();

    let (next, body) = saved_with_next_writer(&state, create_request(&session)).await;
    let id = assert_theme_answer(&state, &body, "copied");
    assert_eq!(
        body["palette"]["accent"],
        json!({"r": 15, "g": 118, "b": 110, "a": 1.0})
    );
    drop(next);
    finish_build(&state, &id).await;

    // Flush the queue. An erroneous creation request either already committed
    // the copied theme or will add its message to this same batch.
    let checkpoint = "Check root commit queue";
    timeout(HANG_LIMIT, state.commit_queue.commit(checkpoint.into()))
        .await
        .unwrap();
    assert_root_commit(tmp.path(), "themes/copied/a-first.html", checkpoint).await;
}

async fn imported_theme(palette: bool) {
    let (tmp, state, _, session) = operator().await;
    seed_theme(tmp.path());
    enable_git(tmp.path());

    let (next, body) = saved_with_next_writer(&state, import_request(&session, palette)).await;
    let id = assert_theme_answer(&state, &body, "imported");
    if palette {
        assert_eq!(
            body["palette"]["accent"],
            json!({"r": 38, "g": 90, "b": 159, "a": 1.0})
        );
    } else {
        assert_eq!(body.get("palette"), Some(&Value::Null));
    }
    let path = "themes/imported/a-first.html";
    assert!(
        sakka_git::file_history(tmp.path(), path, 1)
            .unwrap()
            .is_empty()
    );
    drop(next);
    assert_root_commit(tmp.path(), path, "Import theme imported").await;
    finish_build(&state, &id).await;
}

#[tokio::test]
async fn imported_theme_answers_under_contention() {
    imported_theme(true).await;
}

#[tokio::test]
async fn theme_without_a_palette_answers_under_contention() {
    imported_theme(false).await;
}

#[tokio::test]
async fn uploaded_fonts_answer_under_contention() {
    let (tmp, state, _, session) = operator().await;
    enable_git(tmp.path());
    let fonts = tmp.path().join("themes/owned/static/fonts");
    std::fs::write(fonts.join("PlayfairDisplay-Bold.woff2"), BOLD).unwrap();
    std::fs::write(fonts.join("Cinzel-Regular.woff2"), CINZEL).unwrap();

    let (next, body) = saved_with_next_writer(&state, upload_request(&session)).await;
    assert_eq!(
        body,
        json!([
            {
                "family": "Cinzel",
                "files": [
                    {"filename": "Cinzel-Regular.woff2", "format": "woff2", "weight": "400",
                     "style": "normal", "size": CINZEL.len()}
                ]
            },
            {
                "family": "Playfair Display",
                "files": [
                    {"filename": "PlayfairDisplay-Bold.woff2", "format": "woff2", "weight": "700",
                     "style": "normal", "size": BOLD.len()},
                    {"filename": "PlayfairDisplay-Regular.woff2", "format": "woff2", "weight": "400",
                     "style": "normal", "size": REGULAR.len()}
                ]
            }
        ])
    );
    let path = "themes/owned/static/fonts/PlayfairDisplay-Regular.woff2";
    assert_eq!(std::fs::read(tmp.path().join(path)).unwrap(), REGULAR);
    assert!(
        sakka_git::file_history(tmp.path(), path, 1)
            .unwrap()
            .is_empty()
    );
    assert!(!state.build_queue.is_running());
    assert!(state.build_queue.last_started().is_none());
    drop(next);
    assert_root_commit(
        tmp.path(),
        path,
        "Add font PlayfairDisplay-Regular.woff2 to theme owned",
    )
    .await;
}

#[tokio::test]
async fn rejected_theme_commits_skip_build_and_git_followups() {
    let (tmp, state, _, session) = operator().await;
    seed_theme(tmp.path());
    enable_git(tmp.path());
    crate::mutation_store::test_support::fail_file_commits(&state.pool).await;

    for request in [
        create_request(&session),
        import_request(&session, true),
        upload_request(&session),
    ] {
        let response = timeout(
            HANG_LIMIT,
            crate::api::router(state.clone()).oneshot(request),
        )
        .await
        .expect("failed commit must answer")
        .unwrap();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!state.build_queue.is_running());
        assert!(state.build_queue.last_started().is_none());
    }

    for path in [
        "themes/copied",
        "themes/imported",
        "themes/owned/static/fonts/PlayfairDisplay-Regular.woff2",
    ] {
        assert!(!tmp.path().join(path).exists());
    }

    let checkpoint = "Check root commit queue";
    timeout(HANG_LIMIT, state.commit_queue.commit(checkpoint.into()))
        .await
        .unwrap();
    assert_root_commit(tmp.path(), "themes/owned/a-first.html", checkpoint).await;
}
