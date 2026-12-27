//! A post that keeps its time is shown by the first build after that time, so
//! the scheduler has to request one.

use super::*;

/// A wiki page an account wrote, with its publish time.
async fn page(pool: &db::Pool, project: &Path, publish_at: &str) {
    let author = db::users::create(pool, "owner", "fake", db::users::Role::User)
        .await
        .unwrap();
    sqlx::query("INSERT INTO spaces(slug,name,space_type) VALUES('docs','Docs','wiki')")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(db::sq(
        "INSERT INTO posts(space,category,slug,title,date,file_mtime,author_id,publish_at) \
         VALUES('docs','general','page','Page','2026-10-27',0,$1,$2)",
    ))
    .bind(author)
    .bind(publish_at)
    .execute(pool)
    .await
    .unwrap();
    let dir = project.join("content/docs/general");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("page.typ"),
        format!("---\ntitle = \"Page\"\ndate = \"2026-10-27\"\npublish_at = \"{publish_at}\"\n---\nBody\n"),
    )
    .unwrap();
}

struct Site {
    dir: tempfile::TempDir,
    pool: db::Pool,
    queue: Arc<BuildQueue>,
}

impl Site {
    async fn with_page(publish_at: &str) -> Self {
        let pool = db::test_support::pool().await;
        let dir = tempfile::tempdir().unwrap();
        page(&pool, dir.path(), publish_at).await;
        let output = dir.path().join("output");
        let queue = BuildQueue::new(dir.path().to_owned(), output, pool.clone());
        Self { dir, pool, queue }
    }

    /// This project has nothing to build, so a build starts and then fails.
    async fn tick(&self, now: &str) {
        let now = now.parse().unwrap();
        let renames = MediaRenames::default();
        let _ = run_tick(self.dir.path(), &self.pool, &self.queue, &renames, now).await;
        self.queue.idle().await;
    }
}

#[tokio::test]
async fn a_page_whose_time_comes_requests_a_build() {
    let site = Site::with_page("2099-01-01T00:00:00Z").await;
    let _ = site.queue.build().await;
    assert!(site.queue.last_started().is_some());
    site.tick("2098-12-31T23:59:00Z").await;
    assert_eq!(site.queue.requested(), 1, "its time has not come");
    site.tick("2099-01-01T00:00:30Z").await;
    assert_eq!(site.queue.requested(), 2);
    db::test_support::cleanup(site.pool).await;
}

/// The build that ran after the page's time shows it, so ticks request no more.
#[tokio::test]
async fn a_page_that_a_build_could_show_requests_none() {
    let site = Site::with_page("2020-01-01T00:00:00Z").await;
    site.tick("2026-01-01T00:00:00Z").await;
    assert_eq!(site.queue.requested(), 1, "no build has shown it yet");
    site.tick("2026-01-01T00:01:00Z").await;
    assert_eq!(site.queue.requested(), 1);
    db::test_support::cleanup(site.pool).await;
}

/// Without the file watcher the index keeps the old time until the next start.
#[tokio::test]
async fn a_time_changed_in_the_file_requests_a_build() {
    let site = Site::with_page("2020-01-01T00:00:00Z").await;
    sqlx::query("UPDATE posts SET publish_at=NULL")
        .execute(&site.pool)
        .await
        .unwrap();
    site.tick("2026-01-01T00:00:00Z").await;
    assert_eq!(site.queue.requested(), 1);
    site.tick("2026-01-01T00:01:00Z").await;
    assert_eq!(site.queue.requested(), 1);
    db::test_support::cleanup(site.pool).await;
}

/// The other post's file cannot be replaced, so every tick fails there.
#[tokio::test]
async fn a_page_gets_its_build_although_another_due_post_fails() {
    let site = Site::with_page("2020-01-01T00:00:00Z").await;
    let post = site.dir.path().join("content/docs/general/unowned.typ");
    std::fs::write(
        &post,
        "---\ntitle='Unowned'\ndate='2026-01-01'\npublish_at='2020-01-01T00:00:00Z'\n---\nBody",
    )
    .unwrap();
    crate::mutation_store::test_support::fail_file_commits(&site.pool).await;
    site.tick("2026-01-01T00:00:00Z").await;
    assert_eq!(site.queue.requested(), 1);
    assert!(
        std::fs::read_to_string(&post)
            .unwrap()
            .contains("publish_at")
    );
    db::test_support::cleanup(site.pool).await;
}

/// A build that could not start showed nothing, so the next tick asks again.
#[tokio::test]
async fn a_build_that_could_not_start_does_not_count_as_shown() {
    let site = Site::with_page("2020-01-01T00:00:00Z").await;
    let output = site.dir.path().join("output");
    std::fs::write(&output, "a file where the folder belongs").unwrap();
    site.tick("2026-01-01T00:00:00Z").await;
    assert_eq!(site.queue.last_started(), None);
    site.tick("2026-01-01T00:01:00Z").await;
    assert_eq!(site.queue.requested(), 2);
    std::fs::remove_file(&output).unwrap();
    site.tick("2026-01-01T00:02:00Z").await;
    assert!(site.queue.last_started().is_some());
    site.tick("2026-01-01T00:03:00Z").await;
    assert_eq!(site.queue.requested(), 3);
    db::test_support::cleanup(site.pool).await;
}
