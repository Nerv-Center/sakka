//! A scheduled file post whose author may no longer publish is never on the
//! built site, whichever build runs first after its publish time.
use super::file_edits::{build, fixture, page};
use crate::builder::BuildQueue;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use sakka_content::content::graph::ContentGraph;
use std::path::Path;

/// Why an author may not publish.
#[derive(Clone, Copy, Debug)]
enum Cause {
    AccountDisabled,
    RoleRemoved,
}
const CAUSES: [Cause; 2] = [Cause::AccountDisabled, Cause::RoleRemoved];

/// A project with the due file posts `kept` and `refused`, each by its own
/// author. Both authors may publish.
struct Site {
    tmp: tempfile::TempDir,
    pool: sakka_db::Pool,
    leaver: i64,
}

impl Site {
    async fn new() -> Self {
        let (tmp, pool, stayer, _) = fixture().await;
        let leaver = sakka_db::users::create(&pool, "leaver", "x", sakka_db::users::Role::User)
            .await
            .unwrap();
        let site = Self { tmp, pool, leaver };
        site.give_access().await;
        let content = site.project().join("content");
        for slug in ["kept", "refused"] {
            std::fs::write(
                content.join(format!("news/articles/{slug}.typ")),
                format!(
                    "---\ntitle = \"Post {slug}\"\ndate = \"2026-10-27\"\n\
                     publish_at = \"2020-01-01T00:00:00Z\"\n---\nText {slug}\n"
                ),
            )
            .unwrap();
        }
        sakka_db::posts::sync_from_dir(&site.pool, &content)
            .await
            .unwrap();
        for (slug, author) in [("kept", stayer.user_id), ("refused", leaver)] {
            let set = sqlx::query(sakka_db::sq(
                "UPDATE posts SET author_id=$1 WHERE space='news' AND slug=$2",
            ))
            .bind(author)
            .bind(slug)
            .execute(&site.pool)
            .await
            .unwrap();
            assert_eq!(set.rows_affected(), 1, "{slug} is not indexed");
        }
        site
    }

    fn project(&self) -> &Path {
        self.tmp.path()
    }

    async fn set_disabled(&self, disabled: bool) {
        sqlx::query(sakka_db::sq("UPDATE users SET disabled=$1 WHERE id=$2"))
            .bind(disabled)
            .bind(self.leaver)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn give_access(&self) {
        self.set_disabled(false).await;
        sakka_db::permissions::set(&self.pool, self.leaver, "news", "author")
            .await
            .unwrap();
    }

    async fn refuse(&self, cause: Cause) {
        match cause {
            Cause::AccountDisabled => self.set_disabled(true).await,
            Cause::RoleRemoved => sakka_db::permissions::delete(&self.pool, self.leaver, "news")
                .await
                .unwrap(),
        }
    }

    async fn status(&self, slug: &str) -> StatusCode {
        page(self.project(), slug).await.0
    }

    async fn text(&self, url: &str) -> String {
        let response = crate::publication::serve(
            self.project().join("public"),
            Request::builder().uri(url).body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{url}");
        let bytes = to_bytes(response.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    async fn assert_only_kept_is_public(&self, when: &str) {
        assert_eq!(self.status("kept").await, StatusCode::OK, "{when}");
        assert_eq!(
            self.status("refused").await,
            StatusCode::NOT_FOUND,
            "{when}"
        );
        for url in [
            "/blogs/news/index.html",
            "/blogs/news/feed.xml",
            "/feed.xml",
            "/search-index.json",
            "/sitemap.xml",
        ] {
            let text = self.text(url).await;
            assert!(
                text.contains("blogs/news/articles/kept/"),
                "{when}: {url} leaves out the other post"
            );
            assert!(
                !text.contains("blogs/news/articles/refused/") && !text.contains("Post refused"),
                "{when}: {url} lists the refused post"
            );
        }
    }

    async fn tick(&self, queue: &std::sync::Arc<BuildQueue>) {
        let now = sakka_content::dates::now();
        crate::post_schedules::run_tick(self.project(), &self.pool, queue, now)
            .await
            .unwrap();
    }

    fn queue(&self) -> std::sync::Arc<BuildQueue> {
        BuildQueue::new(
            self.project().into(),
            self.project().join("public"),
            self.pool.clone(),
        )
    }
}

/// The server was down when the post became due, so a build runs before the
/// first tick. The tick then makes the post a draft, which giving the author
/// access again does not undo.
#[tokio::test]
async fn a_build_before_the_first_tick_leaves_out_a_refused_authors_due_post() {
    for cause in CAUSES {
        let site = Site::new().await;
        site.refuse(cause).await;
        build(site.project(), &site.pool).await;
        site.assert_only_kept_is_public(&format!("{cause:?}, before the tick"))
            .await;

        site.tick(&site.queue()).await;
        site.give_access().await;
        build(site.project(), &site.pool).await;
        site.assert_only_kept_is_public(&format!("{cause:?}, access given again"))
            .await;
        sakka_db::test_support::cleanup(site.pool).await;
    }
}

/// The post was on the site before its author lost access and before a tick
/// settled its schedule. The tick that blocks it takes it off the site, once.
#[tokio::test]
async fn a_tick_that_blocks_a_post_takes_it_off_the_site() {
    for cause in CAUSES {
        let site = Site::new().await;
        std::fs::remove_file(site.project().join("content/news/articles/kept.typ")).unwrap();
        build(site.project(), &site.pool).await;
        assert_eq!(site.status("refused").await, StatusCode::OK, "{cause:?}");

        site.refuse(cause).await;
        let queue = site.queue();
        site.tick(&queue).await;
        assert_eq!(queue.requested(), 1, "{cause:?}");
        assert_eq!(
            site.status("refused").await,
            StatusCode::NOT_FOUND,
            "{cause:?}"
        );
        site.tick(&queue).await;
        assert_eq!(queue.requested(), 1, "{cause:?}: a settled post");
        sakka_db::test_support::cleanup(site.pool).await;
    }
}

/// The inputs `sakka build` reads from a database.
#[tokio::test]
async fn a_command_line_build_leaves_out_a_refused_authors_due_post() {
    for cause in CAUSES {
        let site = Site::new().await;
        site.refuse(cause).await;
        let rows = crate::builder::cli_build::preloaded(&site.pool, site.project())
            .await
            .unwrap();
        let config = sakka_content::config::SiteConfig::load(site.project()).unwrap();
        let content = site.project().join("content");
        let graph = ContentGraph::load(&content, config, false, Some(&rows)).unwrap();
        let urls: Vec<String> = graph
            .all_content()
            .into_iter()
            .map(|(id, _, _)| graph.url_path(id, ""))
            .collect();
        assert_eq!(urls, ["/blogs/news/articles/kept/"], "{cause:?}");
        sakka_db::test_support::cleanup(site.pool).await;
    }
}
