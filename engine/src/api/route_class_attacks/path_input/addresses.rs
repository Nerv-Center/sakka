//! Device names as content addresses: an author names a category, or renames
//! one, after a Windows device; a site admin names a space or a page after
//! one; a post owner gives a post one. No system can publish a folder under
//! such a name to a Windows host, so the build refuses it, and one stored
//! name would stop every later build of the whole site.
//!
//! Each write asserts that the name is refused with 400 and "This name is
//! reserved", that no folder, file or database row carries a device name
//! afterwards and that a full site build still succeeds. Content stored
//! under such a name before writes refused it costs that content its page,
//! not the site its build.

use super::support::{
    DEVICE_NAMES, PUBLIC_SPACE, Reply, Site, device_named_entries, device_named_rows,
};
use crate::api::route_class_attacks::draft;
use axum::http::StatusCode;
use serde_json::json;

/// The name is refused for what it is.
fn assert_reserved(reply: &Reply, what: &str) {
    assert!(
        reply.status == StatusCode::BAD_REQUEST && reply.body.contains("This name is reserved"),
        "{what}: {} {}",
        reply.status,
        reply.body
    );
}

/// No folder, file or row carries a device name, and the site still builds.
async fn assert_no_device_name_and_the_site_builds(site: &Site) {
    let entries = device_named_entries(&site.project.join("content"));
    assert!(
        entries.is_empty(),
        "content folders or files named after a device: {entries:?}"
    );
    let rows = device_named_rows(&site.state.pool).await;
    assert!(rows.is_empty(), "rows named after a device: {rows:?}");
    if let Err(error) = site.builds().await {
        panic!("the site no longer builds: {error}");
    }
}

/// A site with the default theme that builds before any request.
async fn building_site() -> Site {
    let site = Site::open().await;
    site.install_default_theme();
    if let Err(error) = site.builds().await {
        panic!("the site builds before the request: {error}");
    }
    site
}

#[tokio::test]
async fn an_author_cannot_name_a_category_after_a_device() {
    let site = building_site().await;
    for name in DEVICE_NAMES {
        let reply = site
            .call(
                &site.author,
                "POST",
                &format!("/spaces/{PUBLIC_SPACE}/categories"),
                json!({ "name": name }),
            )
            .await;
        assert_reserved(&reply, &format!("category {name}"));
    }
    assert_no_device_name_and_the_site_builds(&site).await;
}

#[tokio::test]
async fn an_author_cannot_rename_a_category_after_a_device() {
    let site = building_site().await;
    let created = site
        .call(
            &site.author,
            "POST",
            &format!("/spaces/{PUBLIC_SPACE}/categories"),
            json!({ "name": "News" }),
        )
        .await;
    assert!(created.status.is_success(), "News is created: {created:?}");
    let reply = site
        .call(
            &site.author,
            "PUT",
            &format!("/spaces/{PUBLIC_SPACE}/categories/news"),
            json!({ "name": "Con" }),
        )
        .await;
    assert_reserved(&reply, "category renamed to Con");
    assert_no_device_name_and_the_site_builds(&site).await;
}

#[tokio::test]
async fn a_site_admin_cannot_name_a_space_after_a_device() {
    let site = building_site().await;
    let reply = site
        .call(&site.admin, "POST", "/spaces", json!({ "name": "Con" }))
        .await;
    assert_reserved(&reply, "space Con");
    assert_no_device_name_and_the_site_builds(&site).await;
}

#[tokio::test]
async fn a_post_owner_cannot_rename_a_post_after_a_device() {
    let site = building_site().await;
    let created = site
        .call(
            &site.author,
            "POST",
            &format!("/spaces/{PUBLIC_SPACE}/general/posts"),
            json!({ "title": "P", "slug": "p", "body": "Body", "draft": false }),
        )
        .await;
    assert!(created.status.is_success(), "p is created: {created:?}");
    let reply = site
        .call(
            &site.author,
            "PUT",
            &format!("/spaces/{PUBLIC_SPACE}/general/posts/p"),
            json!({ "slug": "con" }),
        )
        .await;
    assert_reserved(&reply, "post renamed to con");
    // Listed rather than tested with `exists`: on Windows a path whose last
    // part is `con.typ` names the console device whether or not a file is
    // there.
    let general = site
        .project
        .join("content")
        .join(PUBLIC_SPACE)
        .join("general");
    let names: Vec<String> = std::fs::read_dir(&general)
        .expect("category folder")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert!(
        !names
            .iter()
            .any(|name| name.eq_ignore_ascii_case("con.typ")),
        "content/{PUBLIC_SPACE}/general holds con.typ: {names:?}"
    );
    assert_no_device_name_and_the_site_builds(&site).await;
}

