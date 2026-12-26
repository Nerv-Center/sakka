//! The check of every minute repeats a build that failed before it rendered
//! anything, also when no publication waits for it. A build that fails later is
//! not repeated.

use super::file_edits::fixture;
use crate::builder::BuildQueue;
use crate::publication::Snapshot;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A project with a public site.
struct Site {
    tmp: tempfile::TempDir,
    pool: sakka_db::Pool,
    actor: sakka_db::test_support::TestWriter,
    queue: Arc<BuildQueue>,
    /// The file that names the active output, and its text.
    pointer: (PathBuf, String),
}

impl Site {
    async fn new() -> Self {
        let (tmp, pool, actor, first) = fixture().await;
        super::file_edits::publish(tmp.path(), &pool, &actor, &first).await;
        let output = tmp.path().join("public");
        let pointer = output.join(".sakka-public/current.json");
        let text = std::fs::read_to_string(&pointer).unwrap();
        let queue = BuildQueue::new(tmp.path().into(), output, pool.clone());
        let site = Self {
            tmp,
            pool,
            actor,
            queue,
            pointer: (pointer, text),
        };
        assert!(site.is_open().await);
        site
    }

    fn project(&self) -> &Path {
        self.tmp.path()
    }

    /// No build can open the output until `repair`.
    fn damage(&self) {
        std::fs::write(&self.pointer.0, "{").unwrap();
    }

    fn repair(&self) {
        std::fs::write(&self.pointer.0, &self.pointer.1).unwrap();
    }

    async fn tick(&self) -> anyhow::Result<()> {
        crate::post_schedules::run_tick(
            self.project(),
            &self.pool,
            &self.queue,
            &Default::default(),
            sakka_content::dates::now(),
        )
        .await
    }

    /// Whether visitors get pages.
    async fn is_open(&self) -> bool {
        sakka_db::build_revision::public_pages_ready(&self.pool)
            .await
            .unwrap()
    }

    /// Close the site as a space that becomes private does.
    async fn close(&self) {
        let mut tx = sakka_db::content_references::begin_write(&self.pool)
            .await
            .unwrap();
        sakka_db::build_revision::mark_privacy_change_in(&mut tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert!(!self.is_open().await);
    }

    async fn assert_no_further_build(&self, case: &str) {
        let before = self.queue.requested();
        self.tick().await.unwrap();
        assert_eq!(self.queue.requested(), before, "{case}");
    }

    async fn end(self) {
        self.queue.idle().await;
        sakka_db::test_support::cleanup(self.pool).await;
    }
}

#[tokio::test]
async fn a_closed_site_without_a_publication_opens_again() {
    let site = Site::new().await;
    site.damage();
    site.close().await;
    // The request that closed the site asked for this build.
    assert!(site.queue.build().await.is_err());
    assert!(site.tick().await.is_err(), "nothing tried again");
    assert!(!site.is_open().await);
    site.repair();
    site.tick().await.unwrap();
    assert!(site.is_open().await);
    site.assert_no_further_build("after the repair").await;
    site.end().await;
}

/// The output can be opened, but the database fails before anything is rendered.
#[tokio::test]
async fn a_build_that_fails_on_the_database_first_is_repeated() {
    let site = Site::new().await;
    site.close().await;
    sqlx::query("ALTER TABLE post_export_generations RENAME TO unavailable")
        .execute(&site.pool)
        .await
        .unwrap();
    assert!(site.queue.build().await.is_err());
    assert!(site.tick().await.is_err(), "nothing tried again");
    sqlx::query("ALTER TABLE unavailable RENAME TO post_export_generations")
        .execute(&site.pool)
        .await
        .unwrap();
    site.tick().await.unwrap();
    assert!(site.is_open().await);
    site.assert_no_further_build("after the repair").await;
    site.end().await;
}

#[tokio::test]
async fn a_due_file_post_is_built_after_the_output_was_damaged() {
    let site = Site::new().await;
    std::fs::write(
        site.project().join("content/news/articles/due.typ"),
        "---\ntitle = \"Due\"\ndate = \"2026-10-27\"\npublish_at = \"2020-01-01T00:00:00Z\"\n---\nText\n",
    )
    .unwrap();
    let content = site.project().join("content");
    sakka_db::posts::sync_from_dir(&site.pool, &content)
        .await
        .unwrap();
    sqlx::query(sakka_db::sq(
        "UPDATE posts SET author_id=$1 WHERE space='news' AND slug='due'",
    ))
    .bind(site.actor.user_id)
    .execute(&site.pool)
    .await
    .unwrap();
    site.damage();
    assert!(site.tick().await.is_err());
    // The post list does not wait for the build.
    let listed: Option<String> =
        sqlx::query_scalar("SELECT publish_at FROM posts WHERE space='news' AND slug='due'")
            .fetch_one(&site.pool)
            .await
            .unwrap();
    assert_eq!(listed, None);
    site.repair();
    site.tick().await.unwrap();
    let page = Snapshot::open(&site.project().join("public"))
        .unwrap()
        .path()
        .join("blogs/news/articles/due/index.html");
    assert!(page.exists());
    site.assert_no_further_build("after the repair").await;
    site.end().await;
}

/// It would fail again every minute, after rendering for as long as it takes.
#[tokio::test]
async fn a_build_that_fails_after_its_start_is_not_repeated() {
    for with_publication in [false, true] {
        let site = Site::new().await;
        std::fs::write(site.project().join("sakka.toml"), "title = ").unwrap();
        if with_publication {
            sakka_db::page_drafts::create(
                &site.pool,
                "about",
                &sakka_content::page_document::PageDraft {
                    title: "About".into(),
                    document: Default::default(),
                    in_nav: true,
                    nav_order: 0,
                },
                "blank-sections",
            )
            .await
            .unwrap();
            sakka_db::test_support::enqueue_page(&site.pool, "about", 0, "request")
                .await
                .unwrap()
                .unwrap();
        } else {
            site.close().await;
        }
        assert!(site.queue.build().await.is_err());
        site.queue.idle().await;
        site.assert_no_further_build(&format!("publication: {with_publication}"))
            .await;
        site.end().await;
    }
}
