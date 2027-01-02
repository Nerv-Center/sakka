//! Race committed file additions against the server's real build and export stages.

use super::{file_edits, posts};
use crate::api::auth::credential_race_tests::install;
use crate::builder::{BuildQueue, BuildStatus};
use crate::mutation_store::recovery;
use crate::publication::Snapshot;
use sakka_content::content::source_envelope::SourceEnvelope;
use sakka_db::post_documents::{self, CreateDocumentRequest};
use sakka_db::{Pool, test_support::HANG_LIMIT};
use std::{fs, path::Path, sync::Arc};
use tokio::sync::oneshot;
use tokio::time::timeout;

async fn add_file(project: &Path, pool: &Pool, ordinal: u32) {
    insert_file(project, pool, ordinal, &format!("ArticleBody{ordinal}")).await;
}

async fn insert_file(project: &Path, pool: &Pool, ordinal: u32, body: &str) {
    let _writer = recovery::acquire(project, pool).await.unwrap();
    let mut tx = sakka_db::content_references::begin_write(pool)
        .await
        .unwrap();
    let slug = format!("addition-{ordinal}");
    let path = project.join(format!("content/news/articles/{slug}.typ"));
    let raw = format!("---\ntitle='Article {ordinal}'\ndate='2026-10-27'\n---\n{body}");
    assert!(!path.exists());
    fs::write(&path, &raw).unwrap();
    let fm = SourceEnvelope::parse(raw).unwrap().frontmatter().unwrap();
    let row = sakka_db::posts::row_from_fm("news", "articles", &slug, &fm, &path, None);
    sakka_db::posts::upsert_in(&mut tx, &row).await.unwrap();
    tx.commit().await.unwrap();
}

fn added_pages(site: &Snapshot) -> [bool; 3] {
    [1, 2, 3].map(|ordinal| {
        let path = site
            .path()
            .join(format!("blogs/news/articles/addition-{ordinal}/index.html"));
        if !path.exists() {
            return false;
        }
        assert!(
            fs::read_to_string(path)
                .unwrap()
                .contains(&format!("ArticleBody{ordinal}"))
        );
        true
    })
}

