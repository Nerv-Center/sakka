use super::*;
use sakka_content::page_document::{PageDocument, PageDraft};
use sakka_db::publications::Operation;

mod additions;
mod authorless;
mod build_lock;
mod commits;
mod failed_starts;
mod file_edits;
mod owned;
mod posts;
mod record_moves;
mod refused_schedules;
mod released;
mod retry;
mod unpublish;

async fn request(pool: &sakka_db::Pool) -> Operation {
    let draft = PageDraft {
        title: "Requested".into(),
        document: PageDocument::default(),
        in_nav: false,
        nav_order: 0,
    };
    sakka_db::page_drafts::create(pool, "game", &draft, "blank-sections")
        .await
        .unwrap();
    sakka_db::test_support::enqueue_page(pool, "game", 0, "request")
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn restart_after_activation_finalizes_before_next_build_reads() {
    let tmp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let op = request(&pool).await;
    let output = tmp.path().join("public");
    let generation = BuildGeneration::begin(&output).unwrap();
    publications::start(&pool, &op.id, generation.id())
        .await
        .unwrap();
    std::fs::write(generation.path().join("index.html"), "Requested").unwrap();
    generation.publish().unwrap();
    assert!(sakka_db::pages::list_full(&pool).await.unwrap().is_empty());
    let next = BuildGeneration::begin(&output).unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    assert_eq!(
        sakka_db::pages::list_full(&pool).await.unwrap()[0].title,
        "Requested"
    );
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
}

#[tokio::test]
async fn restart_before_activation_preserves_published_snapshot_and_queued_work() {
    let tmp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let op = request(&pool).await;
    let output = tmp.path().join("public");
    let generation = BuildGeneration::begin(&output).unwrap();
    reconcile(&pool, &generation, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "queued"
    );
    publications::start(&pool, &op.id, generation.id())
        .await
        .unwrap();
    std::fs::write(generation.path().join("index.html"), "Incomplete").unwrap();
    drop(generation);
    let next = BuildGeneration::begin(&output).unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    assert!(sakka_db::pages::list_full(&pool).await.unwrap().is_empty());
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "interrupted"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn reconcile_reads_the_active_manifest_off_the_runtime_thread() {
    let tmp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let op = request(&pool).await;
    let output = tmp.path().join("public");
    let generation = BuildGeneration::begin(&output).unwrap();
    publications::start(&pool, &op.id, generation.id())
        .await
        .unwrap();
    std::fs::write(generation.path().join("index.html"), "Requested").unwrap();
    generation.publish().unwrap();
    let next = BuildGeneration::begin(&output).unwrap();
    let manifest = std::fs::canonicalize(&output)
        .unwrap()
        .join(".sakka-public/current.json");
    let contents = std::fs::read(&manifest).unwrap();
    let request = {
        let (pool, project) = (pool.clone(), tmp.path().to_path_buf());
        async move { reconcile(&pool, &next, &project, &mut Vec::new()).await }
    };
    crate::test_fifo::assert_reads_off_runtime(&manifest, &contents, request)
        .await
        .unwrap();
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
}

async fn portal_request(
    pool: &sakka_db::Pool,
    css: &str,
    expected: i64,
    request: &str,
) -> Operation {
    let draft = sakka_content::space_portal::SpacePortalDraft {
        document: PageDocument {
            css: css.into(),
            ..Default::default()
        },
    };
    let saved = sakka_db::test_support::space_write(pool, "news")
        .await
        .save_portal(&draft, expected)
        .await
        .unwrap()
        .unwrap();
    sakka_db::test_support::space_write(pool, "news")
        .await
        .enqueue_portal_publication(saved.revision, request)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn portal_restart_finalizes_export_only_for_the_activated_revision() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tmp.path().join("content/news")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    sqlx::query("INSERT INTO spaces (slug,name) VALUES ('news','News')")
        .execute(&pool)
        .await
        .unwrap();
    let op = portal_request(&pool, "& {color:red}", 0, "portal-a").await;
    let later = sakka_content::space_portal::SpacePortalDraft {
        document: PageDocument {
            css: "& {color:blue}".into(),
            ..Default::default()
        },
    };
    sakka_db::test_support::space_write(&pool, "news")
        .await
        .save_portal(&later, 1)
        .await
        .unwrap()
        .unwrap();
    let output = tmp.path().join("public");
    let generation = BuildGeneration::begin(&output).unwrap();
    publications::start(&pool, &op.id, generation.id())
        .await
        .unwrap();
    std::fs::write(generation.path().join("index.html"), "Published").unwrap();
    generation.publish().unwrap();
    let next = BuildGeneration::begin(&output).unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    let exported: PageDocument = serde_json::from_str(
        &std::fs::read_to_string(tmp.path().join("content/news/_portal.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(exported.css, "& {color:red}");
    assert_eq!(
        sakka_db::space_portals::list_published(&pool)
            .await
            .unwrap()[0]
            .revision,
        1
    );
    assert_eq!(
        sakka_db::space_portals::get(&pool, "news")
            .await
            .unwrap()
            .unwrap()
            .draft
            .document
            .css,
        "& {color:blue}"
    );
    drop(next);
    let interrupted = portal_request(&pool, "& {color:green}", 2, "portal-b").await;
    let stage = BuildGeneration::begin(&output).unwrap();
    publications::start(&pool, &interrupted.id, stage.id())
        .await
        .unwrap();
    drop(stage);
    let next = BuildGeneration::begin(&output).unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    let exported: PageDocument = serde_json::from_str(
        &std::fs::read_to_string(tmp.path().join("content/news/_portal.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(exported.css, "& {color:red}");
    assert_eq!(
        publications::get(&pool, &interrupted.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "interrupted"
    );
}

#[tokio::test]
async fn portal_export_failure_after_activation_is_retried_without_promoting_later_draft() {
    let tmp = tempfile::tempdir().unwrap();
    let owner = tmp.path().join("content/news");
    std::fs::create_dir_all(owner.join("_portal.json")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    sqlx::query("INSERT INTO spaces (slug,name) VALUES ('news','News')")
        .execute(&pool)
        .await
        .unwrap();
    let op = portal_request(&pool, "& {color:red}", 0, "export-failure").await;
    let generation = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    publications::start(&pool, &op.id, generation.id())
        .await
        .unwrap();
    std::fs::write(generation.path().join("index.html"), "Published").unwrap();
    generation.publish().unwrap();
    let next = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    assert!(
        reconcile(&pool, &next, tmp.path(), &mut Vec::new())
            .await
            .is_err()
    );
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "building"
    );
    assert!(
        sakka_db::space_portals::list_published(&pool)
            .await
            .unwrap()
            .is_empty()
    );
    std::fs::remove_dir(owner.join("_portal.json")).unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
    assert_eq!(
        sakka_db::space_portals::list_published(&pool)
            .await
            .unwrap()[0]
            .revision,
        1
    );
    assert!(owner.join("_portal.json").is_file());
}
