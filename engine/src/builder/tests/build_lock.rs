//! Exercises configuration consistency through the server build and publication path.

use crate::api::auth::credential_race_tests::install;
use crate::builder::BuildQueue;
use crate::publication::Snapshot;
use sakka_db::test_support::HANG_LIMIT;
use std::fs;
use tempfile::TempDir;
use tokio::time::timeout;

const OLD_CONFIG: &str = r#"
title = "Test"
base_url = "https://old.test/"
default_theme = "vanilla-base"

[analytics]
provider = "custom"
site_id = "fixture"
script_url = "https://metrics.test/old.js"
"#;

const NEW_CONFIG: &str = r#"
title = "Test"
base_url = "https://new.test/"
default_theme = "vanilla-base"
"#;

const MALFORMED_ANALYTICS: &str = r#"
[analytics]
provider = "custom"
site_id = 123
script_url = "https://metrics.test/invalid.js"
"#;

fn published_post(snapshot: &Snapshot) -> String {
    fs::read_to_string(snapshot.path().join("blogs/news/articles/entry/index.html")).unwrap()
}

#[tokio::test]
async fn build_lock_one_config() {
    let tmp = TempDir::new().unwrap();
    let project = tmp.path();
    let config_file = project.join("sakka.toml");
    fs::write(&config_file, OLD_CONFIG).unwrap();
    crate::commands::restore_default_theme(project).unwrap();
    let child_theme = project.join("themes/editorial");
    fs::create_dir_all(&child_theme).unwrap();
    fs::write(
        child_theme.join("theme.toml"),
        "name = 'Editorial'\ninherits = 'vanilla-base'\n",
    )
    .unwrap();
    fs::write(
        child_theme.join("identity.css"),
        ".db-theme-fixture { color: red; }\n",
    )
    .unwrap();
    let dir = project.join("content/news/articles");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("entry.typ"),
        "---\ntitle = 'Article'\ndate = '2026-01-01'\n---\n= Cold compile",
    )
    .unwrap();

    let pool = sakka_db::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug, name, space_type) VALUES ('news', 'News', 'blog')")
        .execute(&pool)
        .await
        .unwrap();
    sakka_db::settings::set(&pool, sakka_db::settings::SITE_DEFAULT_THEME, "editorial")
        .await
        .unwrap();
    let output = project.join("public");
    let queue = BuildQueue::new(project.to_path_buf(), output.clone(), pool.clone());
    let (started, resume) = install("build-compile", &project.to_string_lossy());
    let building_queue = queue.clone();
    let building = tokio::spawn(async move { building_queue.build().await });
    timeout(HANG_LIMIT, started).await.unwrap().unwrap();
    let edit = timeout(std::time::Duration::from_secs(1), async {
        let _writer = crate::mutation_store::recovery::acquire(project, &pool)
            .await
            .unwrap();
        fs::write(&config_file, NEW_CONFIG).unwrap();
    })
    .await;
    resume.send(()).unwrap();
    timeout(HANG_LIMIT, building)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    edit.expect("config writer blocked during compilation");
    let first = Snapshot::open(&output).unwrap();
    let html = published_post(&first);
    assert!(
        html.contains("https://old.test/static/reader.js?v="),
        "the first build lost the asset version for its original reader URL"
    );
    assert!(html.contains("https://old.test/static/page-controls.css?v="));
    assert!(!html.contains("https://new.test"));
    assert!(html.contains("https://old.test/static/style.css"));
    let css = fs::read_to_string(first.path().join("static/style.css")).unwrap();
    assert!(css.contains(".db-theme-fixture"));
    assert_eq!(
        html.contains("https://metrics.test/old.js"),
        cfg!(feature = "analytics")
    );
    drop(first);

    queue.build().await.unwrap();
    let html = published_post(&Snapshot::open(&output).unwrap());
    assert!(html.contains("https://new.test/static/reader.js?v="));
    assert!(html.contains("https://new.test/static/page-controls.css?v="));
    assert!(!html.contains("https://old.test"));
    assert!(!html.contains("https://metrics.test"));

    fs::write(&config_file, format!("{NEW_CONFIG}{MALFORMED_ANALYTICS}")).unwrap();
    queue.build().await.unwrap();
    let html = published_post(&Snapshot::open(&output).unwrap());
    assert!(html.contains("https://new.test/static/reader.js?v="));
    assert!(!html.contains("https://metrics.test"));
}
