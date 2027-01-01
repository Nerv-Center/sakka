//! The public build renders the home from the published home Portal, or from
//! the legacy home sections setting while the row has no published version.
use super::*;
use crate::publication::Snapshot;
use sakka_content::home_portal::HomePortalDraft;
use sakka_content::page_document::{ManagedSnippet, PageDocument};
use serde_json::json;

fn project(config: &str) -> TempDir {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        format!("title = \"Test\"\nbase_url = \"https://example.com\"\n{config}"),
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    fs::create_dir_all(tmp.path().join("content")).unwrap();
    tmp
}

fn text(title: &str, body: &str) -> String {
    json!([{"type": "text", "title": title, "body": body}]).to_string()
}

async fn set_sections(pool: &sakka_db::Pool, value: &str) {
    sakka_db::settings::set(pool, sakka_db::settings::HOME_SECTIONS, value)
        .await
        .unwrap();
}

/// Build through the publication queue and read the active home.
async fn built_home(project: &Path, pool: &sakka_db::Pool) -> String {
    crate::builder::BuildQueue::new(project.into(), project.join("public"), pool.clone())
        .build()
        .await
        .unwrap();
    let snapshot = Snapshot::open(&project.join("public")).unwrap();
    fs::read_to_string(snapshot.path().join("index.html")).unwrap()
}

#[tokio::test]
async fn the_home_builds_from_the_setting_until_the_home_portal_is_published() {
    let tmp = project("");
    let pool = sakka_db::test_support::pool().await;
    let value = text("Welcome", "Before the move");
    set_sections(&pool, &value).await;

    let html = built_home(tmp.path(), &pool).await;

    assert!(html.contains("<h2>Welcome</h2>"));
    assert!(html.contains("Before the move"));
    assert!(html.contains(r#"<div id="home-portal" class="section-page">"#));
    assert!(html.contains(r#"data-scope="homepage""#));
    assert!(html.contains(r#" class="page-home""#));
    assert!(sakka_db::home_portal::get(&pool).await.unwrap().is_none());
    assert_eq!(
        sakka_db::settings::get(&pool, sakka_db::settings::HOME_SECTIONS)
            .await
            .unwrap(),
        Some(value)
    );
}

#[tokio::test]
async fn the_home_builds_from_the_published_home_portal_after_the_move() {
    let tmp = project("");
    let pool = sakka_db::test_support::pool().await;
    set_sections(&pool, &text("Welcome", "Before the move")).await;

    assert!(
        sakka_db::home_portal::migrate_home_sections(&pool)
            .await
            .unwrap()
            .is_some()
    );
    set_sections(&pool, &text("Stale", "Setting after the move")).await;

    let html = built_home(tmp.path(), &pool).await;

    assert!(html.contains("Before the move"));
    assert!(!html.contains("Setting after the move"));
}

#[tokio::test]
async fn a_saved_draft_leaves_the_home_and_publishing_rebuilds_it() {
    let tmp = project("");
    let pool = sakka_db::test_support::pool().await;
    set_sections(&pool, &text("Published", "Published text")).await;
    sakka_db::home_portal::migrate_home_sections(&pool)
        .await
        .unwrap();

    let first = built_home(tmp.path(), &pool).await;
    assert!(first.contains("Published text"));

    let draft = HomePortalDraft {
        document: serde_json::from_value(json!({
            "version": 3,
            "sections": [{"id":"intro","name":"Intro","type":"text","body":"Draft text"}]
        }))
        .unwrap(),
    };
    let mut writer = sakka_db::test_support::rule_writer(&pool).await;
    let saved = writer.save_home_portal(&draft, 1).await.unwrap();
    writer.commit().await.unwrap();
    let second = built_home(tmp.path(), &pool).await;
    assert_eq!(saved.unwrap().revision, 2);
    assert!(second.contains("Published text"));
    assert!(!second.contains("Draft text"));

    let mut writer = sakka_db::test_support::rule_writer(&pool).await;
    let op = writer
        .enqueue_home_portal_publication(2, "home-publish")
        .await
        .unwrap()
        .unwrap();
    writer.commit().await.unwrap();
    let third = built_home(tmp.path(), &pool).await;
    assert!(third.contains("Draft text"));
    assert!(!third.contains("Published text"));

    assert_eq!(
        sakka_db::publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
    assert_eq!(
        sakka_db::home_portal::published(&pool)
            .await
            .unwrap()
            .unwrap()
            .revision,
        2
    );
}

#[test]
fn the_home_script_file_follows_allow_custom_js() {
    let snippets: Vec<ManagedSnippet> = serde_json::from_value(json!([{
        "id":"home-script",
        "name":"Home script",
        "type":"js",
        "code":"document.body.dataset.home = 'ready';",
        "enabled":true,
        "placement":"pages"
    }]))
    .unwrap();
    let home: PageDocument = serde_json::from_value(json!({
        "version":3,
        "script":"home-script",
        "script_enabled":true,
        "sections":[{"id":"intro","name":"Intro","type":"text","body":"Hi"}]
    }))
    .unwrap();
    for allowed in [true, false] {
        let tmp = project(&format!("[security]\nallow_custom_js = {allowed}\n"));
        let out = tmp.path().join("output");
        crate::builder::render::render_with_portals(
            tmp.path(),
            &out,
            false,
            sakka_content::config::SiteConfig::load(tmp.path()).unwrap(),
            "",
            &home,
            &[],
            None,
            false,
            None,
            &Default::default(),
            &crate::media_read::NoMediaRows,
            Default::default(),
            None,
            &snippets,
            None,
            None,
        )
        .unwrap();
        let html = fs::read_to_string(out.join("index.html")).unwrap();
        assert!(html.contains(r#"<section id="home-portal-section-intro""#));
        assert_eq!(
            html.contains(
                r#"<script src="https://example.com/static/home-portal.js" defer></script>"#
            ),
            allowed
        );
        assert_eq!(out.join("static/home-portal.js").is_file(), allowed);
        if allowed {
            assert!(
                fs::read_to_string(out.join("static/home-portal.js"))
                    .unwrap()
                    .contains("document.body.dataset.home = 'ready';")
            );
        }
    }
}
