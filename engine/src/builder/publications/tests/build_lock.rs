//! Race real admitted writers against a cold server build. The first page
//! boundary tells a rejected capture apart from a late activation failure.
use super::file_edits::{fixture, page, path, publish};
use crate::api::auth::credential_race_tests::install;
use crate::builder::{BuildQueue, BuildReport};
use crate::mutation_store::{gate_observe::counts, recovery, test_support};
use crate::publication::Snapshot;
use axum::http::StatusCode;
use sakka_content::content::source_envelope::SourceEnvelope;
use sakka_db::{Pool, test_support::HANG_LIMIT};
use std::{fs, path::Path, time::Duration};
use tokio::time::timeout;

async fn during_compile(
    project: &Path,
    pool: &Pool,
    attempts: u32,
    edit: impl Future<Output = ()>,
) -> BuildReport {
    let queue = BuildQueue::new(project.into(), project.join("public"), pool.clone());
    let (started, resume) = install("build-compile", &project.to_string_lossy());
    let mut build = tokio::spawn({
        let queue = queue.clone();
        async move { queue.build().await }
    });
    timeout(HANG_LIMIT, started).await.unwrap().unwrap();
    let progress = timeout(Duration::from_secs(1), async {
        let _writer = recovery::acquire(project, pool).await.unwrap();
        edit.await;
    })
    .await;
    let (pages, render) = install("build-pages", &project.to_string_lossy());
    resume.send(()).unwrap();
    tokio::select! {
        result = &mut build => panic!("build ended before rendering pages: {result:?}"),
        result = timeout(HANG_LIMIT, pages) => result.unwrap().unwrap(),
    }
    let first_render = queue.attempts();
    let pending = test_support::pending_journals(project);
    let held = counts(project).shared_held;
    render.send(()).unwrap();
    let report = timeout(HANG_LIMIT, build).await.unwrap().unwrap().unwrap();
    progress.expect("writer blocked during compilation");
    assert_eq!(first_render, attempts);
    assert_eq!(queue.attempts(), attempts);
    assert_eq!(pending, 0);
    assert!(held > 0);
    assert_eq!(counts(project), Default::default());
    report
}

async fn legacy(project: &Path, pool: &Pool, body: &str) {
    let file = project.join("content/news/articles/legacy.typ");
    let initial = !file.exists();
    fs::write(
        &file,
        format!("---\ntitle='Legacy'\ndate='2026-10-27'\n---\n{body}"),
    )
    .unwrap();
    // The index skips matching mtimes. Keep the first observation distinct
    // from an immediate rewrite, including on coarse filesystem clocks.
    if initial {
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_600_000_000))
            .unwrap();
    }
    sakka_db::posts::sync_from_dir(pool, &project.join("content"))
        .await
        .unwrap();
}

#[tokio::test]
async fn build_lock_retries_before_pages() {
    let (tmp, pool, actor, first) = fixture().await;
    let project = tmp.path();
    legacy(project, &pool, "Oldtext").await;
    sakka_db::publications::posts::enqueue_post(
        &pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    // Only the changed file can miss. The managed post includes virtual CSV data.
    let (mut mixed, pass) = install("build-counts", &format!("{}:1:1", project.display()));
    pass.send(()).unwrap();
    during_compile(project, &pool, 2, legacy(project, &pool, "Newtext")).await;
    mixed
        .try_recv()
        .expect("expected one cache hit and one miss");
    let (status, html) = page(project, "legacy").await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("Newtext") && !html.contains("Oldtext"));
    assert!(page(project, "entry").await.1.contains("CAPTURED"));
    assert!(
        fs::read_to_string(path(project))
            .unwrap()
            .contains("Body A")
    );
}

