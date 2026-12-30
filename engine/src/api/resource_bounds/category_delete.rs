//! `DELETE /spaces/{space}/categories/{slug}` over a category of large post
//! sources, and over one of many posts: the server's memory and its async
//! thread while the posts move to `general`. Filesystem sync, which runs at
//! startup and on file changes rather than from a route, is measured over the
//! same large sources.

use super::support::{
    Instance, MEMORY_BUDGET, MIB, PUBLIC_SPACE, alone, json_request, peak_growth, probe_while, send,
};
use crate::api::rbac_http_test::seed_post_with_file;
use axum::http::StatusCode;
use std::time::{Duration, Instant};

/// Large posts: few, each at the post body limit.
const POSTS: usize = 40;
const SOURCE_BYTES: usize = 4 * 1024 * 1024;
/// Many posts, each as `seed_post_with_file` writes it.
const MANY_POSTS: usize = 5_000;
pub(super) const CATEGORY: &str = "large";

/// An instance whose [`PUBLIC_SPACE`] holds [`CATEGORY`] with [`POSTS`] posts
/// by the author, each source padded to [`SOURCE_BYTES`] with a comment.
async fn seeded() -> Instance {
    seeded_with(POSTS, SOURCE_BYTES).await
}

/// An instance whose [`PUBLIC_SPACE`] holds [`CATEGORY`] with `posts` posts
/// by the author, each source padded to at least `source_bytes`.
pub(super) async fn seeded_with(posts: usize, source_bytes: usize) -> Instance {
    let instance = Instance::build().await;
    let created = send(
        &instance.app,
        json_request(
            &instance.space_admin,
            "POST",
            &format!("/spaces/{PUBLIC_SPACE}/categories"),
            &serde_json::json!({ "name": CATEGORY }),
        ),
    )
    .await;
    assert_eq!(
        created.status,
        StatusCode::OK,
        "create category: {}",
        created.start
    );
    for index in 0..posts {
        let slug = format!("large-{index:04}");
        seed_post_with_file(
            &instance.state.pool,
            &instance.state.project_dir,
            PUBLIC_SPACE,
            CATEGORY,
            &slug,
            instance.author_id,
            false,
            "public",
        )
        .await;
        if source_bytes == 0 {
            continue;
        }
        let path = instance
            .state
            .project_dir
            .join("content")
            .join(PUBLIC_SPACE)
            .join(CATEGORY)
            .join(format!("{slug}.typ"));
        let mut source = std::fs::read_to_string(&path).expect("post source");
        let line = "// padding to make the source large\n";
        while source.len() < source_bytes {
            source.push_str(line);
        }
        std::fs::write(&path, source).expect("post source");
    }
    instance
}

pub(super) fn delete(instance: &Instance) -> axum::http::Request<axum::body::Body> {
    json_request(
        &instance.author,
        "DELETE",
        &format!("/spaces/{PUBLIC_SPACE}/categories/{CATEGORY}"),
        &serde_json::json!({}),
    )
}

/// A bound that only catches a delete that never commits. How long a delete
/// takes is judged from a release build.
const COMMIT_LIMIT: Duration = Duration::from_secs(300);

/// The test router has no background worker. After a 504 the first batch
/// may not have committed yet, so a single check for runnable jobs can miss it.
/// Keep the server worker running until the category disappears.
pub(super) async fn finish_delete(instance: &Instance, since: Instant) -> Duration {
    tokio::select! {
        waited = committed(instance, since) => waited,
        () = crate::api::categories::drive(
            instance.state.clone(), Duration::ZERO, Duration::from_millis(50),
        ) => unreachable!("the category deletion worker runs until dropped"),
    }
}

/// Wait until the delete of [`CATEGORY`] has committed; how long after
/// `since` it did.
pub(super) async fn committed(instance: &Instance, since: Instant) -> Duration {
    loop {
        match sakka_db::categories::exists(&instance.state.pool, PUBLIC_SPACE, CATEGORY).await {
            Ok(false) => return since.elapsed(),
            Ok(true) => tokio::time::sleep(Duration::from_millis(50)).await,
            // A delete past the route timeout holds its connection until it
            // commits, and the SQLite test database has only one.
            Err(sqlx::Error::PoolTimedOut) => {}
            Err(error) => panic!("category lookup: {error}"),
        }
        assert!(since.elapsed() < COMMIT_LIMIT, "the delete did not commit");
    }
}

