//! Captured schedule ticks and metadata-only protection for legacy file publication.
use crate::builder::BuildQueue;
use crate::media_renames::MediaRenames;
use sakka_db as db;
use std::{path::Path, sync::Arc};
mod legacy;
use crate::source_paths::ManagedPostPaths;
#[derive(Debug, Default, PartialEq, Eq)]
struct DuePosts {
    admitted: usize,
    legacy_changed: usize,
    legacy_blocked: usize,
    /// A post that keeps its time became due after the last build read the posts.
    released: bool,
    /// Managed posts made drafts because their author, or who scheduled them, lost access.
    withdrawn: usize,
}
impl DuePosts {
    /// A blocked or withdrawn post counts: the build writes a managed post's file.
    fn needs_build(&self) -> bool {
        self.admitted > 0
            || self.legacy_changed > 0
            || self.legacy_blocked > 0
            || self.released
            || self.withdrawn > 0
    }
    /// The commit for the rewritten source files; `None` when there are none.
    fn commit_message(&self) -> Option<String> {
        match (self.legacy_changed, self.legacy_blocked) {
            (0, 0) => None,
            (published, 0) => Some(format!("Publish {published} scheduled post(s)")),
            (0, blocked) => Some(format!("Block {blocked} scheduled post(s)")),
            (published, blocked) => Some(format!(
                "Publish {published} and block {blocked} scheduled post(s)"
            )),
        }
    }
}
/// Publish and block what is due by `now`, and count each kind in `due` once it
/// is committed, so the counts hold when a later step fails. `built` is when
/// the last build read the posts.
async fn collect_due(
    project: &Path,
    pool: &db::Pool,
    renames: &MediaRenames,
    now: jiff::Timestamp,
    built: Option<jiff::Timestamp>,
    due: &mut DuePosts,
) -> anyhow::Result<()> {
    // A wiki page, a note and a post saved in the editor keep their time. The
    // index names all of them, and the file posts below add the times that
    // were changed in a file and are not indexed yet.
    due.released = db::post_schedules::released_since(pool, built, now).await? > 0;
    due.admitted = {
        let publishing = renames.publishing().await;
        db::post_schedules::dispatch_due_posts_except(pool, now, publishing.names()).await?
    };
    due.withdrawn = withdraw_refused(project, pool, now).await?;
    let legacy = legacy::publish_due(project, pool, now, built).await?;
    due.legacy_changed = legacy.published;
    due.legacy_blocked = legacy.blocked;
    due.released |= legacy.released;
    Ok(())
}
/// Make the refused managed posts that are due drafts. The next build writes
/// their files and fails if it cannot, so a post with a write-protected file
/// stays refused instead.
async fn withdraw_refused(
    project: &Path,
    pool: &db::Pool,
    now: jiff::Timestamp,
) -> anyhow::Result<usize> {
    let mut posts = db::post_schedules::refused_managed_posts(pool, now).await?;
    let content = project.join("content");
    let writable = tokio::task::spawn_blocking(move || {
        posts.retain(|post| {
            let path = content
                .join(&post.space)
                .join(&post.category)
                .join(format!("{}.typ", post.slug));
            match std::fs::symlink_metadata(&path) {
                Ok(_) => open_writable(&path).is_some(),
                Err(error) => error.kind() == std::io::ErrorKind::NotFound,
            }
        });
        posts
    })
    .await?;
    db::post_schedules::withdraw_refused_posts(pool, now, &writable).await
}
/// The file at `path`, open for reading and writing, unless it is write
/// protected. A privileged process may open a protected file for writing, but
/// replacing it is refused all the same.
fn open_writable(path: &Path) -> Option<std::fs::File> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .ok()?;
    let protected = file.metadata().ok()?.permissions().readonly();
    (!protected).then_some(file)
}
/// One background tick; private saves and empty ticks never request a build.
/// While none runs, the tick repeats a build that could not start and requests
/// one for publications that wait. Otherwise only the next write would, and
/// until then the site can be closed and due posts have to wait. A build that
/// failed after its start is not repeated: it would render and fail every time.
/// A tick that fails part way requests one for what it committed before.
pub(crate) async fn run_tick(
    project: &Path,
    pool: &db::Pool,
    queue: &Arc<BuildQueue>,
    renames: &MediaRenames,
    now: jiff::Timestamp,
) -> anyhow::Result<()> {
    let mut due = DuePosts::default();
    if let Err(error) =
        change_sources(project, pool, renames, now, queue.last_started(), &mut due).await
    {
        if due.needs_build() {
            queue.build_background();
        }
        return Err(error);
    }
    // A build that runs ends publications as well, and the next tick follows it.
    let is_wanted = due.needs_build()
        || (!queue.is_running()
            && (queue.could_not_start() || db::publications::any_pending(pool).await?));
    let built = if is_wanted {
        queue.build().await.map(drop)
    } else {
        Ok(())
    };
    if due.commit_message().is_some() {
        let _sources = crate::mutation_store::recovery::read(project, pool)
            .await
            .map_err(|error| {
                anyhow::anyhow!("Cannot index scheduled sources ({})", error.status())
            })?;
        db::posts::sync_from_dir(pool, &project.join("content")).await?;
    }
    built
}
async fn change_sources(
    project: &Path,
    pool: &db::Pool,
    renames: &MediaRenames,
    now: jiff::Timestamp,
    built: Option<jiff::Timestamp>,
    due: &mut DuePosts,
) -> anyhow::Result<()> {
    collect_due(project, pool, renames, now, built, due).await?;
    if let Some(message) = due.commit_message() {
        crate::source_git::commit(project, pool, message).await?;
    }
    Ok(())
}
#[cfg(test)]
mod released_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use db::post_documents::{self, CreateDocumentRequest};
    use sakka_content::content::source_envelope::SourceEnvelope;
    async fn due_at_now(project: &Path, pool: &db::Pool) -> anyhow::Result<DuePosts> {
        let mut due = DuePosts::default();
        let renames = MediaRenames::default();
        collect_due(
            project,
            pool,
            &renames,
            sakka_content::dates::now(),
            None,
            &mut due,
        )
        .await?;
        Ok(due)
    }
    const RAW: &str = "---\r\ntitle = \"Scheduled\" # keep\r\ndate = \"2026-10-27\"\r\npublish_at = \"2020-01-01T00:00:00Z\"\r\ncustom = 7\r\n---\r\nBody\r\n";
    #[tokio::test]
    async fn post_schedules_refused_schedule_still_runs_legacy_publication() {
        use sha2::{Digest, Sha256};
        let p = db::test_support::pool().await;
        sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
            .execute(&p)
            .await
            .unwrap();
        let actor = db::test_support::writer(
            &p,
            db::users::create(&p, "owner", "fake", db::users::Role::User)
                .await
                .unwrap(),
        )
        .await;
        db::permissions::set(&p, actor.user_id, "news", "author")
            .await
            .unwrap();
        let managed = post_documents::create_document(
            &p,
            actor.grant(),
            CreateDocumentRequest {
                mode: sakka_db::post_documents::SaveMode {
                    kind: sakka_db::post_documents::SaveKind::Explicit,
                    edit_session: None,
                    schedule_version: None,
                },
                space: "news".into(),
                category: "articles".into(),
                slug: Some("managed".into()),
                title_slug: None,
                document: SourceEnvelope::parse(RAW.into()).unwrap().draft(),
                request_id: uuid::Uuid::new_v4().to_string(),
                draft_session_id: uuid::Uuid::new_v4().to_string(),
            },
        )
        .await
        .unwrap();
        let unreadable = "no header";
        let checksum: String = Sha256::digest(unreadable.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        sqlx::query(db::sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,2,'news','articles','managed',$2,$3,$4,0)"))
            .bind(&managed.post_id)
            .bind(unreadable)
            .bind(checksum)
            .bind(actor.user_id)
            .execute(&p)
            .await
            .unwrap();
        db::post_schedules::schedule_post(
            &p,
            actor.grant(),
            &managed.post_id,
            db::post_schedules::ScheduleRequest {
                expected_revision: "2".into(),
                expected_schedule_version: None,
                due_at: "2020-01-01T00:00:00Z".into(),
                request_id: uuid::Uuid::new_v4().to_string(),
            },
        )
        .await
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let content = dir.path().join("content/news/articles");
        std::fs::create_dir_all(&content).unwrap();
        let legacy = content.join("legacy.typ");
        std::fs::write(&legacy, RAW).unwrap();
        let due = due_at_now(dir.path(), &p).await.unwrap();
        assert_eq!(
            due,
            DuePosts {
                admitted: 0,
                legacy_changed: 1,
                legacy_blocked: 0,
                released: false,
                withdrawn: 0,
            }
        );
        assert!(
            !std::fs::read_to_string(&legacy)
                .unwrap()
                .contains("publish_at")
        );
        db::test_support::cleanup(p).await;
    }
    #[tokio::test]
    async fn post_schedules_legacy_tick_preserves_managed_case_and_hardlink_aliases() {
        let p = db::test_support::pool().await;
        sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
            .execute(&p)
            .await
            .unwrap();
        let actor = sakka_db::test_support::writer(
            &p,
            db::users::create(&p, "owner", "fake", db::users::Role::User)
                .await
                .unwrap(),
        )
        .await;
        db::permissions::set(&p, actor.user_id, "news", "author")
            .await
            .unwrap();
        post_documents::create_document(
            &p,
            actor.grant(),
            CreateDocumentRequest {
                mode: sakka_db::post_documents::SaveMode {
                    kind: sakka_db::post_documents::SaveKind::Explicit,
                    edit_session: None,
                    schedule_version: None,
                },
                space: "news".into(),
                category: "articles".into(),
                slug: Some("managed".into()),
                title_slug: None,
                document: SourceEnvelope::parse(RAW.into()).unwrap().draft(),
                request_id: uuid::Uuid::new_v4().to_string(),
                draft_session_id: uuid::Uuid::new_v4().to_string(),
            },
        )
        .await
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let content = dir.path().join("content/news/articles");
        std::fs::create_dir_all(&content).unwrap();
        #[cfg(windows)]
        let managed = content.join("MaNaGeD.typ");
        #[cfg(not(windows))]
        let managed = content.join("managed.typ");
        std::fs::write(&managed, RAW).unwrap();
        let alias = content.join("alias.typ");
        std::fs::hard_link(&managed, &alias).unwrap();
        let legacy = content.join("legacy.typ");
        std::fs::write(&legacy, RAW).unwrap();
        let due = due_at_now(dir.path(), &p).await.unwrap();
        assert_eq!(std::fs::read_to_string(&managed).unwrap(), RAW);
        assert_eq!(std::fs::read_to_string(&alias).unwrap(), RAW);
        assert_eq!(
            due,
            DuePosts {
                admitted: 0,
                legacy_changed: 1,
                legacy_blocked: 0,
                released: false,
                withdrawn: 0,
            }
        );
        let raw = std::fs::read_to_string(&legacy).unwrap();
        let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(&raw).unwrap();
        assert_eq!(fm.publish_at, None);
        assert_eq!(
            due_at_now(dir.path(), &p).await.unwrap(),
            DuePosts::default()
        );
        db::test_support::cleanup(p).await;
    }
    #[tokio::test]
    async fn post_schedules_empty_ticks_do_not_request_builds() {
        let pool = db::test_support::pool().await;
        let dir = tempfile::tempdir().unwrap();
        let queue = BuildQueue::new(
            dir.path().to_owned(),
            dir.path().join("output"),
            pool.clone(),
        );
        run_tick(
            dir.path(),
            &pool,
            &queue,
            &Default::default(),
            sakka_content::dates::now(),
        )
        .await
        .unwrap();
        run_tick(
            dir.path(),
            &pool,
            &queue,
            &Default::default(),
            sakka_content::dates::now(),
        )
        .await
        .unwrap();
        assert_eq!(queue.requested(), 0);
        assert!(!dir.path().join("output").exists());
        db::test_support::cleanup(pool).await;
    }
    /// A post that is due from 2099-01-01 on.
    async fn scheduled(waiting: Waiting) -> db::Pool {
        let p = db::test_support::pool().await;
        sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
            .execute(&p)
            .await
            .unwrap();
        let user = db::users::create(&p, "owner", "fake", db::users::Role::User)
            .await
            .unwrap();
        db::permissions::set(&p, user, "news", "author")
            .await
            .unwrap();
        let actor = db::test_support::writer(&p, user).await;
        let first = post_documents::create_document(
            &p,
            actor.grant(),
            CreateDocumentRequest {
                mode: Default::default(),
                space: "news".into(),
                category: "articles".into(),
                slug: Some("managed".into()),
                title_slug: None,
                document: SourceEnvelope::parse(RAW.into()).unwrap().draft(),
                request_id: uuid::Uuid::new_v4().to_string(),
                draft_session_id: uuid::Uuid::new_v4().to_string(),
            },
        )
        .await
        .unwrap();
        let mut next = first.document.clone();
        next.body = "Newer".into();
        let saved = post_documents::save_document(
            &p,
            actor.grant(),
            &first.post_id,
            &first.draft_revision,
            next,
            None,
        )
        .await
        .unwrap();
        db::post_schedules::schedule_post(
            &p,
            actor.grant(),
            &first.post_id,
            db::post_schedules::ScheduleRequest {
                expected_revision: saved.draft_revision,
                expected_schedule_version: None,
                due_at: "2099-01-01T00:00:00Z".into(),
                request_id: uuid::Uuid::new_v4().to_string(),
            },
        )
        .await
        .unwrap();
        match waiting {
            Waiting::OlderVersion => {
                db::publications::posts::enqueue_post(
                    &p,
                    actor.grant(),
                    &first.post_id,
                    &first.draft_revision,
                    &uuid::Uuid::new_v4().to_string(),
                )
                .await
                .unwrap();
            }
            Waiting::FullQueue => {
                for n in 0..64i64 {
                    sqlx::query(db::sq("INSERT INTO publication_operations(id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) VALUES($1,$2,'page',$3,0,'{}','queued',0,0)"))
                        .bind(uuid::Uuid::new_v4().to_string())
                        .bind(uuid::Uuid::new_v4().to_string())
                        .bind(n)
                        .execute(&p)
                        .await
                        .unwrap();
                }
            }
        }
        p
    }
    /// What keeps a due post from being queued.
    enum Waiting {
        OlderVersion,
        FullQueue,
    }
    /// The build that they were queued for could not start, and nobody requests another.
    #[tokio::test]
    async fn publications_that_wait_without_a_build_get_one_before_a_post_is_due() {
        let p = scheduled(Waiting::OlderVersion).await;
        let dir = tempfile::tempdir().unwrap();
        let queue = BuildQueue::new(dir.path().to_owned(), dir.path().join("output"), p.clone());
        let early = "2098-12-31T00:00:00Z".parse().unwrap();
        // This project has nothing to build, so the build itself fails.
        let _ = run_tick(dir.path(), &p, &queue, &MediaRenames::default(), early).await;
        assert_eq!(queue.requested(), 1);
        queue.idle().await;
        db::test_support::cleanup(p).await;
    }
    /// Nobody requested the build of the publications that it waits for.
    #[tokio::test]
    async fn a_due_post_that_waits_for_publications_requests_their_build() {
        for waiting in [Waiting::OlderVersion, Waiting::FullQueue] {
            let p = scheduled(waiting).await;
            let dir = tempfile::tempdir().unwrap();
            let queue =
                BuildQueue::new(dir.path().to_owned(), dir.path().join("output"), p.clone());
            let due = "2099-01-02T00:00:00Z".parse().unwrap();
            // This project has nothing to build, so the build itself fails.
            let _ = run_tick(dir.path(), &p, &queue, &MediaRenames::default(), due).await;
            assert_eq!(queue.requested(), 1);
            let state: String = sqlx::query_scalar("SELECT state FROM post_document_schedules")
                .fetch_one(&p)
                .await
                .unwrap();
            assert_eq!(state, "waiting");
            queue.idle().await;
            db::test_support::cleanup(p).await;
        }
    }
    #[tokio::test]
    async fn a_due_post_that_waits_requests_no_build_while_one_runs() {
        let p = scheduled(Waiting::OlderVersion).await;
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("output");
        let queue = BuildQueue::new(dir.path().to_owned(), output.clone(), p.clone());
        // The build that runs waits for this one.
        let held = crate::publication::BuildGeneration::begin(&output).unwrap();
        queue.build_background();
        let due = "2099-01-02T00:00:00Z".parse().unwrap();
        tokio::time::timeout(
            db::test_support::HANG_LIMIT,
            run_tick(dir.path(), &p, &queue, &MediaRenames::default(), due),
        )
        .await
        .expect("the tick waited for the build that runs")
        .unwrap();
        assert_eq!(queue.requested(), 1);
        drop(held);
        queue.idle().await;
        db::test_support::cleanup(p).await;
    }

    #[tokio::test]
    async fn admitted_post_retries_after_legacy_error_and_failed_build_start() {
        use std::fs;

        let p = scheduled(Waiting::OlderVersion).await;
        // Leave the managed schedule waiting with no publication in its way.
        let older = db::publications::next_queued_id(&p).await.unwrap().unwrap();
        db::publications::terminal(&p, &older, "interrupted", "Cancelled before start")
            .await
            .unwrap();
        assert!(!db::publications::any_pending(&p).await.unwrap());

        let dir = tempfile::tempdir().unwrap();
        let project = dir.path();
        fs::write(
            project.join("sakka.toml"),
            "title='Test'\nbase_url='https://example.com'\n",
        )
        .unwrap();
        crate::commands::restore_default_theme(project).unwrap();
        fs::create_dir_all(project.join("content/blog/misc")).unwrap();
        fs::create_dir_all(project.join("content/news/articles")).unwrap();
        sqlx::query("UPDATE spaces SET space_type='blog' WHERE slug='news'")
            .execute(&p)
            .await
            .unwrap();

        let legacy = project.join("content/news/articles/unowned.typ");
        fs::write(&legacy, RAW).unwrap();
        crate::mutation_store::test_support::fail_file_commits(&p).await;
        let output = project.join("public");
        fs::write(&output, b"").unwrap();
        let queue = BuildQueue::new(project.into(), output.clone(), p.clone());
        let renames = MediaRenames::default();
        let due = "2099-01-02T00:00:00Z".parse().unwrap();
        let tick = || run_tick(project, &p, &queue, &renames, due);

        let released = || db::post_schedules::released_since(&p, None, due);
        assert_eq!(released().await.unwrap(), 0);
        let error = tick().await.unwrap_err();
        queue.idle().await;
        let message = error.to_string();
        assert!(
            message.starts_with("Scheduled source publication failed ("),
            "{message}"
        );
        assert_eq!(queue.requested(), 1);
        assert!(queue.could_not_start());
        assert_eq!(queue.last_started(), None);
        let id: String = sqlx::query_scalar(
            "SELECT operation_id FROM post_document_schedules WHERE state='admitted'",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        let queued = db::publications::next_queued_id(&p).await.unwrap();
        assert_eq!(queued.as_ref(), Some(&id));

        // Remove the failed legacy input so the retry has no fresh work.
        fs::remove_file(legacy).unwrap();
        fs::remove_file(output).unwrap();
        sqlx::query("INSERT INTO fs_http_parent VALUES (999)")
            .execute(&p)
            .await
            .unwrap();
        assert_eq!(released().await.unwrap(), 0);
        tick().await.unwrap();
        queue.idle().await;
        assert_eq!(queue.requested(), 2);
        assert!(!queue.could_not_start());
        assert!(queue.last_started().is_some());
        let op = db::publications::get(&p, &id).await.unwrap().unwrap();
        assert_eq!(op.status, "succeeded");
        assert!(!db::publications::any_pending(&p).await.unwrap());

        tick().await.unwrap();
        assert_eq!(queue.requested(), 2);
        db::test_support::cleanup(p).await;
    }
}
