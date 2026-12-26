//! Metadata cache integrity, atomicity and fresh-authority regressions.
use super::*;
use crate::post_documents::{CreateDocumentRequest, ManagementPost};
use crate::test_support::{cleanup, pool, reject_write};
mod lifecycle;
mod upgrade;

async fn fixture() -> (Pool, crate::test_support::TestWriter) {
    let p = pool().await;
    sqlx::query("INSERT INTO spaces(slug,name,visibility) VALUES('news','News','public'),('other','Other','private')").execute(&p).await.unwrap();
    let user = crate::users::create(&p, "catalog-owner", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, user, "news", "author")
        .await
        .unwrap();
    crate::permissions::set(&p, user, "other", "author")
        .await
        .unwrap();
    let actor = crate::test_support::writer(&p, user).await;
    (p, actor)
}
fn request(title: &str, slug: &str) -> CreateDocumentRequest {
    let raw =
        format!("---\ntitle = {title:?}\ndate = \"2026-10-27\"\ndraft = true\n---\nPRIVATE BODY");
    CreateDocumentRequest {
        mode: crate::post_documents::SaveMode {
            kind: crate::post_documents::SaveKind::Explicit,
            edit_session: None,
            schedule_version: None,
        },
        space: "news".into(),
        category: "general".into(),
        slug: Some(slug.into()),
        title_slug: None,
        request_id: uuid::Uuid::new_v4().to_string(),
        draft_session_id: uuid::Uuid::new_v4().to_string(),
        document: SourceEnvelope::parse(raw).unwrap().draft(),
    }
}
async fn rows(
    p: &Pool,
    a: &crate::test_support::TestWriter,
    space: Option<&str>,
) -> Result<Vec<ManagementPost>, DocumentError> {
    list_management_posts(p, &a.reader(), space, 100, 0).await
}
fn titles(rows: Vec<ManagementPost>) -> Vec<String> {
    rows.into_iter()
        .map(|row| match row {
            ManagementPost::Legacy { row, .. } => row.title,
            ManagementPost::Managed(p) => p.metadata.title,
        })
        .collect()
}

#[tokio::test]
async fn private_catalog_contains_only_metadata_and_is_atomic_with_source() {
    let (p, a) = fixture().await;
    let mut request = request("A", "article");
    request.document.body = "PRIVATE BODY SENTINEL\n".repeat(4096);
    use sakka_content::content::table_sources::*;
    let csv = canonicalize_rows(&[vec!["PRIVATE CSV SENTINEL".into()]]).unwrap();
    request.document.table_sources = vec![TableBindingV1 {
        version: 1,
        id: uuid::Uuid::new_v4().to_string(),
        connection_id: uuid::Uuid::new_v4().to_string(),
        connection_revision: "1".into(),
        resolution: BindingResolution::Unresolved,
        snapshot: TableSnapshotV1 {
            id: uuid::Uuid::new_v4().to_string(),
            csv_utf8: csv.csv_utf8,
            sha256: csv.sha256,
            fetched_at: "2026-10-27T00:00:00Z".into(),
        },
    }];
    let first = create_document(&p, a.grant(), request).await.unwrap();
    let json: String = sqlx::query_scalar("SELECT metadata_json FROM post_document_catalog")
        .fetch_one(&p)
        .await
        .unwrap();
    assert!(json.len() < 2048);
    assert!(!json.contains("PRIVATE BODY"));
    assert!(!json.contains("PRIVATE CSV"));
    let metadata: serde_json::Value = serde_json::from_str(&json).unwrap();
    for key in ["body", "frontmatter", "tableSources"] {
        assert!(metadata.get(key).is_none());
    }
    reject_write(&p, "post_document_catalog", "UPDATE").await;
    let mut changed = first.document.clone();
    changed.metadata.title = "B".into();
    assert!(
        save_document(&p, a.grant(), &first.post_id, "1", changed, None)
            .await
            .is_err()
    );
    assert_eq!(
        get_document(&p, &a.reader(), &first.post_id).await.unwrap(),
        first
    );
    assert_eq!(titles(rows(&p, &a, Some("news")).await.unwrap()), ["A"]);
    let revisions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_revisions")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(revisions, 1);
    cleanup(p).await;
}