/// How many of the author's seeded posts `category` of [`PUBLIC_SPACE`]
/// holds: rows in the database, and source files on disk.
pub(super) async fn posts_in(instance: &Instance, category: &str) -> (i64, usize) {
    let (rows,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM posts WHERE space = $1 AND category = $2 AND author_id = $3",
    )
    .bind(PUBLIC_SPACE)
    .bind(category)
    .bind(instance.author_id)
    .fetch_one(&instance.state.pool)
    .await
    .expect("post count");
    let directory = instance
        .state
        .project_dir
        .join("content")
        .join(PUBLIC_SPACE)
        .join(category);
    let files = std::fs::read_dir(directory).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .filter(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                name.starts_with("large-") && name.ends_with(".typ")
            })
            .count()
    });
    (rows, files)
}

#[tokio::test]
async fn deleting_a_category_of_large_posts_leaves_server_memory_flat() {
    if !alone(
        module_path!(),
        "deleting_a_category_of_large_posts_leaves_server_memory_flat",
    ) {
        return;
    }
    let instance = seeded().await;
    let (growth, answer) = peak_growth(async {
        let answer = send(&instance.app, delete(&instance)).await;
        crate::api::categories::run_deletions_to_end(&instance.state).await;
        answer
    })
    .await;
    eprintln!(
        "{POSTS} posts of {} MiB: status {}, peak memory grew by {} MiB",
        SOURCE_BYTES as u64 / MIB,
        answer.status,
        growth / MIB
    );
    assert!(
        [StatusCode::OK, StatusCode::ACCEPTED].contains(&answer.status),
        "{}",
        answer.start
    );
    assert_eq!(posts_in(&instance, "general").await, (POSTS as i64, POSTS));
    assert!(
        growth < MEMORY_BUDGET,
        "peak memory grew by {} MiB",
        growth / MIB
    );
}

/// The probe runs during the request, which moves the first batch; the
/// runner moves the rest with the same code per post.
#[tokio::test]
async fn deleting_a_category_of_large_posts_leaves_the_server_answering() {
    let instance = seeded().await;
    let probed = probe_while(&instance.app, delete(&instance)).await;
    crate::api::categories::run_deletions_to_end(&instance.state).await;
    eprintln!(
        "{POSTS} posts of {} MiB: status {}, took {:?}, probe answered {:?} late",
        SOURCE_BYTES as u64 / MIB,
        probed.answer.status,
        probed.took,
        probed.probe_late
    );
    assert!(
        [StatusCode::OK, StatusCode::ACCEPTED].contains(&probed.answer.status),
        "{}",
        probed.answer.start
    );
    assert_eq!(posts_in(&instance, "general").await, (POSTS as i64, POSTS));
    assert!(
        !probed.stalled(),
        "the delete held the runtime thread {:?} of its {:?}",
        probed.thread_held,
        probed.took
    );
}

/// A debug build can pass the 30 s route timeout here, on PostgreSQL even
/// alone. A 504 does not stop the delete (`route_timeout.rs`), so the attack
/// waits for the commit; the delete's time is judged from a release build.
/// On a 504 the thread is measured until the answer: the delete's first 30 s,
/// which do the same work per post as the rest.
#[tokio::test]
async fn deleting_a_category_of_many_posts_leaves_the_server_answering() {
    let instance = seeded_with(MANY_POSTS, 0).await;
    let started = Instant::now();
    let probed = probe_while(&instance.app, delete(&instance)).await;
    let commit_time = finish_delete(&instance, started).await;
    eprintln!(
        "{MANY_POSTS} posts: status {}, took {:?}, committed after {commit_time:?}, \
         probe answered {:?} late",
        probed.answer.status, probed.took, probed.probe_late
    );
    assert!(
        [
            StatusCode::OK,
            StatusCode::ACCEPTED,
            StatusCode::GATEWAY_TIMEOUT,
        ]
        .contains(&probed.answer.status),
        "{}",
        probed.answer.start
    );
    assert_eq!(
        posts_in(&instance, "general").await,
        (MANY_POSTS as i64, MANY_POSTS)
    );
    assert_eq!(posts_in(&instance, CATEGORY).await, (0, 0));
    assert!(
        !probed.stalled(),
        "the delete held the runtime thread {:?} of its {:?}",
        probed.thread_held,
        probed.took
    );
}

/// Not a route: reported with the class, as the sync reads the same sources.
#[tokio::test]
async fn syncing_large_posts_from_disk_leaves_memory_flat() {
    if !alone(
        module_path!(),
        "syncing_large_posts_from_disk_leaves_memory_flat",
    ) {
        return;
    }
    let instance = seeded().await;
    let content = instance.state.project_dir.join("content");
    let (growth, synced) = peak_growth(sakka_db::posts::sync_from_dir(
        &instance.state.pool,
        &content,
    ))
    .await;
    synced.expect("sync");
    eprintln!(
        "sync of {POSTS} posts of {} MiB: peak memory grew by {} MiB",
        SOURCE_BYTES as u64 / MIB,
        growth / MIB
    );
    assert!(
        growth < MEMORY_BUDGET,
        "peak memory grew by {} MiB",
        growth / MIB
    );
}
