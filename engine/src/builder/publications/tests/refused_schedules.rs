//! A post whose author lost access before its publish time is on no built site,
//! whichever build runs first after that time, until it gets a new time. A post
//! that was due before the loss stays.
use super::file_edits::{build, fixture, page};
use crate::builder::BuildQueue;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use sakka_content::content::graph::ContentGraph;
use sakka_db::post_documents::{
    DocumentReader, ManagementPost, PostDocumentState, PostLocation, PostState, file_status,
    get_document, list_management_posts,
};
use std::path::{Path, PathBuf};

/// How an author loses access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cause {
    AccountDisabled,
    AccountDeleted,
    RoleRemoved,
}
const CAUSES: [Cause; 3] = [
    Cause::AccountDisabled,
    Cause::AccountDeleted,
    Cause::RoleRemoved,
];

/// What the post `refused` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    BlogFile,
    WikiFile,
    /// A blog post in the document store.
    Managed,
}
const KINDS: [Kind; 3] = [Kind::BlogFile, Kind::WikiFile, Kind::Managed];

/// A project with the due posts `kept` and `refused`, each by its own author.
/// Both authors may publish.
struct Site {
    kind: Kind,
    tmp: tempfile::TempDir,
    pool: sakka_db::Pool,
    leaver: i64,
}