#[tokio::test]
async fn private_catalog_corruption_and_stale_revision_fail_closed_then_backfill_repairs() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request("A", "article"))
        .await
        .unwrap();
    let mut changed = first.document.clone();
    changed.metadata.title = "B".into();
    save_document(&p, a.grant(), &first.post_id, "1", changed, None)
        .await
        .unwrap();
    let mut bad = first.document.metadata.clone();
    bad.title = "WRONG CACHE TITLE".into();
    sqlx::query(sq(
        "UPDATE post_document_catalog SET metadata_json=$1 WHERE post_id=$2",
    ))
    .bind(serde_json::to_string(&bad).unwrap())
    .bind(&first.post_id)
    .execute(&p)
    .await
    .unwrap();
    assert!(rows(&p, &a, Some("news")).await.is_err());
    assert_eq!(
        get_document(&p, &a.reader(), &first.post_id)
            .await
            .unwrap()
            .document
            .metadata
            .title,
        "B"
    );
    backfill(&p).await.unwrap();
    assert_eq!(titles(rows(&p, &a, Some("news")).await.unwrap()), ["B"]);
    sqlx::query(sq("UPDATE post_document_catalog SET revision=1,source_hash=(SELECT source_hash FROM post_document_revisions WHERE post_id=$1 AND revision=1) WHERE post_id=$2"))
        .bind(&first.post_id).bind(&first.post_id).execute(&p).await.unwrap();
    assert!(rows(&p, &a, Some("news")).await.is_err());
    backfill(&p).await.unwrap();
    sqlx::query("UPDATE post_document_catalog SET date_sort_seconds=123")
        .execute(&p)
        .await
        .unwrap();
    assert!(rows(&p, &a, Some("news")).await.is_err());
    backfill(&p).await.unwrap();
    assert!(
        sqlx::query("UPDATE post_document_catalog SET source_hash='wrong'")
            .execute(&p)
            .await
            .is_err()
    );
    sqlx::query("DELETE FROM post_document_catalog")
        .execute(&p)
        .await
        .unwrap();
    assert!(rows(&p, &a, Some("news")).await.is_err());
    backfill(&p).await.unwrap();
    backfill(&p).await.unwrap();
    assert_eq!(titles(rows(&p, &a, None).await.unwrap()), ["B"]);
    let revisions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_revisions")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(revisions, 2);
    cleanup(p).await;
}

#[tokio::test]
async fn private_catalog_requires_current_writer_owner_or_member_admin_and_scope() {
    let (p, a) = fixture().await;
    create_document(&p, a.grant(), request("Private news", "news-draft"))
        .await
        .unwrap();
    let mut other = request("Private other", "other-draft");
    other.space = "other".into();
    create_document(&p, a.grant(), other).await.unwrap();
    let editor = crate::users::create(&p, "catalog-editor", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, editor, "news", "editor")
        .await
        .unwrap();
    assert!(
        rows(&p, &crate::test_support::writer(&p, editor).await, None)
            .await
            .unwrap()
            .is_empty()
    );
    let admin = crate::users::create(&p, "catalog-admin", "test", crate::users::Role::Admin)
        .await
        .unwrap();
    let admin = crate::test_support::writer(&p, admin).await;
    assert!(rows(&p, &admin, None).await.unwrap().is_empty());
    crate::permissions::set(&p, admin.user_id, "news", "reader")
        .await
        .unwrap();
    assert!(rows(&p, &admin, None).await.unwrap().is_empty());
    crate::permissions::set(&p, admin.user_id, "news", "author")
        .await
        .unwrap();
    assert_eq!(
        titles(rows(&p, &admin, None).await.unwrap()),
        ["Private news"]
    );
    assert!(rows(&p, &admin, Some("other")).await.unwrap().is_empty());
    crate::permissions::set(&p, a.user_id, "news", "reader")
        .await
        .unwrap();
    assert!(rows(&p, &a, Some("news")).await.unwrap().is_empty());
    assert_eq!(titles(rows(&p, &a, None).await.unwrap()), ["Private other"]);
    sqlx::query(sq("UPDATE users SET role='user' WHERE id=$1"))
        .bind(admin.user_id)
        .execute(&p)
        .await
        .unwrap();
    assert!(rows(&p, &admin, None).await.unwrap().is_empty());
    cleanup(p).await;
}

#[tokio::test]
async fn private_catalog_preserves_authored_content_type_and_default_without_source_rewrite() {
    let (p, a) = fixture().await;
    let mut typed_request = request("Typed title", "typed");
    let raw = "---\ntitle = \"Typed title\"\ndate = \"2026-10-27\"\ndraft = true\ntype = \"field-notes\" # retained\n---\nBody";
    typed_request.document = SourceEnvelope::parse(raw.into()).unwrap().draft();
    let first = create_document(&p, a.grant(), typed_request).await.unwrap();
    let mut changed = first.document.clone();
    changed.body.push_str(" updated");
    let saved = save_document(&p, a.grant(), &first.post_id, "1", changed, None)
        .await
        .unwrap();
    assert!(
        saved
            .document
            .frontmatter
            .raw
            .contains("type = \"field-notes\" # retained")
    );
    sqlx::query("DELETE FROM post_document_catalog")
        .execute(&p)
        .await
        .unwrap();
    backfill(&p).await.unwrap();
    let inventory = rows(&p, &a, Some("news")).await.unwrap();
    let ManagementPost::Managed(summary) = &inventory[0] else {
        panic!("expected private typed row")
    };
    assert_eq!(summary.content_type, "field-notes");
    assert_eq!(
        get_document(&p, &a.reader(), &first.post_id).await.unwrap(),
        saved
    );
    let default = create_document(&p, a.grant(), request("Default title", "default"))
        .await
        .unwrap();
    let value: String = sqlx::query_scalar(sq(
        "SELECT content_type FROM post_document_catalog WHERE post_id=$1",
    ))
    .bind(&default.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(value, "post");
    cleanup(p).await;
}