#[tokio::test]
async fn build_lock_theme_edit() {
    let (tmp, pool, _, _) = fixture().await;
    let project = tmp.path();
    legacy(project, &pool, "News").await;
    sqlx::query("INSERT INTO spaces(slug,name,space_type) VALUES('other','Other','blog')")
        .execute(&pool)
        .await
        .unwrap();
    fs::create_dir_all(project.join("content/other/articles")).unwrap();
    fs::copy(
        project.join("content/news/articles/legacy.typ"),
        project.join("content/other/articles/story.typ"),
    )
    .unwrap();
    sakka_db::theme_assignments::set(&pool, "space.news", "gone")
        .await
        .unwrap();
    let theme = project.join("themes/vanilla-base");
    let report = during_compile(project, &pool, 2, async {
        let manifest = theme.join("theme.toml");
        let text = fs::read_to_string(&manifest).unwrap();
        fs::write(
            manifest,
            text.replace("default = \"comfy\"", "default = \"compact\""),
        )
        .unwrap();
    })
    .await;
    assert!(report.theme_exclusions.iter().any(|e| e.theme == "gone"));
    let site = Snapshot::open(&project.join("public")).unwrap();
    for route in ["news/articles/legacy", "other/articles/story"] {
        let html =
            fs::read_to_string(site.path().join(format!("blogs/{route}/index.html"))).unwrap();
        assert!(html.contains("data-density=\"compact\""), "{route}");
    }
    drop(site);
    legacy(project, &pool, "Fresh").await;
    during_compile(project, &pool, 1, async {
        let template = theme.join("base.html");
        let text = fs::read_to_string(&template).unwrap();
        fs::write(
            template,
            text.replace("</head>", "<meta name='fresh-template'></head>"),
        )
        .unwrap();
        fs::write(theme.join("identity.css"), ".fresh-style { color: red; }").unwrap();
    })
    .await;
    let site = Snapshot::open(&project.join("public")).unwrap();
    assert!(page(project, "legacy").await.1.contains("fresh-template"));
    assert!(
        fs::read_to_string(site.path().join("static/style.css"))
            .unwrap()
            .contains(".fresh-style")
    );
}

#[tokio::test]
async fn build_lock_private_card_manifest_does_not_retry() {
    edit_space_card_manifest(false, 1).await;
}

#[tokio::test]
async fn build_lock_shared_card_manifest_retries() {
    edit_space_card_manifest(true, 2).await;
}

async fn edit_space_card_manifest(shared: bool, attempts: u32) {
    let (tmp, pool, _, _) = fixture().await;
    let project = tmp.path();
    legacy(project, &pool, "News").await;
    sqlx::query(
        "INSERT INTO spaces(slug,name,space_type,visibility) VALUES('secret','Secret','blog','private')",
    )
    .execute(&pool)
    .await
    .unwrap();
    fs::create_dir_all(project.join("content/secret/articles")).unwrap();
    fs::copy(
        project.join("content/news/articles/legacy.typ"),
        project.join("content/secret/articles/story.typ"),
    )
    .unwrap();
    let theme = project.join("themes/editorial");
    fs::create_dir(&theme).unwrap();
    let manifest = theme.join("theme.toml");
    let write = |style| {
        fs::write(
            &manifest,
            format!("name='Editorial'\ninherits='vanilla-base'\n[components.cards]\nimage_style='{style}'\n"),
        )
        .unwrap();
    };
    write("dominant");
    sakka_db::theme_assignments::set(&pool, "space.secret", "editorial")
        .await
        .unwrap();
    if shared {
        sakka_db::theme_assignments::set(&pool, "space.news", "editorial")
            .await
            .unwrap();
    }

    let report = during_compile(project, &pool, attempts, async { write("tint") }).await;
    assert!(report.theme_exclusions.is_empty());
    assert_eq!(page(project, "legacy").await.0, StatusCode::OK);
    let site = Snapshot::open(&project.join("public")).unwrap();
    assert!(!site.path().join("blogs/secret").exists());
}

#[tokio::test]
async fn build_lock_rollback() {
    let (tmp, pool, _, _) = fixture().await;
    let project = tmp.path();
    legacy(project, &pool, "News").await;
    let config = project.join("sakka.toml");
    let original = fs::read(&config).unwrap();
    let replacement = b"title='Uncommitted'\nbase_url='https://uncommitted.test'\n";
    during_compile(project, &pool, 1, async {
        test_support::leave_pending_settings(project, replacement);
        assert_eq!(fs::read(&config).unwrap(), replacement);
        assert_eq!(test_support::pending_journals(project), 1);
    })
    .await;
    assert_eq!(fs::read(config).unwrap(), original);
    let (status, html) = page(project, "legacy").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!html.contains("uncommitted.test"));
}

#[tokio::test]
async fn build_lock_withdrawal() {
    withdrawal("build-compile").await;
}

#[tokio::test]
async fn build_lock_cards_withdrawal() {
    withdrawal("build-cards").await;
}

#[tokio::test]
async fn build_lock_compression_withdrawal() {
    withdrawal("build-compress").await;
}

