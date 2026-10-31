use super::*;
use sakka_content::{page_document::PageDocument, sidebar_document::SidebarTarget};

fn draft(title: &str, target: &str) -> SidebarDraft {
    SidebarDraft {
        title: title.into(),
        document: PageDocument {
            theme: Some("news".into()),
            ..Default::default()
        },
        targets: vec![SidebarTarget::Space {
            slug: target.into(),
        }],
    }
}

#[tokio::test]
async fn sidebar_assignments_reserve_drafts_live_and_pending_snapshots() {
    let pool = crate::test_support::pool().await;
    create(&pool, "links", &draft("Links", "news"))
        .await
        .unwrap();
    assert!(
        create(&pool, "duplicate", &draft("Duplicate", "news"))
            .await
            .is_err()
    );
    assert!(get(&pool, "duplicate").await.unwrap().is_none());
    assert!(list_published(&pool).await.unwrap().is_empty());
    let op = crate::test_support::enqueue_sidebar(&pool, "links", 0, "sidebar-request")
        .await
        .unwrap()
        .unwrap();
    save_state(&pool, "links", &draft("Next", "works"), 0)
        .await
        .unwrap()
        .unwrap();
    assert!(
        create(&pool, "other", &draft("Other", "news"))
            .await
            .is_err()
    );
    crate::publications::start(&pool, &op.id, "generation")
        .await
        .unwrap();
    crate::publications::succeed(&pool, &op.id).await.unwrap();
    assert_eq!(list_published(&pool).await.unwrap()[0].draft.title, "Links");
    assert_eq!(
        get(&pool, "links").await.unwrap().unwrap().draft.title,
        "Next"
    );
    assert!(
        create(&pool, "other", &draft("Other", "news"))
            .await
            .is_err()
    );
    assert!(
        create(&pool, "other", &draft("Other", "works"))
            .await
            .is_err()
    );
    let op = crate::test_support::enqueue_sidebar(&pool, "links", 1, "sidebar-next")
        .await
        .unwrap()
        .unwrap();
    crate::publications::start(&pool, &op.id, "next-generation")
        .await
        .unwrap();
    crate::publications::succeed(&pool, &op.id).await.unwrap();
    create(&pool, "other", &draft("Other", "news"))
        .await
        .unwrap();
    assert!(
        save_state(&pool, "links", &draft("Stale", "unused"), 0)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn failed_sidebar_publication_releases_only_pending_assignments() {
    let pool = crate::test_support::pool().await;
    create(&pool, "links", &draft("Links", "news"))
        .await
        .unwrap();
    let op = crate::test_support::enqueue_sidebar(&pool, "links", 0, "pending")
        .await
        .unwrap()
        .unwrap();
    save_state(&pool, "links", &draft("Next", "works"), 0)
        .await
        .unwrap();
    crate::publications::terminal(&pool, &op.id, "interrupted", "Try again.")
        .await
        .unwrap();
    create(&pool, "other", &draft("Other", "news"))
        .await
        .unwrap();
    assert!(list_published(&pool).await.unwrap().is_empty());
}
