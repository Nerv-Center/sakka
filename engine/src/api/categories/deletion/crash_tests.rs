//! A child process runs a category delete and ends with no cleanup inside a
//! batch while an author keeps saving. Startup recovery and a new runner then
//! finish the delete with every post moved once and every answered save kept.

use super::drive;
use super::runner_tests::{content_dir, files, job, json_request};
use super::step::{self, BatchLimits, TestExit};
use crate::api::rbac_http_test::{
    create_test_user, make_state_on, seed_post_with_file, seed_space,
};
use crate::serve::AppState;
use axum::{body::to_bytes, http::StatusCode};
use sakka_content::content::source_envelope::SourceEnvelope;
use sakka_db::post_documents::{self, CreateDocumentRequest, PostDocumentState};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, BufReader};
use tower::ServiceExt;

const SAKKA_TEST_CRASH_DIR: &str = "SAKKA_TEST_CRASH_DIR";
const SAKKA_TEST_CRASH_TOKEN: &str = "SAKKA_TEST_CRASH_TOKEN";
const SAKKA_TEST_CRASH_POSTS: &str = "SAKKA_TEST_CRASH_POSTS";
const SAKKA_TEST_CRASH_PER_BATCH: &str = "SAKKA_TEST_CRASH_PER_BATCH";
const SAKKA_TEST_CRASH_TIME_MS: &str = "SAKKA_TEST_CRASH_TIME_MS";
const SAKKA_TEST_CRASH_EXIT_AT: &str = "SAKKA_TEST_CRASH_EXIT_AT";
const SAKKA_TEST_CRASH_WHEN: &str = "SAKKA_TEST_CRASH_WHEN";
/// The runners' pause between batches in milliseconds, 500 when unset. The
/// child inherits it, so both runners of a test use the same pause.
const SAKKA_TEST_CRASH_PAUSE_MS: &str = "SAKKA_TEST_CRASH_PAUSE_MS";

fn pause() -> Duration {
    Duration::from_millis(
        std::env::var(SAKKA_TEST_CRASH_PAUSE_MS)
            .map(|value| value.parse().unwrap())
            .unwrap_or(500),
    )
}

struct Save {
    post: String,
    status: StatusCode,
    millis: u128,
    title: String,
}