impl Site {
    async fn new(kind: Kind) -> Self {
        let (tmp, pool, stayer, _) = fixture().await;
        let leaver = sakka_db::users::create(&pool, "leaver", "x", sakka_db::users::Role::User)
            .await
            .unwrap();
        let site = Self {
            kind,
            tmp,
            pool,
            leaver,
        };
        site.give_access().await;
        let content = site.project().join("content");
        for slug in ["kept", "refused"] {
            site.write(slug, "2020-01-01T00:00:00Z");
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
        if kind == Kind::WikiFile {
            sqlx::query("UPDATE spaces SET space_type='wiki' WHERE slug='news'")
                .execute(&site.pool)
                .await
                .unwrap();
        }
        if kind == Kind::Managed {
            site.manage().await;
        }
        build(site.project(), &site.pool).await;
        site.assert_shown(true, "before the loss").await;
        site
    }

    fn write(&self, slug: &str, publish_at: &str) {
        std::fs::write(
            self.file(slug),
            format!(
                "---\ntitle = \"Post {slug}\"\ndate = \"2026-10-27\"\n\
                 publish_at = \"{publish_at}\"\n---\nText {slug}\n"
            ),
        )
        .unwrap();
    }

    fn project(&self) -> &Path {
        self.tmp.path()
    }

    async fn set_disabled(&self, disabled: bool) {
        let actor = sakka_db::grant_authority::GrantActor::GlobalToken;
        sakka_db::users::set_disabled_authorized(&self.pool, self.leaver, disabled, actor)
            .await
            .unwrap();
    }

    async fn give_access(&self) {
        self.set_disabled(false).await;
        sakka_db::permissions::set(&self.pool, self.leaver, "news", "author")
            .await
            .unwrap();
    }

    /// The author of `refused` loses access now, after its publish time.
    async fn lose(&self, cause: Cause) {
        match cause {
            Cause::AccountDisabled => self.set_disabled(true).await,
            Cause::AccountDeleted => {
                sakka_db::users::delete(&self.pool, self.leaver)
                    .await
                    .unwrap();
            }
            Cause::RoleRemoved => sakka_db::permissions::delete(&self.pool, self.leaver, "news")
                .await
                .unwrap(),
        }
    }

    /// The author of `refused` lost access before its publish time.
    async fn lose_before_due(&self, cause: Cause) {
        sakka_db::test_support::lose_access_before_due(&self.pool, self.lose(cause)).await;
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

    /// The last build and one from the command line both show `kept`, and
    /// `refused` only if `expected`.
    async fn assert_shown(&self, expected: bool, when: &str) {
        let urls = self.urls().await;
        for (slug, shown) in [("kept", true), ("refused", expected)] {
            let listed = urls.iter().any(|url| url.contains(slug));
            assert_eq!(listed, shown, "{when}: {slug} in {urls:?}");
        }
        if self.kind == Kind::WikiFile {
            return;
        }
        let status = if expected {
            StatusCode::OK
        } else {
            StatusCode::NOT_FOUND
        };
        assert_eq!(self.status("kept").await, StatusCode::OK, "{when}");
        assert_eq!(self.status("refused").await, status, "{when}");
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
            assert_eq!(
                text.contains("blogs/news/articles/refused/"),
                expected,
                "{when}: {url}"
            );
        }
    }

    /// What the author of `refused` sees in the Posts list.
    async fn listed_state(&self) -> PostState {
        let reader = DocumentReader::new(self.leaver);
        list_management_posts(&self.pool, &reader, Some("news"), 100, 0)
            .await
            .unwrap()
            .into_iter()
            .find_map(|post| match post {
                ManagementPost::Legacy {
                    row,
                    schedule_blocked,
                    ..
                } if row.slug == "refused" => {
                    let now = sakka_content::dates::now_seconds();
                    let at = row.publish_at.as_deref();
                    Some(file_status(row.draft, at, schedule_blocked, now).state)
                }
                ManagementPost::Managed(post) if post.location.slug == "refused" => {
                    assert_eq!(
                        post.status.scheduled_for.as_deref(),
                        Some("2020-01-01T00:00:00Z")
                    );
                    Some(post.status.state)
                }
                _ => None,
            })
            .unwrap()
    }

    async fn tick(&self, queue: &std::sync::Arc<BuildQueue>) {
        let now = sakka_content::dates::now();
        crate::post_schedules::run_tick(
            self.project(),
            &self.pool,
            queue,
            &Default::default(),
            now,
        )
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
    async fn manage(&self) {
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
        .unwrap();
    }

    /// A site administrator with a role in the space gives `refused` a new
    /// time, which has passed.
    async fn reschedule(&self) {
        const NEW: &str = "2021-01-01T00:00:00Z";
        if self.kind != Kind::Managed {
            self.write("refused", NEW);
            sakka_db::posts::sync_from_dir(&self.pool, &self.project().join("content"))
                .await
                .unwrap();
            return;
        }
        let editor =
            sakka_db::users::create(&self.pool, "editor", "x", sakka_db::users::Role::Admin)
                .await
                .unwrap();
        sakka_db::permissions::set(&self.pool, editor, "news", "space-admin")
            .await
            .unwrap();
        let editor = sakka_db::test_support::writer(&self.pool, editor).await;
        let post: String =
            sqlx::query_scalar("SELECT post_id FROM post_document_heads WHERE slug='refused'")
                .fetch_one(&self.pool)
                .await
                .unwrap();
        let state = sakka_db::post_documents::get_document(&self.pool, &editor.reader(), &post)
            .await
            .unwrap();
        sakka_db::post_schedules::schedule_post(
            &self.pool,
            editor.grant(),
            &post,
            sakka_db::post_schedules::ScheduleRequest {
                expected_revision: state.draft_revision,
                expected_schedule_version: None,
                due_at: NEW.into(),
                request_id: uuid::Uuid::new_v4().to_string(),
            },
        )
        .await
        .unwrap();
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

#[tokio::test]
async fn a_post_due_before_its_author_lost_access_stays_public() {
    for kind in KINDS {
        for cause in CAUSES {
            let site = Site::new(kind).await;
            let source = site.source("refused");
            site.lose(cause).await;
            site.tick(&site.queue()).await;
            build(site.project(), &site.pool).await;
            let case = format!("{kind:?}, {cause:?}");
            site.assert_shown(true, &case).await;
            let after = site.source("refused");
            if kind == Kind::WikiFile && cause == Cause::AccountDeleted {
                // The scheduler removes the passed time of a post with no author.
                let (frontmatter, body) =
                    sakka_content::content::frontmatter::parse_frontmatter(&after).unwrap();
                assert_eq!(frontmatter.publish_at, None, "{case}");
                assert!(!frontmatter.draft, "{case}");
                assert_eq!(body.trim(), "Text refused", "{case}");
            } else if kind != Kind::BlogFile {
                assert_eq!(after, source, "{case}");
            }
            sakka_db::test_support::cleanup(site.pool).await;
        }
    }
}

/// The build that runs before the tick leaves the post out, the tick makes it a
/// draft with one build, and access given back does not release it.
#[tokio::test]
async fn a_post_due_after_its_author_lost_access_needs_a_new_time() {
    for kind in KINDS {
        for cause in CAUSES {
            let case = format!("{kind:?}, {cause:?}");
            let site = Site::new(kind).await;
            site.lose_before_due(cause).await;
            build(site.project(), &site.pool).await;
            site.assert_shown(false, &format!("{case}, before the tick"))
                .await;

            let queue = site.queue();
            site.tick(&queue).await;
            assert_eq!(queue.requested(), 1, "{case}");
            let source = site.source("refused");
            assert!(source.contains("draft = true"), "{case}: {source}");
            assert!(source.contains("2020-01-01T00:00:00Z"), "{case}: {source}");
            if cause != Cause::AccountDeleted {
                site.give_access().await;
                let state = site.listed_state().await;
                assert_eq!(state, PostState::ScheduleBlocked, "{case}");
            }
            site.tick(&queue).await;
            assert_eq!(queue.requested(), 1, "{case}: nothing left to do");
            build(site.project(), &site.pool).await;
            site.assert_shown(false, &format!("{case}, after the tick"))
                .await;

            site.reschedule().await;
            site.tick(&queue).await;
            build(site.project(), &site.pool).await;
            site.assert_shown(true, &format!("{case}, new time")).await;
            sakka_db::test_support::cleanup(site.pool).await;
        }
    }
}

/// A file that cannot be written neither stops a tick nor changes which posts
/// are public.
#[tokio::test]
async fn a_read_only_file_does_not_decide_what_is_public() {
    for kind in KINDS {
        for before_due in [false, true] {
            let site = Site::new(kind).await;
            let source = site.source("refused");
            let permissions = site.protect();
            if before_due {
                site.lose_before_due(Cause::AccountDisabled).await;
            } else {
                site.lose(Cause::AccountDisabled).await;
            }
            site.tick(&site.queue()).await;
            site.give_access().await;
            site.tick(&site.queue()).await;
            build(site.project(), &site.pool).await;
            let case = format!("{kind:?}, lost before due: {before_due}");
            site.assert_shown(!before_due, &case).await;
            assert_eq!(site.source("refused"), source, "{case}");
            site.unprotect(permissions);
            sakka_db::test_support::cleanup(site.pool).await;
        }
    }
}

/// The tick makes the managed post a draft and then cannot rewrite the files of
/// the other due posts. The site stays open and gets the build it needs.
#[tokio::test]
async fn a_tick_that_fails_after_a_withdrawal_leaves_the_site_open() {
    let site = Site::new(Kind::Managed).await;
    site.lose_before_due(Cause::AccountDisabled).await;
    build(site.project(), &site.pool).await;
    crate::mutation_store::test_support::fail_file_commits(&site.pool).await;
    let queue = site.queue();
    let now = sakka_content::dates::now();
    crate::post_schedules::run_tick(site.project(), &site.pool, &queue, &Default::default(), now)
        .await
        .unwrap_err();
    assert_eq!(queue.requested(), 1);
    assert!(
        sakka_db::build_revision::public_pages_ready(&site.pool)
            .await
            .unwrap()
    );
    // The row that lets the failing commits succeed.
    sqlx::query("INSERT INTO fs_http_parent VALUES (999)")
        .execute(&site.pool)
        .await
        .unwrap();
    queue.build().await.unwrap();
    assert!(site.source("refused").contains("draft = true"));
    site.assert_shown(false, "after the next build").await;
    sakka_db::test_support::cleanup(site.pool).await;
}

impl Site {
    async fn session(&self, user: i64) -> String {
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(&self.pool, &token, user, 604_800)
            .await
            .unwrap();
        token
    }

    async fn state(&self) -> std::sync::Arc<crate::serve::AppState> {
        let state = crate::serve::test_app_state(self.project(), self.pool.clone()).await;
        std::sync::Arc::new(state)
    }

    async fn publications(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM publication_operations WHERE resource_kind='post'")
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    /// The managed post `refused` as its author reads it in the document store.
    async fn document(&self) -> PostDocumentState {
        let post: String =
            sqlx::query_scalar("SELECT post_id FROM post_document_heads WHERE slug='refused'")
                .fetch_one(&self.pool)
                .await
                .unwrap();
        get_document(&self.pool, &DocumentReader::new(self.leaver), &post)
            .await
            .unwrap()
    }
}

/// Sends a request for the post `refused`.
async fn request(
    state: &std::sync::Arc<crate::serve::AppState>,
    token: &str,
    method: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let request = Request::builder()
        .method(method)
        .uri("/spaces/news/articles/posts/refused")
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {token}"))
        .body(Body::from(body.to_string()))
        .unwrap();
    let router = crate::api::router(state.clone());
    let response = tower::ServiceExt::oneshot(router, request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

/// The author publishes a post whose schedule was blocked, and saves the text
/// before the build is done. The answer names neither a draft nor a block.
#[tokio::test]
async fn text_saved_after_a_blocked_post_is_published_names_no_block() {
    let site = Site::new(Kind::Managed).await;
    site.lose_before_due(Cause::RoleRemoved).await;
    site.tick(&site.queue()).await;
    build(site.project(), &site.pool).await;
    site.give_access().await;
    let document = site.document().await;
    assert_eq!(document.status.state, PostState::ScheduleBlocked);
    let author = sakka_db::test_support::writer(&site.pool, site.leaver).await;
    sakka_db::publications::posts::enqueue_post(
        &site.pool,
        author.grant(),
        &document.post_id,
        &document.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let text = serde_json::json!({
        "title": "Edited", "draft": false, "publish_at": "", "visibility": "public",
        "expected_state": {"draft": false, "publish_at": null, "visibility": "public"},
    });
    let token = site.session(site.leaver).await;
    let (status, answer) = request(&site.state().await, &token, "PUT", text).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["draft"], false);
    assert_eq!(answer.get("schedule_blocked"), None);
    sakka_db::test_support::cleanup(site.pool).await;
}

/// The time of a managed post passed after its author lost access. With the role
/// back, the author saves with the state that reading the post tells, first the
/// text alone and then to publish it. An administrator saves the text before
/// that.
#[tokio::test]
async fn the_author_saves_what_reading_a_withdrawn_post_shows() {
    let site = Site::new(Kind::Managed).await;
    site.lose_before_due(Cause::RoleRemoved).await;
    site.tick(&site.queue()).await;
    build(site.project(), &site.pool).await;
    let admin = sakka_db::users::create(&site.pool, "admin", "x", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    sakka_db::permissions::set(&site.pool, admin, "news", "editor")
        .await
        .unwrap();
    let author_token = site.session(site.leaver).await;
    let admin_token = site.session(admin).await;
    let state = site.state().await;
    let send = async |token: &str, method: &str, body: serde_json::Value| {
        request(&state, token, method, body).await
    };
    let publications = || site.publications();

    let before = publications().await;
    let (status, _) = send(&admin_token, "GET", serde_json::json!({})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let text = serde_json::json!({
        "title": "By an administrator", "draft": true, "publish_at": "", "visibility": "public",
        "expected_state": {"draft": true, "publish_at": null, "visibility": "public"},
    });
    let (status, answer) = send(&admin_token, "PUT", text).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["title"], "By an administrator");
    assert_eq!(publications().await, before);

    site.give_access().await;
    let (status, post) = send(&author_token, "GET", serde_json::json!({})).await;
    assert_eq!(status, StatusCode::OK, "{post}");
    let known = serde_json::json!({
        "draft": post["draft"], "publish_at": post["publish_at"],
        "visibility": post["visibility"], "schedule_blocked": post["schedule_blocked"],
    });
    let expected = serde_json::json!({
        "draft": true, "publish_at": "2020-01-01T00:00:00Z",
        "visibility": "public", "schedule_blocked": true,
    });
    assert_eq!(known, expected);
    let mut body = serde_json::json!({
        "title": "Edited", "draft": true, "publish_at": known["publish_at"],
        "visibility": "public", "expected_state": known,
    });
    let (status, answer) = send(&author_token, "PUT", body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["schedule_blocked"], true);
    assert_eq!(publications().await, before);

    body["draft"] = false.into();
    body["publish_at"] = "".into();
    let (status, answer) = send(&author_token, "PUT", body).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer.get("schedule_blocked"), None);
    assert_eq!(publications().await, before + 1);
    sakka_db::test_support::cleanup(site.pool).await;
}

/// The working draft has changes that are not published, and no time. The answer
/// to a save names the blocked time that reading the post tells, and the working
/// draft never gets it.
#[tokio::test]
async fn a_save_of_a_blocked_post_names_the_blocked_time_and_not_that_of_its_draft() {
    const BLOCKED: &str = "2021-01-01T00:00:00Z";
    let site = Site::new(Kind::Managed).await;
    let author = sakka_db::test_support::writer(&site.pool, site.leaver).await;
    let first = site.document().await;
    let mut next = first.document.clone();
    next.metadata.title = "Not published".into();
    next.metadata.publish_at = None;
    sakka_db::post_documents::save_document(
        &site.pool,
        author.grant(),
        &first.post_id,
        &first.draft_revision,
        next,
        None,
    )
    .await
    .unwrap();
    site.write("refused", BLOCKED);
    build(site.project(), &site.pool).await;
    site.lose_before_due(Cause::RoleRemoved).await;
    site.tick(&site.queue()).await;
    build(site.project(), &site.pool).await;
    site.give_access().await;

    let state = site.state().await;
    let token = site.session(site.leaver).await;
    let before = site.publications().await;
    let named = |post: &serde_json::Value| {
        serde_json::json!({
            "draft": post["draft"], "publish_at": post["publish_at"],
            "visibility": post["visibility"], "schedule_blocked": post["schedule_blocked"],
        })
    };
    let blocked = serde_json::json!({
        "draft": true, "publish_at": BLOCKED, "visibility": "public", "schedule_blocked": true,
    });
    let (status, post) = request(&state, &token, "GET", serde_json::json!({})).await;
    assert_eq!((status, named(&post)), (StatusCode::OK, blocked.clone()));
    let mut known = named(&post);
    for title in ["Edited", "Edited again"] {
        let text = serde_json::json!({
            "title": title, "draft": known["draft"], "publish_at": known["publish_at"],
            "visibility": known["visibility"], "expected_state": known,
        });
        let (status, answer) = request(&state, &token, "PUT", text).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        known = named(&answer);
        assert_eq!(known, blocked, "{title}");
        let (_, post) = request(&state, &token, "GET", serde_json::json!({})).await;
        assert_eq!(named(&post), blocked, "{title}");
        let document = site.document().await;
        assert_eq!(document.status.state, PostState::ScheduleBlocked);
        assert_eq!(document.document.metadata.title, title);
        assert_eq!(document.document.metadata.publish_at, None);
    }
    assert_eq!(site.publications().await, before);

    let publish = serde_json::json!({
        "draft": false, "publish_at": "", "visibility": "public", "expected_state": known,
    });
    let (status, answer) = request(&state, &token, "PUT", publish).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer.get("publish_at"), None);
    assert_eq!(site.publications().await, before + 1);
    let document = site.document().await;
    assert_eq!(document.document.metadata.title, "Edited again");
    assert_eq!(document.document.metadata.publish_at, None);
    sakka_db::test_support::cleanup(site.pool).await;
}

/// The answer to a save names the blocked time, which the working draft does not
/// have. That does not stand in the way of a new schedule.
#[tokio::test]
async fn a_blocked_post_is_scheduled_again_after_its_text_was_saved() {
    const LATER: &str = "2099-01-01T00:00:00Z";
    let site = Site::new(Kind::Managed).await;
    site.lose_before_due(Cause::RoleRemoved).await;
    site.tick(&site.queue()).await;
    build(site.project(), &site.pool).await;
    site.give_access().await;
    let state = site.state().await;
    let token = site.session(site.leaver).await;
    let (_, post) = request(&state, &token, "GET", serde_json::json!({})).await;
    let text = serde_json::json!({
        "title": "Edited", "draft": post["draft"], "publish_at": post["publish_at"],
        "visibility": post["visibility"], "expected_state": {
            "draft": post["draft"], "publish_at": post["publish_at"],
            "visibility": post["visibility"], "schedule_blocked": true,
        },
    });
    let (status, answer) = request(&state, &token, "PUT", text).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["schedule_blocked"], true);

    let saved = site.document().await;
    let author = sakka_db::test_support::writer(&site.pool, site.leaver).await;
    sakka_db::post_schedules::schedule_post(
        &site.pool,
        author.grant(),
        &saved.post_id,
        sakka_db::post_schedules::ScheduleRequest {
            expected_revision: saved.draft_revision,
            expected_schedule_version: None,
            due_at: LATER.into(),
            request_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    let status = site.document().await.status;
    assert_eq!(status.state, PostState::Scheduled);
    let due = status.scheduled_for.unwrap();
    assert!(due.starts_with("2099-01-01T00:00:00"), "{due}");
    sakka_db::test_support::cleanup(site.pool).await;
}