async fn burst(flow: &'static str, managed: bool) {
    let (tmp, pool, actor, first) = file_edits::fixture().await;
    let project = tmp.path();
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','articles','Articles')")
        .execute(&pool)
        .await
        .unwrap();
    add_file(project, &pool, 0).await;
    let selected = if managed {
        Some(posts::captured(&pool, &actor, &first).await)
    } else {
        None
    };
    let output = project.join("public");
    let queue = BuildQueue::new(project.into(), output.clone(), pool.clone());
    let key = project.to_string_lossy();
    let mut gate = install(flow, &key);
    let build = tokio::spawn({
        let queue = queue.clone();
        async move { queue.build().await }
    });
    let mut third_capture = 0;
    for ordinal in 1..=3 {
        let (entered, resume) = gate;
        timeout(HANG_LIMIT, entered).await.unwrap().unwrap();
        assert_eq!(queue.attempts(), ordinal);
        third_capture = sakka_db::build_revision::read(&pool).await.unwrap();
        timeout(HANG_LIMIT, add_file(project, &pool, ordinal))
            .await
            .unwrap();
        gate = install(
            if ordinal < 3 {
                flow
            } else {
                "build-source-capture"
            },
            &key,
        );
        resume.send(()).unwrap();
    }
    let (fourth, resume) = gate;
    let result = timeout(HANG_LIMIT, build).await.unwrap().unwrap();
    assert!(
        result.is_ok(),
        "third attempt refused its captured inputs: {result:?}"
    );
    tokio::select! {
        () = queue.idle() => panic!("worker exited after {} attempts", queue.attempts()),
        result = timeout(HANG_LIMIT, fourth) => result.unwrap().unwrap(),
    }
    {
        let site = Snapshot::open(&output).unwrap();
        assert_eq!(added_pages(&site), [true, true, false]);
        let published: i64 =
            sqlx::query_scalar("SELECT published_revision FROM public_build_state WHERE id=1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(published, third_capture);
        let generation = site.path().file_name().unwrap().to_str().unwrap();
        let receipt = sakka_db::post_exports::get(&pool, generation)
            .await
            .unwrap()
            .unwrap();
        assert!(receipt.finalized);
        if let Some((op, overlay)) = selected {
            let op = sakka_db::publications::get(&pool, &op.id)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(op.status, "succeeded");
            assert_eq!(
                fs::read_to_string(file_edits::path(project)).unwrap(),
                overlay.posts[0].envelope.raw()
            );
        }
    }
    resume.send(()).unwrap();
    timeout(HANG_LIMIT, queue.idle()).await.unwrap();
    assert_eq!(added_pages(&Snapshot::open(&output).unwrap()), [true; 3]);
    assert_eq!((queue.requested(), queue.attempts()), (1, 4));
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn compile_burst_publishes_then_catches_up() {
    burst("build-compile", true).await;
}

#[tokio::test]
async fn late_burst_publishes_then_catches_up() {
    burst("build-before-public-guard", false).await;
}

type Pause = (oneshot::Receiver<()>, oneshot::Sender<()>);

struct Race {
    project: tempfile::TempDir,
    pool: Pool,
    actor: sakka_db::test_support::TestWriter,
    first: sakka_db::post_documents::PostDocumentState,
    queue: Arc<BuildQueue>,
}

impl Race {
    async fn new() -> Self {
        let (project, pool, actor, first) = file_edits::fixture().await;
        sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','articles','Articles')")
            .execute(&pool)
            .await
            .unwrap();
        let queue = BuildQueue::new(
            project.path().into(),
            project.path().join("public"),
            pool.clone(),
        );
        Self {
            project,
            pool,
            actor,
            first,
            queue,
        }
    }

    fn pause(&self, flow: &'static str) -> Pause {
        install(flow, &self.project.path().to_string_lossy())
    }

    async fn reached(&self, pause: Pause, attempt: u32) -> oneshot::Sender<()> {
        let (entered, resume) = pause;
        tokio::select! {
            () = self.queue.idle() => panic!("worker ended before attempt {attempt} reached its pause"),
            result = timeout(HANG_LIMIT, entered) => result.unwrap().unwrap(),
        }
        assert_eq!(self.queue.attempts(), attempt);
        resume
    }

    async fn add(&self, ordinal: u32) {
        timeout(
            HANG_LIMIT,
            add_file(self.project.path(), &self.pool, ordinal),
        )
        .await
        .unwrap();
    }

    async fn conflict(&self, pause: Pause, attempt: u32, next: &'static str) -> Pause {
        let resume = self.reached(pause, attempt).await;
        self.add(attempt).await;
        let pause = self.pause(next);
        resume.send(()).unwrap();
        pause
    }

    async fn first_two(&self, pause: Pause) -> Pause {
        let second = self.conflict(pause, 1, "build-compile").await;
        self.conflict(second, 2, "build-compile").await
    }

    fn site(&self) -> Snapshot {
        Snapshot::open(&self.project.path().join("public")).unwrap()
    }

    fn status(&self, id: &str) -> BuildStatus {
        self.queue.operation(id).unwrap().status
    }

    async fn idle(&self) {
        timeout(HANG_LIMIT, self.queue.idle()).await.unwrap();
    }
}

#[tokio::test]
async fn late_ticket_owns_the_follow_up_result() {
    let race = Race::new().await;
    race.add(0).await;
    let pause = race.pause("build-compile");
    let first = race.queue.start_tracked().unwrap();
    let third = race.first_two(pause).await;
    let resume = race.reached(third, 3).await;
    timeout(
        HANG_LIMIT,
        insert_file(
            race.project.path(),
            &race.pool,
            3,
            "#undefined-in-follow-up()",
        ),
    )
    .await
    .unwrap();
    let late = race.queue.start_tracked().unwrap();
    assert_eq!(race.status(&late.id), BuildStatus::Queued);
    let fourth = race.pause("build-source-capture");
    resume.send(()).unwrap();
    let finish = race.reached(fourth, 4).await;
    assert_eq!(race.status(&first.id), BuildStatus::Succeeded);
    assert_eq!(race.status(&late.id), BuildStatus::Building);
    let previous = race.site().path().to_owned();
    finish.send(()).unwrap();
    race.idle().await;
    assert_eq!(race.status(&first.id), BuildStatus::Succeeded);
    let failed = race.queue.operation(&late.id).unwrap();
    assert_eq!(failed.status, BuildStatus::Failed);
    assert_eq!(
        failed.error.as_deref(),
        Some("Build failed. Check the server logs.")
    );
    assert_eq!(race.site().path(), previous);
    assert_eq!((race.queue.requested(), race.queue.attempts()), (2, 4));
    sakka_db::test_support::cleanup(race.pool).await;
}

#[tokio::test]
async fn dropped_waiter_still_catches_up_once() {
    let race = Race::new().await;
    race.add(0).await;
    let pause = race.pause("build-compile");
    let caller = tokio::spawn({
        let queue = race.queue.clone();
        async move { queue.build().await }
    });
    // Wait for admission before cancelling the only waiter.
    let (entered, resume) = pause;
    timeout(HANG_LIMIT, entered).await.unwrap().unwrap();
    caller.abort();
    assert!(
        timeout(HANG_LIMIT, caller)
            .await
            .unwrap()
            .unwrap_err()
            .is_cancelled()
    );
    race.add(1).await;
    let second = race.pause("build-compile");
    resume.send(()).unwrap();
    let third = race.conflict(second, 2, "build-compile").await;
    let fourth = race.conflict(third, 3, "build-source-capture").await;
    race.reached(fourth, 4).await.send(()).unwrap();
    race.idle().await;
    assert_eq!(added_pages(&race.site()), [true; 3]);
    assert_eq!((race.queue.requested(), race.queue.attempts()), (1, 4));
    sakka_db::test_support::cleanup(race.pool).await;
}

#[derive(Clone, Copy)]
enum JoiningWork {
    None,
    Ticket,
    Publication,
}

async fn automatic_churn(join: JoiningWork) {
    let race = Race::new().await;
    race.add(0).await;
    let mut pause = race.pause("build-compile");
    let first = race.queue.start_tracked().unwrap();
    for attempt in 1..=3 {
        pause = race.conflict(pause, attempt, "build-compile").await;
    }
    let resume = race.reached(pause, 4).await;
    assert_eq!(race.status(&first.id), BuildStatus::Succeeded);
    let previous = race.site().path().to_owned();
    let ticket = matches!(join, JoiningWork::Ticket).then(|| race.queue.start_tracked().unwrap());
    let publication = if matches!(join, JoiningWork::Publication) {
        Some(
            posts::captured(&race.pool, &race.actor, &race.first)
                .await
                .0,
        )
    } else {
        None
    };
    race.add(4).await;
    pause = race.pause("build-compile");
    resume.send(()).unwrap();
    let sixth = race.conflict(pause, 5, "build-compile").await;
    let resume = race.reached(sixth, 6).await;
    race.add(6).await;
    resume.send(()).unwrap();
    race.idle().await;
    if matches!(join, JoiningWork::None) {
        assert_eq!((race.queue.requested(), race.queue.attempts()), (1, 6));
        assert_eq!(race.site().path(), previous);
        assert_eq!(added_pages(&race.site()), [true, true, false]);
    } else {
        assert_eq!(race.queue.attempts(), 7);
        assert_eq!(race.queue.requested(), if ticket.is_some() { 2 } else { 1 });
        if let Some(ticket) = ticket {
            assert_eq!(race.status(&ticket.id), BuildStatus::Succeeded);
        }
        if let Some(op) = publication {
            assert_eq!(
                sakka_db::publications::get(&race.pool, &op.id)
                    .await
                    .unwrap()
                    .unwrap()
                    .status,
                "succeeded"
            );
            assert!(
                file_edits::page(race.project.path(), "entry")
                    .await
                    .1
                    .contains("CAPTURED")
            );
        }
        let site = race.site();
        for ordinal in 0..=6 {
            let path = site
                .path()
                .join(format!("blogs/news/articles/addition-{ordinal}/index.html"));
            assert!(
                fs::read_to_string(path)
                    .unwrap()
                    .contains(&format!("ArticleBody{ordinal}"))
            );
        }
    }
    assert_eq!(race.status(&first.id), BuildStatus::Succeeded);
    sakka_db::test_support::cleanup(race.pool).await;
}

#[tokio::test]
async fn automatic_conflicts_stop_at_six() {
    automatic_churn(JoiningWork::None).await;
}

#[tokio::test]
async fn new_ticket_restores_normal_retry_policy() {
    automatic_churn(JoiningWork::Ticket).await;
}

#[tokio::test]
async fn new_publication_restores_normal_retry_policy() {
    automatic_churn(JoiningWork::Publication).await;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Change {
    Edit,
    Move,
    Withdraw,
    Bump,
    Theme,
}

async fn change_public_input(race: &Race, change: Change) -> Option<String> {
    let project = race.project.path();
    let _writer = recovery::acquire(project, &race.pool).await.unwrap();
    match change {
        Change::Edit | Change::Move => {
            let old = project.join("content/news/articles/addition-0.typ");
            let mut tx = sakka_db::content_references::begin_write(&race.pool)
                .await
                .unwrap();
            let raw = fs::read_to_string(&old)
                .unwrap()
                .replace("ArticleBody0", "Admitted change");
            let fm = SourceEnvelope::parse(raw.clone())
                .unwrap()
                .frontmatter()
                .unwrap();
            if change == Change::Move {
                let new = old.with_file_name("relocated.typ");
                fs::rename(old, &new).unwrap();
                fs::write(&new, raw).unwrap();
                let row =
                    sakka_db::posts::row_from_fm("news", "articles", "relocated", &fm, &new, None);
                sakka_db::posts::relocate_in(&mut tx, "news", "articles", "addition-0", &row)
                    .await
                    .unwrap();
            } else {
                fs::write(&old, raw).unwrap();
                let row =
                    sakka_db::posts::row_from_fm("news", "articles", "addition-0", &fm, &old, None);
                sakka_db::posts::upsert_in(&mut tx, &row).await.unwrap();
            }
            tx.commit().await.unwrap();
        }
        Change::Withdraw => {
            let live =
                post_documents::get_document(&race.pool, &race.actor.reader(), &race.first.post_id)
                    .await
                    .unwrap()
                    .live_version
                    .unwrap();
            let op = sakka_db::publications::posts::enqueue_unpublish(
                &race.pool,
                race.actor.grant(),
                &race.first.post_id,
                live,
                &uuid::Uuid::new_v4().to_string(),
            )
            .await
            .unwrap();
            return Some(op.id);
        }
        Change::Bump => {
            sqlx::query("UPDATE public_build_state SET revision=revision+1 WHERE id=1")
                .execute(&race.pool)
                .await
                .unwrap();
        }
        Change::Theme => {
            let path = project.join("themes/vanilla-base/theme.toml");
            let text = fs::read_to_string(&path).unwrap();
            let changed = text.replace("default = \"comfy\"", "default = \"compact\"");
            assert_ne!(text, changed);
            fs::write(path, changed).unwrap();
        }
    }
    None
}

async fn veto(change: Change, late: bool) {
    let race = Race::new().await;
    race.add(0).await;
    let project = race.project.path();
    file_edits::publish(project, &race.pool, &race.actor, &race.first).await;
    let previous = race.site().path().to_owned();
    assert!(
        sakka_db::build_revision::public_pages_ready(&race.pool)
            .await
            .unwrap()
    );
    // Refusing this unrelated queued operation must preserve the baseline.
    let other = post_documents::create_document(
        &race.pool,
        race.actor.grant(),
        CreateDocumentRequest {
            mode: Default::default(),
            space: "news".into(),
            category: "articles".into(),
            slug: Some("selected".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: race.first.document.clone(),
        },
    )
    .await
    .unwrap();
    let (selected, _) = posts::captured(&race.pool, &race.actor, &other).await;
    race.add(10).await;
    let pause = race.pause("build-compile");
    let ticket = race.queue.start_tracked().unwrap();
    let third = race.first_two(pause).await;
    let mut resume = race.reached(third, 3).await;
    race.add(3).await;
    if late {
        let boundary = race.pause("build-before-public-guard");
        resume.send(()).unwrap();
        resume = race.reached(boundary, 3).await;
    }
    let pending = timeout(HANG_LIMIT, change_public_input(&race, change))
        .await
        .unwrap();
    // Send before unpausing: a regression that renders must leave a signal.
    let (mut pages, draw) = race.pause("build-pages");
    draw.send(()).unwrap();
    let fourth =
        (pending.is_some() || change == Change::Theme).then(|| race.pause("build-source-capture"));
    resume.send(()).unwrap();
    let drain = if let Some(fourth) = fourth {
        Some(race.reached(fourth, 4).await)
    } else {
        race.idle().await;
        None
    };
    if !late {
        assert!(
            matches!(pages.try_recv(), Err(oneshot::error::TryRecvError::Empty)),
            "third attempt rendered after {change:?}"
        );
    }
    assert_eq!(race.site().path(), previous, "{change:?}, late={late}");
    let failed = race.queue.operation(&ticket.id).unwrap();
    assert_eq!(failed.status, BuildStatus::Failed);
    assert_eq!(
        failed.error.as_deref(),
        Some("Build failed. Check the server logs.")
    );
    let refused = sakka_db::publications::get(&race.pool, &selected.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(refused.status, "failed");
    assert_eq!(
        refused.details.as_deref(),
        Some("Site build failed before activation. Check the server logs and publish again.")
    );
    let old = project.join("content/news/articles/addition-0.typ");
    match change {
        Change::Move => {
            assert!(!old.exists());
            assert!(
                fs::read_to_string(old.with_file_name("relocated.typ"))
                    .unwrap()
                    .contains("Admitted change")
            );
        }
        Change::Edit => assert!(fs::read_to_string(old).unwrap().contains("Admitted change")),
        _ => {}
    }
    if change == Change::Theme {
        drain.unwrap().send(()).unwrap();
        race.idle().await;
        assert_eq!((race.queue.requested(), race.queue.attempts()), (1, 4));
        let current = race.site();
        assert_ne!(current.path(), previous);
        assert_eq!(added_pages(&current), [true; 3]);
        let page = fs::read_to_string(
            current
                .path()
                .join("blogs/news/articles/addition-3/index.html"),
        )
        .unwrap();
        assert!(page.contains("data-density=\"compact\""));
        assert_eq!(race.status(&ticket.id), BuildStatus::Failed);
        assert_eq!(
            sakka_db::publications::get(&race.pool, &selected.id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "failed"
        );
        assert!(
            !current
                .path()
                .join("blogs/news/articles/selected/index.html")
                .exists()
        );
    } else if let Some(resume) = drain {
        assert!(
            !sakka_db::build_revision::public_pages_ready(&race.pool)
                .await
                .unwrap()
        );
        resume.send(()).unwrap();
        race.idle().await;
        assert!(
            sakka_db::build_revision::public_pages_ready(&race.pool)
                .await
                .unwrap()
        );
        assert_ne!(race.site().path(), previous);
        assert_eq!(
            file_edits::page(project, "entry").await.0,
            axum::http::StatusCode::NOT_FOUND
        );
        assert_eq!(
            sakka_db::publications::get(&race.pool, &pending.unwrap())
                .await
                .unwrap()
                .unwrap()
                .status,
            "succeeded"
        );
    }
    sakka_db::test_support::cleanup(race.pool).await;
}

#[tokio::test]
async fn non_additions_veto_the_third_capture() {
    for late in [false, true] {
        for change in [Change::Edit, Change::Move, Change::Bump] {
            veto(change, late).await;
        }
    }
}

#[tokio::test]
async fn withdrawal_keeps_public_pages_closed() {
    for late in [false, true] {
        veto(Change::Withdraw, late).await;
    }
}

#[tokio::test]
async fn theme_change_still_vetoes_reentry() {
    veto(Change::Theme, false).await;
}

#[tokio::test]
async fn repeated_theme_edits_stop_after_one_automatic_round() {
    let race = Race::new().await;
    race.add(0).await;
    let project = race.project.path();
    let manifest = project.join("themes/vanilla-base/theme.toml");
    let original = fs::read_to_string(&manifest).unwrap();
    let changed = original.replace("default = \"comfy\"", "default = \"compact\"");
    assert_ne!(original, changed);
    let first = race.pause("build-before-theme-recheck");
    let ticket = race.queue.start_tracked().unwrap();
    let mut resume = race.reached(first, 1).await;
    for attempt in 1..=6 {
        {
            let _writer = recovery::acquire(project, &race.pool).await.unwrap();
            fs::write(
                &manifest,
                if attempt % 2 == 0 {
                    &original
                } else {
                    &changed
                },
            )
            .unwrap();
        }
        if attempt == 4 {
            assert_eq!(race.status(&ticket.id), BuildStatus::Failed);
        }
        if attempt < 6 {
            let next = race.pause("build-before-theme-recheck");
            resume.send(()).unwrap();
            resume = race.reached(next, attempt + 1).await;
        }
    }
    resume.send(()).unwrap();
    race.idle().await;
    assert_eq!((race.queue.requested(), race.queue.attempts()), (1, 6));
    assert_eq!(race.status(&ticket.id), BuildStatus::Failed);
    sakka_db::test_support::cleanup(race.pool).await;
}

#[tokio::test]
async fn recovery_uses_the_activated_receipt() {
    let race = Race::new().await;
    let project = race.project.path();
    race.add(0).await;
    let (selected, overlay) = posts::captured(&race.pool, &race.actor, &race.first).await;
    let mut newer = race.first.document.clone();
    newer.body = "Unpublished later draft".into();
    let saved = post_documents::save_document(
        &race.pool,
        race.actor.grant(),
        &race.first.post_id,
        &race.first.draft_revision,
        newer,
        None,
    )
    .await
    .unwrap();
    let pause = race.pause("build-compile");
    let ticket = race.queue.start_tracked().unwrap();
    let third = race.first_two(pause).await;
    let boundary = race.conflict(third, 3, "build-before-public-guard").await;
    let resume = race.reached(boundary, 3).await;
    crate::mutation_store::test_support::fail_file_commits(&race.pool).await;
    resume.send(()).unwrap();
    race.idle().await;
    let failed = race.queue.operation(&ticket.id).unwrap();
    assert_eq!(failed.status, BuildStatus::Failed);
    assert_eq!(
        failed.error.as_deref(),
        Some("Build failed. Check the server logs.")
    );
    assert_eq!((race.queue.requested(), race.queue.attempts()), (1, 3));
    let site = race.site();
    assert_eq!(added_pages(&site), [true, true, false]);
    let active = site.path().file_name().unwrap().to_str().unwrap();
    let receipt = sakka_db::post_exports::get(&race.pool, active)
        .await
        .unwrap()
        .unwrap();
    assert!(!receipt.finalized);
    assert_eq!(receipt.overlay, overlay);
    let op = sakka_db::publications::get(&race.pool, &selected.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(op.generation.as_deref(), Some(active));
    assert_eq!(op.status, "building");
    assert!(!file_edits::path(project).exists());
    sqlx::query("INSERT INTO fs_http_parent VALUES (999)")
        .execute(&race.pool)
        .await
        .unwrap();
    let next = crate::publication::BuildGeneration::begin(&project.join("public")).unwrap();
    timeout(
        HANG_LIMIT,
        crate::builder::publications::reconcile(&race.pool, &next, project, &mut Vec::new()),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        sakka_db::post_exports::get(&race.pool, active)
            .await
            .unwrap()
            .unwrap()
            .finalized
    );
    let op = sakka_db::publications::get(&race.pool, &selected.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(op.status, "succeeded");
    assert_eq!(op.generation.as_deref(), Some(active));
    assert_eq!(
        fs::read_to_string(file_edits::path(project)).unwrap(),
        overlay.posts[0].envelope.raw()
    );
    let state = post_documents::get_document(&race.pool, &race.actor.reader(), &race.first.post_id)
        .await
        .unwrap();
    assert_eq!(state.document, saved.document);
    assert_eq!(
        state.published_revision.as_deref(),
        Some(race.first.draft_revision.as_str())
    );
    assert_eq!(race.status(&ticket.id), BuildStatus::Failed);
    sakka_db::test_support::cleanup(race.pool).await;
}
