//! Stored spaces, categories and posts whose slug breaks the identifier rule
//! are left out of the site build; the rest of the site still builds, links
//! to them are dropped, and the build reports both.
use super::create_post_in_db;
use super::create_post_on_disk;
use super::slug_limits::{Author, LONG_SLUG_LEN, author, json};
use crate::builder::BuildReport;
use sakka_content::{
    identifier::InvalidAddress,
    navigation::{
        ContentKey, Destination, NavigationDraft, NavigationItem, SpaceSelector,
        identity::{ContentKind, NavigationExport},
    },
};
use sakka_db::content_references::{self as references, ReferenceState};
use tempfile::TempDir;

/// Build the site and list every file written to the public snapshot.
async fn build(author: &Author) -> (BuildReport, Vec<String>) {
    let report = author
        .state
        .build_queue
        .build()
        .await
        .expect("the site builds");
    let site =
        crate::publication::Snapshot::open(&author.state.project_dir.join("public")).unwrap();
    let files = walkdir::WalkDir::new(site.path())
        .into_iter()
        .map(|entry| entry.unwrap().path().to_string_lossy().replace('\\', "/"))
        .collect();
    (report, files)
}

fn too_long(address: &str) -> InvalidAddress {
    InvalidAddress {
        address: address.into(),
        reason: "slug must be at most 96 characters".into(),
    }
}

/// The page of the post the menu keeps linking to, from a build's files.
fn kept_page(files: &[String]) -> String {
    let page = files
        .iter()
        .find(|file| file.ends_with("/general/kept/index.html"))
        .unwrap_or_else(|| panic!("the other post is published: {files:?}"));
    std::fs::read_to_string(page).unwrap()
}

/// The `news` menu export in the content tree.
fn menu_export(project: &std::path::Path) -> NavigationExport {
    serde_json::from_slice(
        &std::fs::read(project.join("content/news/_navigation.json"))
            .expect("the menu is exported"),
    )
    .unwrap()
}

/// The labels of a menu's header items, in order.
fn header_labels(draft: &NavigationDraft) -> Vec<&str> {
    draft.menus["header"]
        .iter()
        .map(|item| item.label.as_str())
        .collect()
}

/// A published `news` header menu linking to the posts `kept` ("Kept story")
/// and `launch` ("Launch story"), built once so its export is written, then
/// with `launch` stored at a slug the build rejects. Returns the stored slug.
async fn menu_with_a_left_out_link(author: &Author) -> String {
    let project = author.state.project_dir.clone();
    crate::commands::restore_default_theme(&project).unwrap();
    for slug in ["kept", "launch"] {
        create_post_on_disk(&project, "news", "general", slug);
        create_post_in_db(&author.state.pool, "news", "general", slug, author.id).await;
    }
    references::backfill(&author.state.pool).await.unwrap();
    let key = |slug: &str| {
        let pool = author.state.pool.clone();
        let slug = slug.to_owned();
        async move {
            let key: ContentKey = references::owned(
                &pool,
                "post",
                "news",
                "general",
                &slug,
                ReferenceState::Active,
            )
            .await
            .unwrap()
            .expect("the post has a reference")
            .key
            .try_into()
            .unwrap();
            key
        }
    };
    let item = |id: &str, label: &str, key: ContentKey| NavigationItem {
        id: id.into(),
        label: label.into(),
        target: Destination::Post {
            scope: SpaceSelector::ThisSpace {},
            key,
        },
        section_id: None,
        new_tab: false,
        icon: None,
    };
    let draft = NavigationDraft {
        menus: [(
            "header".into(),
            vec![
                item("kept", "Kept story", key("kept").await),
                item("launch", "Launch story", key("launch").await),
            ],
        )]
        .into(),
        ..Default::default()
    };
    let json = serde_json::to_string(&draft).unwrap();
    sqlx::query(sakka_db::sq(
        "INSERT INTO space_navigation(space_slug,draft_json,revision,published_json,published_revision) VALUES('news',$1,1,$1,1)",
    ))
    .bind(&json)
    .execute(&author.state.pool)
    .await
    .unwrap();

    // The first build exports the menu while every link target is published.
    let (_, files) = build(author).await;
    assert!(kept_page(&files).contains("Launch story"));
    assert_eq!(
        header_labels(&menu_export(&project).navigation.draft),
        ["Kept story", "Launch story"]
    );

    // The linked post is then stored with a slug the build rejects, as rows
    // written before the slug limit are. A rename keeps its reference key.
    let long = "a".repeat(LONG_SLUG_LEN);
    for query in [
        "UPDATE posts SET slug=$1 WHERE space='news' AND category='general' AND slug='launch'",
        "UPDATE content_references SET slug=$1 WHERE kind='post' AND category='general' AND slug='launch'",
    ] {
        sqlx::query(sakka_db::sq(query))
            .bind(&long)
            .execute(&author.state.pool)
            .await
            .unwrap();
    }
    let general = project.join("content/news/general");
    std::fs::rename(
        general.join("launch.typ"),
        general.join(format!("{long}.typ")),
    )
    .unwrap();
    long
}

