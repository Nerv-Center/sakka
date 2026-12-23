//! A scheduled post whose author may no longer publish is never on the built
//! site, whichever build runs first after its publish time, unless the time was
//! settled before.
use super::file_edits::{build, fixture, page};
use crate::builder::BuildQueue;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use sakka_content::content::graph::ContentGraph;
use sakka_db::post_documents::PostLocation;
use std::path::{Path, PathBuf};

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

impl Site {
    /// The posts a command-line build shows.
    async fn urls(&self) -> Vec<String> {
        let rows = crate::builder::cli_build::preloaded(&self.pool, self.project())
            .await
            .unwrap();
        let config = sakka_content::config::SiteConfig::load(self.project()).unwrap();
        let content = self.project().join("content");
        let graph = ContentGraph::load(&content, config, false, Some(&rows)).unwrap();
        graph
            .all_content()
            .into_iter()
            .map(|(id, _, _)| graph.url_path(id, ""))
            .collect()
    }

    fn file(&self, slug: &str) -> PathBuf {
        self.project()
            .join(format!("content/news/articles/{slug}.typ"))
    }

    fn source(&self, slug: &str) -> String {
        std::fs::read_to_string(self.file(slug)).unwrap()
    }

    /// Put the post `refused` in the document store, as its author does by
    /// opening it in the editor and saving it.
    async fn manage(&self) -> String {
        let author = sakka_db::test_support::writer(&self.pool, self.leaver).await;
        let location = PostLocation {
            space: "news".into(),
            category: "articles".into(),
            slug: "refused".into(),
        };
        sakka_db::test_support::post_from_file(
            &self.pool,
            author.grant(),
            &location,
            &self.source("refused"),
        )
        .await
        .unwrap()
        .post_id
    }

    async fn first_start(&self, now: jiff::Timestamp) -> bool {
        sakka_db::post_schedules::settle_first_start(&self.pool, now)
            .await
            .unwrap()
    }

    /// Make the file of `refused` read-only and return its former permissions.
    fn protect(&self) -> std::fs::Permissions {
        let before = std::fs::metadata(self.file("refused"))
            .unwrap()
            .permissions();
        let mut protected = before.clone();
        protected.set_readonly(true);
        std::fs::set_permissions(self.file("refused"), protected).unwrap();
        before
    }

    fn unprotect(&self, before: std::fs::Permissions) {
        std::fs::set_permissions(self.file("refused"), before).unwrap();
    }
}

/// A time before the posts of [`Site`] are due.
fn before_due() -> jiff::Timestamp {
    "2019-01-01T00:00:00Z".parse().unwrap()
}

#[tokio::test]
async fn a_managed_post_public_before_the_first_start_stays_public() {
    for cause in CAUSES {
        let site = Site::new().await;
        site.manage().await;
        let source = site.source("refused");
        site.refuse(cause).await;
        build(site.project(), &site.pool).await;
        assert_eq!(site.status("refused").await, StatusCode::OK, "{cause:?}");

        assert!(site.first_start(sakka_content::dates::now()).await);
        site.tick(&site.queue()).await;
        assert!(!site.first_start(sakka_content::dates::now()).await);
        build(site.project(), &site.pool).await;
        assert_eq!(site.status("refused").await, StatusCode::OK, "{cause:?}");
        assert_eq!(site.source("refused"), source, "{cause:?}");
        for url in ["/blogs/news/feed.xml", "/search-index.json", "/sitemap.xml"] {
            let text = site.text(url).await;
            assert!(
                text.contains("blogs/news/articles/refused/"),
                "{cause:?}: {url}"
            );
        }
        sakka_db::test_support::cleanup(site.pool).await;
    }
}

/// The scheduler removes the time of a blog's file post when it publishes it,
/// so a time that is still there at the first start published nothing.
#[tokio::test]
async fn a_blogs_file_post_follows_its_author_at_the_first_start() {
    for cause in CAUSES {
        let site = Site::new().await;
        site.refuse(cause).await;
        assert!(site.first_start(sakka_content::dates::now()).await);
        build(site.project(), &site.pool).await;
        site.assert_only_kept_is_public(&format!("{cause:?}, first build"))
            .await;
        site.tick(&site.queue()).await;
        assert!(site.source("refused").contains("draft = true"), "{cause:?}");
        assert!(!site.source("kept").contains("publish_at"), "{cause:?}");
        site.assert_only_kept_is_public(&format!("{cause:?}, after the tick"))
            .await;
        sakka_db::test_support::cleanup(site.pool).await;
    }
}

