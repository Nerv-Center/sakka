//! Current route changes, retained identities and stale public-index rows stay distinct.
use super::*;

#[tokio::test]
async fn private_catalog_moves_tombstones_recreated_identity_and_reindex_preserve_metadata() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request("Original private", "article"))
        .await
        .unwrap();
    let location = PostLocation {
        space: "news".into(),
        category: "drafts".into(),
        slug: "moved".into(),
    };
    let moved = move_document(&p, a.grant(), &first.post_id, "1", location.clone())
        .await
        .unwrap();
    let inventory = rows(&p, &a, Some("news")).await.unwrap();
    assert_eq!(inventory.len(), 1);
    let ManagementPost::Managed(summary) = &inventory[0] else {
        panic!("expected current private metadata")
    };
    assert_eq!(summary.location, location);
    assert_eq!(summary.metadata.title, "Original private");
    tombstone_document(&p, a.grant(), &first.post_id, &moved.draft_revision)
        .await
        .unwrap();
    assert!(rows(&p, &a, None).await.unwrap().is_empty());
    let retained = list_retained_documents(&p, &a.reader()).await.unwrap();
    assert_eq!(retained.len(), 1);
    assert_eq!(retained[0].metadata.title, "Original private");
    let other = crate::users::create(&p, "catalog-new-owner", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, other, "news", "author")
        .await
        .unwrap();
    let other = crate::test_support::writer(&p, other).await;
    let mut request = request("Recreated private", "moved");
    request.category = "drafts".into();
    let recreated = create_document(&p, other.grant(), request).await.unwrap();
    assert_ne!(recreated.post_id, first.post_id);
    // A stale/disposable index can still contain a public route for the new active identity.
    sqlx::query(sq("UPDATE posts SET title='Public row',date='2026-01-01',draft=FALSE,visibility='public',author_id=$1,file_mtime=0 WHERE space='news' AND category='drafts' AND slug='moved'"))
        .bind(other.user_id).execute(&p).await.unwrap();
    assert_eq!(
        titles(rows(&p, &other, Some("news")).await.unwrap()),
        ["Recreated private"]
    );
    assert_eq!(
        titles(rows(&p, &a, Some("news")).await.unwrap()),
        ["Public row"]
    );
    let mut public = crate::posts::list_public(&p, 100, 0)
        .await
        .unwrap()
        .remove(0);
    public.title = "REINDEX MUST NOT REPLACE PRIVATE SOURCE".into();
    assert!(crate::posts::upsert(&p, &public).await.is_err());
    assert_eq!(
        titles(rows(&p, &other, Some("news")).await.unwrap()),
        ["Recreated private"]
    );
    sqlx::query("DELETE FROM posts").execute(&p).await.unwrap();
    assert_eq!(
        titles(rows(&p, &other, None).await.unwrap()),
        ["Recreated private"]
    );
    assert!(rows(&p, &a, None).await.unwrap().is_empty());
    assert_eq!(
        get_document(&p, &other.reader(), &recreated.post_id)
            .await
            .unwrap(),
        recreated
    );
    cleanup(p).await;
}