#[tokio::test]
async fn build_lock_reuses_navigation_and_refreshes_on_retry() {
    let (tmp, pool, actor, first) = fixture().await;
    let project = tmp.path();
    let post_template = project.join("themes/vanilla-base/post.html");
    let original = fs::read_to_string(&post_template).unwrap();
    let (body, end) = original.rsplit_once("{% endblock %}").unwrap();
    let marker = "{% for item in recent_posts %}<span>recent:{{ item.title }}</span>{% endfor %}";
    fs::write(
        post_template,
        format!("{body}{marker}{{% endblock %}}{end}"),
    )
    .unwrap();

    let archive = project.join("content/news/archive");
    fs::create_dir(&archive).unwrap();
    fs::write(
        archive.join("survivor.typ"),
        "---\ntitle='Survivor'\ndate='2026-10-28'\n---\nSurvivor body",
    )
    .unwrap();
    legacy(project, &pool, "News").await;
    publish(project, &pool, &actor, &first).await;
    let (status, before) = page(project, "legacy").await;
    assert_eq!(status, StatusCode::OK);
    assert!(before.contains("recent:Captured A"));
    let state = sakka_db::post_documents::get_document(&pool, &actor.reader(), &first.post_id)
        .await
        .unwrap();

    let output = project.join("public");
    let previous = Snapshot::open(&output).unwrap();
    let queue = BuildQueue::new(project.into(), output.clone(), pool.clone());
    let reuse_key = format!("{}:news", project.display());
    let (mut first_reuse, pass) = install("build-article-reuse", &reuse_key);
    pass.send(()).unwrap();
    let (cards, draw) = install("build-cards", &project.to_string_lossy());
    let build = tokio::spawn({
        let queue = queue.clone();
        async move { queue.build().await }
    });
    timeout(HANG_LIMIT, cards).await.unwrap().unwrap();
    let progress = timeout(Duration::from_secs(1), async {
        let _writer = recovery::acquire(project, &pool).await.unwrap();
        sakka_db::publications::posts::enqueue_unpublish(
            &pool,
            actor.grant(),
            &first.post_id,
            state.live_version.unwrap(),
            &uuid::Uuid::new_v4().to_string(),
        )
        .await
        .unwrap();
    })
    .await;
    let (mut retry_reuse, pass) = install("build-article-reuse", &reuse_key);
    pass.send(()).unwrap();
    let (retry, render) = install("build-pages", &project.to_string_lossy());
    draw.send(()).unwrap();
    if progress.is_ok() {
        timeout(HANG_LIMIT, retry).await.unwrap().unwrap();
        assert_eq!(Snapshot::open(&output).unwrap().path(), previous.path());
        render.send(()).unwrap();
    } else {
        drop(render);
    }
    timeout(HANG_LIMIT, build).await.unwrap().unwrap().unwrap();
    progress.expect("withdrawal blocked at build-cards");
    assert!(first_reuse.try_recv().is_ok());
    assert!(retry_reuse.try_recv().is_ok());
    assert_eq!(queue.attempts(), 2);
    assert_eq!(page(project, "entry").await.0, StatusCode::NOT_FOUND);
    let (status, after) = page(project, "legacy").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!after.contains("recent:Captured A"));
    assert!(after.contains("recent:Survivor"));
    assert_eq!(counts(project), Default::default());
}

