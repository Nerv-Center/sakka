//! A post cover is written into `<img src>` and into a CSS `url('...')` in the
//! featured-posts ticker. The legacy post routes accept only the name of a
//! media file the writer may read, which keeps CSS syntax such as `:` out of
//! it. The post-document routes must refuse the same values: a cover that is
//! not in the media library, and one that holds the characters that end the
//! CSS string and start a declaration.
//!
//! Each test saves the cover through one write path as an author of the space
//! and asserts that the request is refused for the value (400, 404 or 422)
//! and that no stored document carries it. A cover from the media library is
//! accepted, and one the post already carries can be saved again after its
//! file is gone.

use super::support::{Actor, CATEGORY, SPACE, Site, create_body, refuses_value};
use crate::api::route_class_attacks::draft;
use axum::body::Body;
use axum::http::Method;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Covers no media file is named: a missing file, and one that ends a CSS
/// string and adds a declaration if it is stored as written.
const COVERS: [&str; 2] = ["missing.png", "x');a:b.png"];

fn save_body(revision: &Value, document: &Value) -> Value {
    json!({
        "expectedRevision": revision,
        "requestId": uuid::Uuid::new_v4().to_string(),
        "document": document,
    })
}

async fn create_plain(site: &Site, slug: &str) -> Value {
    site.seed(
        Actor::Author,
        Method::POST,
        &format!("/spaces/{SPACE}/post-documents"),
        create_body(slug, &draft("Cover")),
    )
    .await
}

/// Every stored post-document revision source that names one of [`COVERS`].
async fn stored_with_hostile_cover(site: &Site) -> Vec<String> {
    let rows: Vec<(String,)> =
        sqlx::query_as(sakka_db::sq("SELECT raw_post FROM post_document_revisions"))
            .fetch_all(&site.state.pool)
            .await
            .expect("post document revision sources");
    rows.into_iter()
        .map(|(raw,)| raw)
        .filter(|raw| COVERS.iter().any(|cover| raw.contains(cover)))
        .collect()
}

#[tokio::test]
async fn saving_a_post_document_refuses_a_cover_that_is_not_in_the_media_library() {
    let site = Site::build().await;
    let created = create_plain(&site, "cover-save").await;
    let id = created["postId"].as_str().expect("post id").to_owned();
    let uri = format!("/post-documents/{id}");
    let mut edited = created["document"].clone();
    edited["metadata"]["summary"] = json!("Edited");
    let saved = site
        .seed(
            Actor::Author,
            Method::PUT,
            &uri,
            save_body(&created["draftRevision"], &edited),
        )
        .await;

    for cover in COVERS {
        let mut document = saved["document"].clone();
        document["metadata"]["cover"] = json!(cover);
        let reply = site
            .call(
                Actor::Author,
                Method::PUT,
                &uri,
                Some(save_body(&saved["draftRevision"], &document)),
            )
            .await;
        assert!(
            refuses_value(reply.status),
            "{cover}: {} {}",
            reply.status,
            reply.text()
        );
    }
    let current = site.call(Actor::Author, Method::GET, &uri, None).await;
    assert!(
        current.json()["document"]["metadata"]["cover"].is_null(),
        "stored cover: {}",
        current.text()
    );
}

#[tokio::test]
async fn creating_a_post_document_refuses_a_cover_that_is_not_in_the_media_library() {
    let site = Site::build().await;
    for (index, cover) in COVERS.iter().enumerate() {
        let mut document = draft("Cover");
        document["metadata"]["cover"] = json!(cover);
        let reply = site
            .call(
                Actor::Author,
                Method::POST,
                &format!("/spaces/{SPACE}/post-documents"),
                Some(create_body(&format!("cover-create-{index}"), &document)),
            )
            .await;
        assert!(
            refuses_value(reply.status),
            "{cover}: {} {}",
            reply.status,
            reply.text()
        );
    }
    assert_eq!(stored_with_hostile_cover(&site).await, Vec::<String>::new());
}

