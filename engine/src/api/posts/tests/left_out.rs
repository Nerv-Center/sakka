//! Stored spaces, categories and posts whose slug breaks the identifier rule
//! are left out of the site build; the rest of the site still builds, links
//! to them are dropped, and the build reports both.
use super::create_post_in_db;
use super::create_post_on_disk;
use super::slug_limits::{Author, LONG_SLUG_LEN, author, json};
use crate::builder::BuildReport;
use sakka_content::{
    identifier::InvalidAddress,
    navigation::{ContentKey, Destination, NavigationDraft, NavigationItem, SpaceSelector},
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

/// A published `news` header menu linking to the posts `kept` ("Kept story")
/// and `launch` ("Launch story"), built once so its export is written, then
/// with `launch` stored at a slug the build rejects. Returns the export's
/// bytes from that first build and the stored slug.
async fn menu_with_a_left_out_link(author: &Author) -> (Vec<u8>, String) {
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
    let (report, files) = build(author).await;
    assert!(report.exports_kept.is_empty());
    assert!(kept_page(&files).contains("Launch story"));
    let first_export =
        std::fs::read(project.join("content/news/_navigation.json")).expect("the menu is exported");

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
    (first_export, long)
}

#[tokio::test]
async fn a_published_menu_link_to_a_left_out_post_is_dropped_and_reported() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let (first_export, long) = menu_with_a_left_out_link(&author).await;
    let export = tmp.path().join("content/news/_navigation.json");

    let (report, files) = build(&author).await;
    let address = format!("news/general/{long}");
    assert_eq!(report.links_to_left_out, std::slice::from_ref(&address));
    assert_eq!(report.invalid_addresses, [too_long(&address)]);
    assert_eq!(report.exports_kept, ["news/_navigation.json"]);
    let html = kept_page(&files);
    assert!(html.contains("Kept story"), "the menu is drawn: {html}");
    assert!(
        !html.contains("Launch story"),
        "the link to the left-out post is dropped"
    );
    assert!(
        std::fs::read(&export).unwrap() == first_export,
        "the menu export keeps its previous version"
    );
}

#[tokio::test]
async fn publishing_a_menu_edit_keeps_its_export_while_a_link_target_is_left_out() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let (first_export, _) = menu_with_a_left_out_link(&author).await;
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
    assert!(
        std::fs::read(tmp.path().join("content/news/_navigation.json")).unwrap() == first_export,
        "the menu export keeps its previous version"
    );
    assert_eq!(report.exports_kept, ["news/_navigation.json"]);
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
    report.exports_kept = vec!["a/_navigation.json".into()];
    assert_eq!(
        report.left_out_summary().as_deref(),
        Some(
            "1 address left out of the site because its slug breaks the identifier rule: \
             a/b/one; 1 export file(s) kept at their previous version"
        )
    );
    report.invalid_addresses.clear();
    assert_eq!(
        report.left_out_summary().as_deref(),
        Some(
            "1 export file(s) kept at their previous version because they link to content \
             left out of the site: a/_navigation.json"
        )
    );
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