async fn withdrawal(flow: &'static str) {
    let (tmp, pool, actor, first) = fixture().await;
    let project = tmp.path();
    publish(project, &pool, &actor, &first).await;
    let state = sakka_db::post_documents::get_document(&pool, &actor.reader(), &first.post_id)
        .await
        .unwrap();
    legacy(project, &pool, "News").await;
    assert_eq!(page(project, "entry").await.0, StatusCode::OK);
    let withdraw = async {
        let before = sakka_db::build_revision::read(&pool).await.unwrap();
        sakka_db::publications::posts::enqueue_unpublish(
            &pool,
            actor.grant(),
            &first.post_id,
            state.live_version.unwrap(),
            &uuid::Uuid::new_v4().to_string(),
        )
        .await
        .unwrap();
        assert!(sakka_db::build_revision::read(&pool).await.unwrap() > before);
    };
    if flow == "build-compile" {
        during_compile(project, &pool, 2, withdraw).await;
    } else {
        let output = project.join("public");
        let previous = Snapshot::open(&output).unwrap();
        let queue = BuildQueue::new(project.into(), output.clone(), pool.clone());
        let (started, resume) = install(flow, &project.to_string_lossy());
        let build = tokio::spawn({
            let queue = queue.clone();
            async move { queue.build().await }
        });
        timeout(HANG_LIMIT, started).await.unwrap().unwrap();
        let progress = timeout(Duration::from_secs(1), async {
            let _writer = recovery::acquire(project, &pool).await.unwrap();
            withdraw.await;
        })
        .await;
        let (retry, render) = install("build-pages", &project.to_string_lossy());
        resume.send(()).unwrap();
        if progress.is_ok() {
            timeout(HANG_LIMIT, retry).await.unwrap().unwrap();
            assert_eq!(Snapshot::open(&output).unwrap().path(), previous.path());
            render.send(()).unwrap();
        } else {
            drop(render);
        }
        timeout(HANG_LIMIT, build).await.unwrap().unwrap().unwrap();
        progress.unwrap_or_else(|_| panic!("withdrawal blocked at {flow}"));
        assert_eq!(queue.attempts(), 2);
        assert_eq!(counts(project), Default::default());
    }
    let source = SourceEnvelope::parse(fs::read_to_string(path(project)).unwrap()).unwrap();
    assert!(source.metadata().draft);
    assert_eq!(page(project, "entry").await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn build_lock_category_move() {
    let (tmp, pool, _, _) = fixture().await;
    let project = tmp.path();
    legacy(project, &pool, "Movedtext").await;
    let old = project.join("content/news/articles");
    let new = project.join("content/news/archive");
    during_compile(project, &pool, 2, async {
        fs::rename(old, new).unwrap();
        // The index carries both the managed draft and the public file.
        assert_eq!(
            sakka_db::posts::move_category_posts(&pool, "news", "articles", "news", "archive")
                .await
                .unwrap(),
            2
        );
    })
    .await;
    let site = Snapshot::open(&project.join("public")).unwrap();
    assert!(
        !site
            .path()
            .join("blogs/news/articles/legacy/index.html")
            .exists()
    );
    let moved: Vec<(String, bool)> = sqlx::query_as(
        "SELECT slug, draft FROM posts WHERE space='news' AND category='archive' ORDER BY slug",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        moved,
        vec![("entry".into(), true), ("legacy".into(), false)]
    );
    assert!(
        !site
            .path()
            .join("blogs/news/archive/entry/index.html")
            .exists()
    );
    let html =
        fs::read_to_string(site.path().join("blogs/news/archive/legacy/index.html")).unwrap();
    assert!(html.contains("Movedtext"));
}

#[tokio::test]
async fn build_lock_compile_error_keeps_published_generation() {
    let (tmp, pool, _, _) = fixture().await;
    let project = tmp.path();
    legacy(project, &pool, "Firsttext").await;
    let output = project.join("public");
    let queue = BuildQueue::new(project.into(), output.clone(), pool.clone());
    timeout(HANG_LIMIT, queue.build()).await.unwrap().unwrap();
    let before = Snapshot::open(&output).unwrap();
    legacy(project, &pool, "#no-such-function()").await;
    let error = timeout(HANG_LIMIT, queue.build())
        .await
        .unwrap()
        .unwrap_err();
    assert!(error.to_string().contains("Failed to compile"));
    assert_eq!(queue.attempts(), 2);
    assert_eq!(Snapshot::open(&output).unwrap().path(), before.path());
    assert!(page(project, "legacy").await.1.contains("Firsttext"));
    assert_eq!(counts(project), Default::default());
}

#[tokio::test]
async fn build_lock_retries_superseded_compile_error() {
    let (tmp, pool, actor, first) = fixture().await;
    let project = tmp.path();
    legacy(project, &pool, "#no-such-function()").await;
    let operation = sakka_db::publications::posts::enqueue_post(
        &pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    // Discard the partial cache from the failed attempt, including the valid post.
    let (mut cold, pass) = install("build-counts", &format!("{}:2:0", project.display()));
    pass.send(()).unwrap();
    during_compile(project, &pool, 2, async {
        let before = sakka_db::build_revision::read(&pool).await.unwrap();
        legacy(project, &pool, "Correctedtext").await;
        assert!(sakka_db::build_revision::read(&pool).await.unwrap() > before);
    })
    .await;
    cold.try_recv()
        .expect("expected both posts to compile on retry");
    assert_eq!(
        sakka_db::publications::get(&pool, &operation.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
    assert!(page(project, "legacy").await.1.contains("Correctedtext"));
    assert!(page(project, "entry").await.1.contains("CAPTURED CSV A"));
    assert!(
        fs::read_to_string(path(project))
            .unwrap()
            .contains("Body A")
    );
}

#[tokio::test]
async fn build_lock_empty_hooks_skip_read_admission() {
    let (tmp, pool, _, _) = fixture().await;
    let project = tmp.path();
    let queue = BuildQueue::new(project.into(), project.join("public"), pool.clone());
    // Warm the card cache so the progress limit measures admission, not rendering.
    timeout(HANG_LIMIT, queue.build()).await.unwrap().unwrap();
    let (cards, draw) = install("build-cards", &project.to_string_lossy());
    let (compress, finish) = install("build-compress", &project.to_string_lossy());
    let build = tokio::spawn(async move { queue.build().await });
    timeout(HANG_LIMIT, cards).await.unwrap().unwrap();
    let writer = timeout(Duration::from_secs(1), recovery::acquire(project, &pool))
        .await
        .unwrap()
        .unwrap();
    draw.send(()).unwrap();
    let progress = timeout(Duration::from_secs(1), compress).await;
    // Unblock both preparation and exclusive finalization even on timeout.
    drop(writer);
    drop(finish);
    timeout(HANG_LIMIT, build).await.unwrap().unwrap().unwrap();
    progress
        .expect("empty hooks waited for the project writer")
        .unwrap();
    assert_eq!(counts(project), Default::default());
}

#[tokio::test]
async fn build_lock_hook() {
    let (tmp, pool, _, _) = fixture().await;
    let project = tmp.path();
    legacy(project, &pool, "News").await;
    let output = project.join("public");
    let queue = BuildQueue::new(project.into(), output.clone(), pool.clone());
    timeout(HANG_LIMIT, queue.build()).await.unwrap().unwrap();
    let previous = Snapshot::open(&output).unwrap();
    let config = project.join("sakka.toml");
    let original = fs::read_to_string(&config).unwrap();
    let configure = |commands: &[&str]| {
        fs::write(
            &config,
            format!(
                "{original}\n[hooks]\npost_build = {}\n",
                serde_json::to_string(commands).unwrap()
            ),
        )
        .unwrap();
    };
    let probe = format!(
        "\"{}\" --build-hook ready release calls",
        crate::compiler_process::tests::support::probe_path().display()
    );
    #[cfg(windows)]
    let copy = r#"type fixture.txt > "%SAKKA_OUTPUT_DIR%\copy.txt""#;
    #[cfg(not(windows))]
    let copy = r#"cat fixture.txt > "$SAKKA_OUTPUT_DIR/copy.txt""#;
    configure(&[copy, &probe]);
    let input = project.join("fixture.txt");
    fs::write(&input, "old").unwrap();
    let (cards, draw) = install("build-cards", &project.to_string_lossy());
    let build = tokio::spawn({
        let queue = queue.clone();
        async move { queue.build().await }
    });
    timeout(HANG_LIMIT, cards).await.unwrap().unwrap();
    let updated = timeout(Duration::from_secs(1), async {
        let _writer = recovery::acquire(project, &pool).await.unwrap();
        fs::write(input, "committed").unwrap();
    })
    .await;
    draw.send(()).unwrap();
    timeout(HANG_LIMIT, async {
        while !project.join("ready").exists() {
            assert!(!build.is_finished(), "build ended before the hook");
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let writer = tokio::spawn({
        let project = project.to_owned();
        let pool = pool.clone();
        async move {
            let _writer = recovery::acquire(&project, &pool).await.unwrap();
            fs::read_to_string(project.join("calls")).unwrap()
        }
    });
    let gates = timeout(HANG_LIMIT, async {
        loop {
            let gates = counts(project);
            if gates.exclusive_waiting > 0 || writer.is_finished() {
                break gates;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let active = Snapshot::open(&output).unwrap();
    fs::write(project.join("release"), "go").unwrap();
    let calls = timeout(HANG_LIMIT, writer).await.unwrap().unwrap();
    timeout(HANG_LIMIT, build).await.unwrap().unwrap().unwrap();
    assert!(gates.shared_held > 0 && gates.exclusive_waiting > 0);
    assert_eq!(active.path(), previous.path());
    assert!(!active.path().join("copy.txt").exists());
    assert_eq!(calls.lines().collect::<Vec<_>>(), ["done"]);
    updated.expect("fixture writer blocked while drawing cards");
    let published = Snapshot::open(&output).unwrap();
    assert_eq!(
        fs::read_to_string(published.path().join("copy.txt")).unwrap(),
        "committed"
    );

    configure(&["exit 7"]);
    let error = timeout(HANG_LIMIT, queue.build())
        .await
        .unwrap()
        .unwrap_err();
    assert!(
        error.to_string().contains("post_build hook exited"),
        "{error}"
    );
    assert_eq!(Snapshot::open(&output).unwrap().path(), published.path());
    assert_eq!(counts(project), Default::default());
}