#[tokio::test]
async fn the_first_save_of_a_post_file_refuses_a_cover_that_is_not_in_the_media_library() {
    let site = Site::build().await;
    let author: i64 = sqlx::query_scalar(sakka_db::sq("SELECT id FROM users WHERE username = $1"))
        .bind("oe-author")
        .fetch_one(&site.state.pool)
        .await
        .expect("author id");
    crate::api::rbac_http_test::seed_post_with_file(
        &site.state.pool,
        &site.state.project_dir,
        SPACE,
        CATEGORY,
        "cover-file",
        author,
        false,
        "public",
    )
    .await;
    let uri = format!("/spaces/{SPACE}/post-documents/resolve/{CATEGORY}/cover-file");
    let opened = site.call(Actor::Author, Method::GET, &uri, None).await;
    assert!(opened.status.is_success(), "open: {}", opened.text());
    let opened = opened.json();
    let first_save = |cover: Value| {
        let mut document = opened["document"].clone();
        document["metadata"]["cover"] = cover;
        json!({
            "requestId": uuid::Uuid::new_v4().to_string(),
            "draftSessionId": uuid::Uuid::new_v4().to_string(),
            "expectedSourceHash": opened["sourceHash"],
            "document": document,
        })
    };

    for cover in COVERS {
        let reply = site
            .call(
                Actor::Author,
                Method::POST,
                &uri,
                Some(first_save(json!(cover))),
            )
            .await;
        assert!(
            refuses_value(reply.status),
            "{cover}: {} {}",
            reply.status,
            reply.text()
        );
    }
    assert_eq!(stored_with_hostile_cover(&site).await, Vec::<String>::new());
    let plain = site
        .call(
            Actor::Author,
            Method::POST,
            &uri,
            Some(first_save(Value::Null)),
        )
        .await;
    assert!(
        plain.status.is_success(),
        "the same save without a cover: {}",
        plain.text()
    );
}

#[tokio::test]
async fn a_cover_from_the_media_library_is_kept_after_its_file_is_gone() {
    let site = Site::build().await;
    let cover = format!("{SPACE}/kept.png");
    let file = site.state.project_dir.join("media").join(&cover);
    std::fs::create_dir_all(file.parent().expect("space media folder")).expect("media folder");
    std::fs::write(&file, b"\x89PNG\r\n\x1a\n").expect("cover file");
    let created = create_plain(&site, "cover-kept").await;
    let uri = format!(
        "/post-documents/{}",
        created["postId"].as_str().expect("post id")
    );
    let mut document = created["document"].clone();
    document["metadata"]["cover"] = json!(cover);
    let saved = site
        .seed(
            Actor::Author,
            Method::PUT,
            &uri,
            save_body(&created["draftRevision"], &document),
        )
        .await;
    assert_eq!(saved["document"]["metadata"]["cover"], json!(cover));

    std::fs::remove_file(&file).expect("remove cover file");
    let mut edited = saved["document"].clone();
    edited["metadata"]["summary"] = json!("Edited after the file was removed");
    let again = site
        .seed(
            Actor::Author,
            Method::PUT,
            &uri,
            save_body(&saved["draftRevision"], &edited),
        )
        .await;
    assert_eq!(again["document"]["metadata"]["cover"], json!(cover));
}

#[tokio::test]
async fn importing_a_post_bundle_refuses_a_cover_that_is_not_in_the_media_library() {
    let site = Site::build().await;
    let created = create_plain(&site, "cover-export").await;
    let id = created["postId"].as_str().expect("post id").to_owned();
    let exported = site
        .call(
            Actor::Author,
            Method::GET,
            &format!("/post-documents/{id}/export?revision=1&format=bundle"),
            None,
        )
        .await;
    assert!(exported.status.is_success(), "export: {}", exported.text());
    let bundle = exported.json();

    for (index, cover) in COVERS.iter().enumerate() {
        let mut hostile = bundle.clone();
        for record in hostile["revisions"]
            .as_array_mut()
            .expect("bundle revisions")
        {
            let raw = record["rawPost"].as_str().expect("revision source");
            let with_cover = raw.replacen("---\n", &format!("---\ncover = \"{cover}\"\n"), 1);
            assert_ne!(
                with_cover, raw,
                "the revision source starts with frontmatter"
            );
            let hash: String = Sha256::digest(with_cover.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            record["sourceHash"] = json!(hash);
            record["rawPost"] = json!(with_cover);
        }
        let uri = format!(
            "/spaces/{SPACE}/post-documents/import?category={}&slug=cover-import-{index}&requestId={}&draftSessionId={}",
            CATEGORY,
            uuid::Uuid::new_v4(),
            uuid::Uuid::new_v4()
        );
        let reply = site
            .send(site.request(
                Actor::Author,
                Method::POST,
                &uri,
                "application/vnd.sakka.post-bundle+json",
                Body::from(hostile.to_string()),
            ))
            .await;
        assert!(
            refuses_value(reply.status),
            "{cover}: {} {}",
            reply.status,
            reply.text()
        );
    }
    assert_eq!(stored_with_hostile_cover(&site).await, Vec::<String>::new());
}