/// Whether an export carries the stored address of the post at `slug`.
fn carries_post(export: &NavigationExport, slug: &str) -> bool {
    export
        .references
        .iter()
        .any(|reference| reference.kind == ContentKind::Post && reference.slug == slug)
}

#[tokio::test]
async fn a_published_menu_link_to_a_left_out_post_is_dropped_and_reported() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let long = menu_with_a_left_out_link(&author).await;

    let (report, files) = build(&author).await;
    let address = format!("news/general/{long}");
    assert_eq!(report.links_to_left_out, std::slice::from_ref(&address));
    assert_eq!(report.invalid_addresses, [too_long(&address)]);
    let html = kept_page(&files);
    assert!(html.contains("Kept story"), "the menu is drawn: {html}");
    assert!(
        !html.contains("Launch story"),
        "the link to the left-out post is dropped"
    );
    let export = menu_export(tmp.path());
    assert_eq!(
        header_labels(&export.navigation.draft),
        ["Kept story", "Launch story"],
        "the menu is exported as published"
    );
    assert!(
        carries_post(&export, &long),
        "the export names the left-out post at its stored address: {:?}",
        export.references
    );
}

/// A menu edit published while a link target is left out is exported, and a
/// fresh database restored from the content tree gets that edit back with the
/// link to the left-out post.
#[tokio::test]
async fn a_menu_edit_published_while_a_link_target_is_left_out_is_exported_and_restored() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let long = menu_with_a_left_out_link(&author).await;
    let admin = author.admin().await;
    let (status, body) = admin
        .send(
            "GET",
            "/spaces/news/navigation/editor",
            serde_json::Value::Null,
        )
        .await;
    assert_eq!(status, axum::http::StatusCode::OK, "{body}");
    let editor = json(&body);
    let mut draft = editor["draft"].clone();
    assert_eq!(draft["menus"]["header"][0]["label"], "Kept story");
    draft["menus"]["header"][0]["label"] = "Kept story renamed".into();
    let (status, body) = admin
        .send(
            "PUT",
            "/spaces/news/navigation/editor",
            serde_json::json!({"draft": draft, "expected_revision": editor["revision"]}),
        )
        .await;
    assert_eq!(status, axum::http::StatusCode::OK, "save: {body}");
    let saved = json(&body);
    let (status, body) = admin
        .send(
            "POST",
            "/spaces/news/navigation/publish",
            serde_json::json!({
                "expected_revision": saved["revision"],
                "request_id": uuid::Uuid::new_v4().to_string(),
            }),
        )
        .await;
    assert_eq!(status, axum::http::StatusCode::ACCEPTED, "publish: {body}");

    let (report, files) = build(&author).await;
    let html = kept_page(&files);
    assert!(
        html.contains("Kept story renamed"),
        "the published edit is drawn: {html}"
    );
    assert!(
        !html.contains("Launch story"),
        "the link to the left-out post is still dropped"
    );
    assert_eq!(
        report.links_to_left_out,
        [format!("news/general/{long}")],
        "{report:?}"
    );
    let export = menu_export(tmp.path());
    assert_eq!(
        header_labels(&export.navigation.draft),
        ["Kept story renamed", "Launch story"],
        "the published edit is exported"
    );
    assert!(carries_post(&export, &long), "{:?}", export.references);

    // A fresh database, filled from the content tree as on a first start.
    // The fixture's _space.toml names no visibility, so the space is made
    // public as it is in the site's database.
    let content = tmp.path().join("content");
    let pool = sakka_db::test_support::pool().await;
    sakka_db::spaces::ingest_from_filesystem(&pool, &content)
        .await
        .unwrap();
    sqlx::query("UPDATE spaces SET visibility='public' WHERE slug='news'")
        .execute(&pool)
        .await
        .unwrap();
    sakka_db::posts::sync_from_dir(&pool, &content)
        .await
        .unwrap();
    let snapshots = sakka_content::content::graph::ContentGraph::read_owned_exports(
        &content,
        &["news".to_owned()],
    )
    .expect("the exports read back");
    sakka_db::space_exports::restore::restore(&pool, &snapshots)
        .await
        .expect("the exports restore");
    let restored: String =
        sqlx::query_scalar("SELECT published_json FROM space_navigation WHERE space_slug='news'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let restored: NavigationDraft = serde_json::from_str(&restored).unwrap();
    assert_eq!(
        header_labels(&restored),
        ["Kept story renamed", "Launch story"],
        "the restored menu is the published one"
    );
}