/// The build that follows the refusal leaves the post out, the tick makes it a
/// draft, and it returns only when somebody schedules it again.
#[tokio::test]
async fn a_managed_post_refused_before_the_tick_needs_rescheduling() {
    for cause in CAUSES {
        let site = Site::new().await;
        assert!(site.first_start(before_due()).await);
        let post = site.manage().await;
        build(site.project(), &site.pool).await;
        assert_eq!(site.status("refused").await, StatusCode::OK, "{cause:?}");

        site.refuse(cause).await;
        build(site.project(), &site.pool).await;
        site.assert_only_kept_is_public(&format!("{cause:?}, before the tick"))
            .await;
        let queue = site.queue();
        site.tick(&queue).await;
        assert_eq!(queue.requested(), 1, "{cause:?}");
        let source = site.source("refused");
        assert!(
            source.contains("draft = true") && !source.contains("publish_at"),
            "{cause:?}: {source}"
        );
        site.give_access().await;
        site.tick(&queue).await;
        build(site.project(), &site.pool).await;
        site.assert_only_kept_is_public(&format!("{cause:?}, access given again"))
            .await;

        site.refuse(cause).await;
        let editor =
            sakka_db::users::create(&site.pool, "editor", "x", sakka_db::users::Role::User)
                .await
                .unwrap();
        sakka_db::permissions::set(&site.pool, editor, "news", "space-admin")
            .await
            .unwrap();
        let editor = sakka_db::test_support::writer(&site.pool, editor).await;
        let state = sakka_db::post_documents::get_document(&site.pool, &editor.reader(), &post)
            .await
            .unwrap();
        sakka_db::post_schedules::schedule_post(
            &site.pool,
            editor.grant(),
            &post,
            sakka_db::post_schedules::ScheduleRequest {
                expected_revision: state.draft_revision,
                expected_schedule_version: None,
                due_at: "2021-01-01T00:00:00Z".into(),
                request_id: uuid::Uuid::new_v4().to_string(),
            },
        )
        .await
        .unwrap();
        site.tick(&queue).await;
        assert_eq!(site.status("refused").await, StatusCode::OK, "{cause:?}");
        sakka_db::test_support::cleanup(site.pool).await;
    }
}

#[tokio::test]
async fn a_managed_post_settled_by_a_tick_stays_public() {
    for cause in CAUSES {
        let site = Site::new().await;
        assert!(site.first_start(before_due()).await);
        site.manage().await;
        let source = site.source("refused");
        site.tick(&site.queue()).await;
        site.refuse(cause).await;
        site.tick(&site.queue()).await;
        build(site.project(), &site.pool).await;
        assert_eq!(site.status("refused").await, StatusCode::OK, "{cause:?}");
        assert_eq!(site.source("refused"), source, "{cause:?}");
        sakka_db::test_support::cleanup(site.pool).await;
    }
}

/// A file post outside a blog keeps its time when it is published. Only a
/// refusal that came before the tick makes it a draft.
#[tokio::test]
async fn a_wiki_file_post_is_settled_by_the_tick() {
    for cause in CAUSES {
        for refused_first in [false, true] {
            let site = Site::new().await;
            sqlx::query("UPDATE spaces SET space_type='wiki' WHERE slug='news'")
                .execute(&site.pool)
                .await
                .unwrap();
            assert!(site.first_start(before_due()).await);
            let source = site.source("refused");
            if !refused_first {
                site.tick(&site.queue()).await;
            }
            site.refuse(cause).await;
            site.tick(&site.queue()).await;
            assert_eq!(
                site.source("refused") == source,
                !refused_first,
                "{cause:?}, refused first: {refused_first}"
            );
            let shown = site.urls().await;
            assert_eq!(
                shown.iter().any(|url| url.contains("refused")),
                !refused_first,
                "{cause:?}, refused first: {refused_first}: {shown:?}"
            );
            sakka_db::test_support::cleanup(site.pool).await;
        }
    }
}

/// A file that cannot be written neither stops a tick nor changes which posts
/// are public, for a managed post and for a file post.
#[tokio::test]
async fn a_read_only_file_does_not_decide_what_is_public() {
    for managed in [true, false] {
        for refused_first in [false, true] {
            let site = Site::new().await;
            assert!(site.first_start(before_due()).await);
            if managed {
                site.manage().await;
            }
            build(site.project(), &site.pool).await;
            let source = site.source("refused");
            let permissions = site.protect();
            if !refused_first {
                site.tick(&site.queue()).await;
            }
            site.refuse(Cause::AccountDisabled).await;
            site.tick(&site.queue()).await;
            site.tick(&site.queue()).await;
            build(site.project(), &site.pool).await;
            let expected = if refused_first {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::OK
            };
            let case = format!("managed: {managed}, refused first: {refused_first}");
            assert_eq!(site.status("refused").await, expected, "{case}");
            assert_eq!(site.status("kept").await, StatusCode::OK, "{case}");
            assert_eq!(site.source("refused"), source, "{case}");
            site.unprotect(permissions);
            sakka_db::test_support::cleanup(site.pool).await;
        }
    }
}

/// The inputs `sakka build` reads from a database.
#[tokio::test]
async fn a_command_line_build_leaves_out_a_refused_authors_due_post() {
    for cause in CAUSES {
        let site = Site::new().await;
        site.refuse(cause).await;
        let urls = site.urls().await;
        assert_eq!(urls, ["/blogs/news/articles/kept/"], "{cause:?}");
        let record = sakka_db::settings::get(&site.pool, sakka_db::post_schedules::SETTLED)
            .await
            .unwrap();
        assert_eq!(record, None, "{cause:?}: a build settles nothing");
        sakka_db::test_support::cleanup(site.pool).await;
    }
}