#[tokio::test]
async fn an_author_cannot_create_a_post_named_after_a_device() {
    let site = building_site().await;
    let posts = format!("/spaces/{PUBLIC_SPACE}/general/posts");
    for body in [
        json!({ "title": "P", "slug": "aux", "body": "Body" }),
        json!({ "title": "Aux", "body": "Body" }),
    ] {
        let reply = site.call(&site.author, "POST", &posts, body.clone()).await;
        assert_reserved(&reply, &format!("post {body}"));
    }
    let reply = create_document(&site, Some("con"), "Console").await;
    assert_reserved(&reply, "post document at con");
    assert_no_device_name_and_the_site_builds(&site).await;
}

/// A post whose address follows its title takes the next numbered address,
/// as it does when another post holds the first one: the writer typed a
/// title, and a save must not fail on it.
#[tokio::test]
async fn a_post_titled_after_a_device_gets_a_numbered_address() {
    let site = building_site().await;
    let reply = create_document(&site, None, "Con").await;
    assert!(
        reply.status.is_success(),
        "a post titled Con: {} {}",
        reply.status,
        reply.body
    );
    let stored: serde_json::Value = serde_json::from_str(&reply.body).expect("post document JSON");
    assert_eq!(stored["location"]["slug"], json!("con-2"));
    assert_no_device_name_and_the_site_builds(&site).await;
}

async fn create_document(site: &Site, slug: Option<&str>, title: &str) -> Reply {
    site.call(
        &site.author,
        "POST",
        &format!("/spaces/{PUBLIC_SPACE}/post-documents"),
        json!({
            "requestId": uuid::Uuid::new_v4().to_string(),
            "draftSessionId": uuid::Uuid::new_v4().to_string(),
            "category": "general",
            "slug": slug,
            "document": draft(title),
        }),
    )
    .await
}

#[tokio::test]
async fn a_site_admin_cannot_name_a_page_after_a_device() {
    let site = building_site().await;
    let reply = site
        .call(
            &site.admin,
            "POST",
            "/admin/pages",
            json!({ "slug": "prn", "title": "Printer", "template": "blank-sections" }),
        )
        .await;
    assert_reserved(&reply, "page prn");
    if let Err(error) = site.builds().await {
        panic!("the site no longer builds: {error}");
    }
}

#[tokio::test]
async fn a_space_admin_cannot_name_a_space_page_after_a_device() {
    let site = building_site().await;
    let reply = site
        .call(
            &site.admin,
            "POST",
            &format!("/spaces/{PUBLIC_SPACE}/pages"),
            json!({ "slug": "prn", "title": "Printer" }),
        )
        .await;
    assert_reserved(&reply, "space page prn");
}

/// The build writes each page to a folder named after it. A name it cannot
/// write would stop it for the whole site, so creating the page is refused.
/// Other than a post's, a page's address may hold any letter.
#[tokio::test]
async fn a_page_cannot_have_an_address_the_build_cannot_write() {
    let site = building_site().await;
    let create = async |slug: &str| {
        site.call(
            &site.admin,
            "POST",
            "/admin/pages",
            json!({ "slug": slug, "title": "Page", "template": "blank-block" }),
        )
        .await
    };
    let too_long = "w".repeat(256);
    for slug in [
        "what's-new?",
        "a:b",
        "a*b",
        "a%2fb",
        "a#b",
        "a\\b",
        "a\u{1}b",
        "end.",
        "..",
        &too_long,
    ] {
        let reply = create(slug).await;
        assert!(
            reply.status == StatusCode::BAD_REQUEST && reply.body.contains("Invalid page slug"),
            "{slug:?}: {} {}",
            reply.status,
            reply.body
        );
    }
    for slug in ["index.html", "404.html", "og-image.png", "index.html.gz"] {
        let reply = create(slug).await;
        assert!(
            reply.status == StatusCode::BAD_REQUEST && reply.body.contains("is reserved"),
            "{slug}: {} {}",
            reply.status,
            reply.body
        );
    }
    for slug in ["\u{fc}ber-uns", "v1.0", "what's-new"] {
        let reply = create(slug).await;
        assert!(
            reply.status.is_success(),
            "{slug}: {} {}",
            reply.status,
            reply.body
        );
    }
    if let Err(error) = site.builds().await {
        panic!("the site no longer builds: {error}");
    }
}

/// A category stored under a device name before writes refused it. Ordinary
/// Windows paths cannot name such a folder, so no site there holds one.
#[cfg(not(windows))]
#[tokio::test]
async fn a_stored_category_named_after_a_device_does_not_stop_the_build() {
    let site = building_site().await;
    sakka_db::categories::insert(
        &site.state.pool,
        &sakka_db::categories::CategoryRow {
            space: PUBLIC_SPACE.into(),
            slug: "con".into(),
            name: "Con".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .expect("category row");
    let folder = site.project.join("content").join(PUBLIC_SPACE).join("con");
    std::fs::create_dir_all(&folder).expect("category folder");
    std::fs::write(
        folder.join("p.typ"),
        "---\ntitle = \"P\"\ndate = \"2026-01-01\"\n---\nBody\n",
    )
    .expect("post source");
    if let Err(error) = site.builds().await {
        panic!("the stored category stops the build: {error}");
    }
}