#[tokio::test]
async fn a_stored_category_and_space_the_build_rejects_are_left_out() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let long_category = "c".repeat(LONG_SLUG_LEN);
    let long_space = "s".repeat(LONG_SLUG_LEN);
    sqlx::query(sakka_db::sq(
        "INSERT INTO categories(space,slug,name) VALUES('news',$1,'Long')",
    ))
    .bind(&long_category)
    .execute(&author.state.pool)
    .await
    .unwrap();
    sqlx::query(sakka_db::sq(
        "INSERT INTO spaces(slug,name,visibility) VALUES($1,'Long','public')",
    ))
    .bind(&long_space)
    .execute(&author.state.pool)
    .await
    .unwrap();
    std::fs::create_dir_all(tmp.path().join("content").join(&long_space)).unwrap();
    std::fs::write(
        tmp.path()
            .join("content")
            .join(&long_space)
            .join("_space.toml"),
        "name = \"Long\"\nspace_type = \"blog\"\n",
    )
    .unwrap();
    for (space, category, slug) in [
        ("news", "general", "kept"),
        ("news", long_category.as_str(), "inside"),
        (long_space.as_str(), "general", "elsewhere"),
    ] {
        create_post_on_disk(tmp.path(), space, category, slug);
        create_post_in_db(&author.state.pool, space, category, slug, author.id).await;
    }

    let (report, files) = build(&author).await;
    let mut addresses: Vec<_> = report
        .invalid_addresses
        .iter()
        .map(|a| a.address.clone())
        .collect();
    addresses.sort();
    assert_eq!(
        addresses,
        [format!("news/{long_category}"), long_space.clone()]
    );
    assert!(
        files
            .iter()
            .any(|file| file.ends_with("/general/kept/index.html")),
        "the rest of the site is published: {files:?}"
    );
    for file in &files {
        assert!(
            !file.contains(&long_category) && !file.contains(&long_space),
            "left-out content has no page: {file}"
        );
        for slug in ["inside", "elsewhere"] {
            assert!(!file.contains(&format!("/{slug}/")), "{file}");
        }
    }
}

#[test]
fn the_left_out_summary_names_the_first_addresses_and_counts_the_rest() {
    let mut report = BuildReport::default();
    assert_eq!(report.left_out_summary(), None);
    report.invalid_addresses = ["a/b/one", "a/b/two", "a/b/three", "a/four", "five"]
        .into_iter()
        .map(too_long)
        .collect();
    assert_eq!(
        report.left_out_summary().as_deref(),
        Some(
            "5 addresses left out of the site because their slug breaks the identifier rule: \
             a/b/one, a/b/two, a/b/three (and 2 more)"
        )
    );
    report.links_to_left_out = vec!["a/b/one".into()];
    assert_eq!(
        report.left_out_summary().as_deref(),
        Some(
            "5 addresses left out of the site because their slug breaks the identifier rule: \
             a/b/one, a/b/two, a/b/three (and 2 more); 1 linked address removed from menus \
             and pages"
        )
    );
    report.invalid_addresses.truncate(1);
    report.links_to_left_out.clear();
    assert_eq!(
        report.left_out_summary().as_deref(),
        Some("1 address left out of the site because its slug breaks the identifier rule: a/b/one")
    );
    report.invalid_addresses.clear();
    assert_eq!(report.left_out_summary(), None);
}

#[test]
fn the_left_out_summary_reports_links_removed_with_nothing_else_left_out() {
    let report = BuildReport {
        links_to_left_out: vec!["a/b/one".into(), "a".into()],
        ..Default::default()
    };
    assert_eq!(
        report.left_out_summary().as_deref(),
        Some("2 linked addresses removed from menus and pages")
    );
}