async fn json_body(response: axum::response::Response) -> Value {
    serde_json::from_slice(
        &to_bytes(response.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap()
}

async fn get_post(router: &axum::Router, token: &str, post: &str) -> Value {
    let response = router
        .clone()
        .oneshot(json_request(
            "GET",
            &format!("/post-documents/{post}"),
            token,
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    json_body(response).await
}

async fn save_loop(
    state: Arc<AppState>,
    token: String,
    posts: Vec<String>,
    every: Duration,
    saves: Arc<Mutex<Vec<Save>>>,
    stop: Arc<AtomicBool>,
) {
    let router = crate::api::router(state);
    let mut current = Vec::with_capacity(posts.len());
    let mut counts = Vec::with_capacity(posts.len());
    {
        let saved = saves.lock().unwrap();
        for post in &posts {
            counts.push(saved.iter().filter(|save| save.post == *post).count());
        }
    }
    for post in &posts {
        current.push(get_post(&router, &token, post).await);
    }
    loop {
        for index in 0..posts.len() {
            tokio::time::sleep(every).await;
            if stop.load(Ordering::SeqCst) {
                return;
            }
            let post = &posts[index];
            let slug = current[index]["location"]["slug"]
                .as_str()
                .unwrap()
                .to_owned();
            let title = format!("{slug} {}", counts[index]);
            let mut document = current[index]["document"].clone();
            document["metadata"]["title"] = Value::String(title.clone());
            let expected_revision = current[index]["draftRevision"].clone();
            let started = Instant::now();
            let response = router
                .clone()
                .oneshot(json_request(
                    "PUT",
                    &format!("/post-documents/{post}"),
                    &token,
                    json!({
                        "requestId": uuid::Uuid::new_v4().to_string(),
                        "expectedRevision": expected_revision,
                        "document": document,
                    }),
                ))
                .await
                .unwrap();
            let status = response.status();
            let body = to_bytes(response.into_body(), 16 * 1024 * 1024)
                .await
                .unwrap();
            let millis = started.elapsed().as_millis();
            saves.lock().unwrap().push(Save {
                post: post.clone(),
                status,
                millis,
                title,
            });
            if status == StatusCode::OK {
                current[index] = serde_json::from_slice(&body).unwrap();
            } else {
                current[index] = get_post(&router, &token, post).await;
            }
            counts[index] += 1;
        }
    }
}

/// Waits until `saves` holds one of every post from index `from` on. The tests
/// expect these saves, and under load the first ones can take longer than the
/// batches of a delete.
async fn wait_for_a_save_of_each(
    saves: &Mutex<Vec<Save>>,
    from: usize,
    posts: &[String],
    writer: &tokio::task::JoinHandle<()>,
) {
    while !posts.iter().all(|post| {
        saves.lock().unwrap()[from..]
            .iter()
            .any(|save| save.post == *post)
    }) {
        assert!(!writer.is_finished(), "the author stopped saving");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn print_saves(saves: Arc<Mutex<Vec<Save>>>) {
    let mut printed = 0;
    loop {
        let new_saves = {
            let saved = saves.lock().unwrap();
            saved[printed..]
                .iter()
                .map(|save| {
                    (
                        save.post.clone(),
                        save.status.as_u16(),
                        save.millis,
                        save.title.clone(),
                    )
                })
                .collect::<Vec<_>>()
        };
        for (post, status, millis, title) in new_saves {
            println!("save {post} {status} {millis} {title}");
            std::io::stdout().flush().unwrap();
            printed += 1;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn last_acknowledged(saves: &[Save], post: &str) -> Option<String> {
    saves
        .iter()
        .rev()
        .find(|save| save.post == post && save.status == StatusCode::OK)
        .map(|save| save.title.clone())
}

/// The titles `post` may hold after the child ended: its last answered save,
/// or the save after it, which the database can have stored before its answer
/// reached the child's output.
fn kept_titles(saves: &[Save], post: &str) -> [String; 2] {
    let last = last_acknowledged(saves, post).unwrap();
    let (slug, count) = last.rsplit_once(' ').unwrap();
    let next = format!("{slug} {}", count.parse::<usize>().unwrap() + 1);
    [last, next]
}

fn typ_bytes(project: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut bytes = BTreeMap::new();
    for category in ["articles", "general"] {
        let directory = project.join("content").join("news").join(category);
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("typ") {
                continue;
            }
            let slug = path.file_stem().unwrap().to_string_lossy().into_owned();
            assert!(
                bytes
                    .insert(slug.clone(), std::fs::read(path).unwrap())
                    .is_none()
            );
        }
    }
    bytes
}

fn slugs(path: &Path) -> BTreeSet<String> {
    files(path)
        .into_iter()
        .filter_map(|file| file.strip_suffix(".typ").map(str::to_owned))
        .collect()
}

fn large_slugs(path: &Path) -> BTreeSet<String> {
    slugs(path)
        .into_iter()
        .filter(|slug| slug.starts_with("large-"))
        .collect()
}

async fn create_document(
    state: &AppState,
    owner: i64,
    category: &str,
    slug: &str,
) -> PostDocumentState {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    post_documents::create_document(
        &state.pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: post_documents::SaveMode::default(),
            space: "news".into(),
            category: category.into(),
            slug: Some(slug.into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: SourceEnvelope::parse(format!(
                "---\ntitle = {slug:?}\ndate = '2026-11-13'\n---\nBody"
            ))
            .unwrap()
            .draft(),
        },
    )
    .await
    .unwrap()
}

fn location_category(document: &Value) -> &str {
    document["location"]["category"].as_str().unwrap()
}

#[tokio::test]
async fn crash_child() {
    let Some(project) = std::env::var_os(SAKKA_TEST_CRASH_DIR).map(PathBuf::from) else {
        return;
    };
    let token = std::env::var(SAKKA_TEST_CRASH_TOKEN).unwrap();
    let posts = std::env::var(SAKKA_TEST_CRASH_POSTS)
        .unwrap()
        .split(',')
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let per_batch = std::env::var(SAKKA_TEST_CRASH_PER_BATCH)
        .unwrap()
        .parse()
        .unwrap();
    let time = Duration::from_millis(
        std::env::var(SAKKA_TEST_CRASH_TIME_MS)
            .unwrap()
            .parse()
            .unwrap(),
    );
    let exit_at = std::env::var(SAKKA_TEST_CRASH_EXIT_AT)
        .unwrap()
        .parse()
        .unwrap();
    let when = match std::env::var(SAKKA_TEST_CRASH_WHEN).unwrap().as_str() {
        "after-moves" => TestExit::AfterMoves,
        "after-commit" => TestExit::AfterCommit,
        value => panic!("unexpected crash moment {value}"),
    };
    let pool = crate::mutation_store::test_support::child_pool(&project).await;
    let state = make_state_on(
        &project,
        pool,
        sakka_db::test_support::firewall_pool().await,
    );
    step::set_test_limits(
        &state.project_dir,
        BatchLimits {
            posts: per_batch,
            time,
            ..BatchLimits::DEFAULT
        },
    );
    step::set_test_exit(&state.project_dir, exit_at, when);
    let saves = Arc::new(Mutex::new(Vec::new()));
    let writer = tokio::spawn(save_loop(
        state.clone(),
        token,
        posts.clone(),
        Duration::from_millis(200),
        saves.clone(),
        Arc::new(AtomicBool::new(false)),
    ));
    let printer = tokio::spawn(print_saves(saves.clone()));
    wait_for_a_save_of_each(&saves, 0, &posts, &writer).await;
    let runner = tokio::spawn(drive(state.clone(), pause(), Duration::from_secs(2)));
    loop {
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!writer.is_finished(), "the author stopped saving");
        if job(&state, "articles").await.state != "running" {
            writer.abort();
            printer.abort();
            runner.abort();
            return;
        }
    }
}

async fn delete_through_a_crash(n: usize, per_batch: usize, time: Duration, when: TestExit) {
    let started = Instant::now();
    let tmp = TempDir::new().unwrap();
    let pool = sakka_db::test_support::concurrent_pool(tmp.path()).await;
    let state = make_state_on(
        tmp.path(),
        pool,
        sakka_db::test_support::firewall_pool().await,
    );
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    sqlx::query(
        "INSERT INTO categories(space,slug,name) VALUES
         ('news','articles','Articles'), ('news','desk','Desk')",
    )
    .execute(&state.pool)
    .await
    .unwrap();
    let (owner, token) = create_test_user(&state.pool, "owner", sakka_db::users::Role::Admin).await;
    sakka_db::permissions::set(&state.pool, owner, "news", "author")
        .await
        .unwrap();
    for index in 0..n {
        seed_post_with_file(
            &state.pool,
            &state.project_dir,
            "news",
            "articles",
            &format!("large-{index:05}"),
            owner,
            false,
            "public",
        )
        .await;
    }
    step::set_test_limits(
        &state.project_dir,
        BatchLimits {
            posts: per_batch,
            time,
            ..BatchLimits::DEFAULT
        },
    );
    let inside_published = create_document(&state, owner, "articles", "inside-published").await;
    super::super::record_tests::publish_record(&state, owner, &inside_published).await;
    let inside_draft = create_document(&state, owner, "articles", "inside-draft").await;
    let outside_draft = create_document(&state, owner, "desk", "draft").await;
    let post_ids = vec![
        inside_published.post_id.clone(),
        inside_draft.post_id.clone(),
        outside_draft.post_id.clone(),
    ];
    let before = typ_bytes(tmp.path());
    assert_eq!(before.len(), n + 1);

    let response = crate::api::router(state.clone())
        .oneshot(json_request(
            "DELETE",
            "/spaces/news/categories/articles",
            &token,
            json!({}),
        ))
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    assert_eq!(
        status,
        StatusCode::ACCEPTED,
        "{}",
        String::from_utf8_lossy(&body)
    );

    let mut child = crate::mutation_store::test_support::child_test_command(
        "api::categories::deletion::crash_tests::crash_child",
        &state.pool,
    )
    .await;
    child
        .env(SAKKA_TEST_CRASH_DIR, &state.project_dir)
        .env(SAKKA_TEST_CRASH_TOKEN, &token)
        .env(SAKKA_TEST_CRASH_POSTS, post_ids.join(","))
        .env(SAKKA_TEST_CRASH_PER_BATCH, per_batch.to_string())
        .env(SAKKA_TEST_CRASH_TIME_MS, time.as_millis().to_string())
        .env(SAKKA_TEST_CRASH_EXIT_AT, (n / 2).to_string())
        .env(
            SAKKA_TEST_CRASH_WHEN,
            match when {
                TestExit::AfterMoves => "after-moves",
                TestExit::AfterCommit => "after-commit",
            },
        );
    let mut child = child.spawn().unwrap();
    let mut output = Vec::new();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let status = tokio::time::timeout(Duration::from_secs(30 * 60), async {
        while let Some(line) = lines.next_line().await.unwrap() {
            output.push(line);
        }
        child.wait().await.unwrap()
    })
    .await
    .unwrap();
    let crash_elapsed = started.elapsed();
    let expected = match when {
        TestExit::AfterMoves => Some(91),
        TestExit::AfterCommit => Some(92),
    };
    assert_eq!(
        status.code(),
        expected,
        "the child ended with code {:?} without ending inside a batch",
        status.code()
    );
    assert_eq!(
        crate::mutation_store::test_support::pending_journals(tmp.path()),
        1
    );

    let parsed = output
        .iter()
        .filter_map(|line| {
            let mut fields = line.splitn(5, ' ');
            if fields.next()? != "save" {
                return None;
            }
            Some(Save {
                post: fields.next()?.to_owned(),
                status: StatusCode::from_u16(fields.next()?.parse().ok()?).ok()?,
                millis: fields.next()?.parse().ok()?,
                title: fields.next()?.to_owned(),
            })
        })
        .collect::<Vec<_>>();
    assert!(!parsed.is_empty());
    for post in &post_ids {
        assert!(parsed.iter().any(|save| save.post == *post));
    }
    assert!(parsed.iter().all(|save| save.status == StatusCode::OK));

    let mut at_exit = None;
    let general_path = content_dir(&state, "news", "general");
    let articles_path = content_dir(&state, "news", "articles");
    let large = (0..n)
        .map(|index| format!("large-{index:05}"))
        .collect::<BTreeSet<_>>();
    let general_large = large_slugs(&general_path);
    let articles_large = large_slugs(&articles_path);
    if when == TestExit::AfterMoves {
        assert!(!general_large.is_empty());
        let mut saw_uncommitted_row = false;
        for slug in &general_large {
            let category: String =
                sqlx::query_scalar("SELECT category FROM posts WHERE space='news' AND slug=$1")
                    .bind(slug)
                    .fetch_one(&state.pool)
                    .await
                    .unwrap();
            if category == "articles" {
                saw_uncommitted_row = true;
                break;
            }
        }
        assert!(saw_uncommitted_row);
    } else {
        for slug in &large {
            let category: String =
                sqlx::query_scalar("SELECT category FROM posts WHERE space='news' AND slug=$1")
                    .bind(slug)
                    .fetch_one(&state.pool)
                    .await
                    .unwrap();
            assert_eq!(general_large.contains(slug), category == "general");
            assert_eq!(articles_large.contains(slug), category == "articles");
        }
        at_exit = Some(general_large.clone());
    }

    let gate = crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool)
        .await
        .unwrap();
    drop(gate);
    assert_eq!(
        crate::mutation_store::test_support::pending_journals(tmp.path()),
        0
    );
    let general_large = large_slugs(&general_path);
    let articles_large = large_slugs(&articles_path);
    assert_eq!(
        general_large
            .union(&articles_large)
            .cloned()
            .collect::<BTreeSet<_>>(),
        large
    );
    assert!(general_large.is_disjoint(&articles_large));
    let recovered_job = job(&state, "articles").await;
    let mut general_count = general_large.len();
    for post in [&post_ids[0], &post_ids[1]] {
        let document = get_post(&crate::api::router(state.clone()), &token, post).await;
        if location_category(&document) == "general" {
            general_count += 1;
        }
    }
    assert_eq!(general_count, recovered_job.moved_to_general as usize);
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT category, slug FROM posts WHERE space='news' AND slug LIKE 'large-%'",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), n);
    for (category, slug) in rows {
        assert_eq!(category == "general", general_large.contains(&slug));
        assert_eq!(category == "articles", articles_large.contains(&slug));
    }
    assert_eq!(typ_bytes(tmp.path()), before);
    if let Some(at_exit) = at_exit {
        assert_eq!(general_large, at_exit);
    }
    for post in &post_ids {
        let document = get_post(&crate::api::router(state.clone()), &token, post).await;
        let title = document["document"]["metadata"]["title"].as_str().unwrap();
        assert!(
            kept_titles(&parsed, post).iter().any(|kept| kept == title),
            "{post} holds {title}, not its last answered save"
        );
        if post == &post_ids[0] {
            assert!(
                content_dir(&state, "news", location_category(&document))
                    .join("inside-published.typ")
                    .is_file()
            );
        }
    }

    let resumed = make_state_on(
        tmp.path(),
        state.pool.clone(),
        sakka_db::test_support::firewall_pool().await,
    );
    let saves = Arc::new(Mutex::new(parsed));
    let before_saves = saves.lock().unwrap().len();
    let stop = Arc::new(AtomicBool::new(false));
    let writer = tokio::spawn(save_loop(
        resumed.clone(),
        token.clone(),
        post_ids.clone(),
        Duration::from_millis(200),
        saves.clone(),
        stop.clone(),
    ));
    wait_for_a_save_of_each(&saves, before_saves, &post_ids, &writer).await;
    let runner = tokio::spawn(drive(resumed.clone(), pause(), Duration::from_secs(2)));
    let deadline = Instant::now() + Duration::from_secs(30 * 60);
    loop {
        let current = job(&resumed, "articles").await;
        if current.state == "finished" {
            break;
        }
        assert!(Instant::now() < deadline, "category delete did not finish");
        assert!(!writer.is_finished(), "the author stopped saving");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    // The loop ends between saves, so every stored title has its answer.
    stop.store(true, Ordering::SeqCst);
    writer.await.unwrap();
    runner.abort();
    let finished = job(&resumed, "articles").await;
    assert_eq!(finished.state, "finished");
    assert_eq!(finished.moved_to_general, n as i64 + 2);
    assert_eq!(finished.moved_to_target, 0);
    let general = slugs(&content_dir(&resumed, "news", "general"));
    assert_eq!(
        general,
        large
            .iter()
            .cloned()
            .chain(std::iter::once("inside-published".to_owned()))
            .collect()
    );
    assert_eq!(typ_bytes(tmp.path()), before);
    assert!(!content_dir(&resumed, "news", "articles").exists());
    assert!(
        !sakka_db::categories::exists(&resumed.pool, "news", "articles")
            .await
            .unwrap()
    );
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT category, slug FROM posts WHERE space='news' AND slug LIKE 'large-%'",
    )
    .fetch_all(&resumed.pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), n);
    assert!(rows.iter().all(|(category, _)| category == "general"));
    let (titles, total_saves, longest_before, longest_after) = {
        let saves = saves.lock().unwrap();
        assert!(saves.iter().all(|save| save.status == StatusCode::OK));
        for post in &post_ids {
            assert!(
                saves[before_saves..].iter().any(|save| save.post == *post),
                "{post} was not saved after the crash"
            );
        }
        let titles = post_ids
            .iter()
            .map(|post| last_acknowledged(&saves, post).unwrap())
            .collect::<Vec<_>>();
        (
            titles,
            saves.len(),
            longest_save(&saves[..before_saves]),
            longest_save(&saves[before_saves..]),
        )
    };
    for (post, title) in post_ids.iter().zip(&titles) {
        let document = get_post(&crate::api::router(resumed.clone()), &token, post).await;
        assert_eq!(document["document"]["metadata"]["title"], *title);
    }
    assert_eq!(
        location_category(
            &get_post(&crate::api::router(resumed.clone()), &token, &post_ids[0]).await
        ),
        "general"
    );
    assert_eq!(
        location_category(
            &get_post(&crate::api::router(resumed.clone()), &token, &post_ids[1]).await
        ),
        "general"
    );
    assert_eq!(
        location_category(&get_post(&crate::api::router(resumed), &token, &post_ids[2]).await),
        "desk"
    );
    assert_eq!(
        crate::mutation_store::test_support::pending_journals(tmp.path()),
        0
    );
    eprintln!(
        "n={n} pause_ms={} total={:?} crash={:?} saves={} longest_before_ms={} longest_after_ms={}",
        pause().as_millis(),
        started.elapsed(),
        crash_elapsed,
        total_saves,
        longest_before,
        longest_after
    );
}

fn longest_save(saves: &[Save]) -> u128 {
    saves.iter().map(|save| save.millis).max().unwrap_or(0)
}

#[tokio::test]
async fn a_crash_after_a_batch_moves_its_files_loses_no_post() {
    delete_through_a_crash(300, 25, Duration::from_secs(3600), TestExit::AfterMoves).await;
}

#[tokio::test]
async fn a_crash_after_a_batch_commits_keeps_its_moves_once() {
    delete_through_a_crash(300, 25, Duration::from_secs(3600), TestExit::AfterCommit).await;
}

#[tokio::test]
#[ignore = "deletes 10,000 or 12,000 posts in a child process; run with --ignored"]
async fn deleting_10_000_posts_survives_a_crash_and_a_second_writer() {
    delete_through_a_crash(10_000, 500, BatchLimits::DEFAULT.time, TestExit::AfterMoves).await;
}

#[tokio::test]
#[ignore = "deletes 10,000 or 12,000 posts in a child process; run with --ignored"]
async fn deleting_12_000_posts_survives_a_crash_and_a_second_writer() {
    delete_through_a_crash(12_000, 500, BatchLimits::DEFAULT.time, TestExit::AfterMoves).await;
}
