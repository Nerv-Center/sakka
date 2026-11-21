use super::*;
use crate::test_support::{enqueue_page, enqueue_sidebar};
use sakka_content::content::space_visibility::SpaceVisibility;
use sakka_content::page_document::{PageDocument, PageDraft};

fn draft(title: &str) -> PageDraft {
    PageDraft {
        title: title.into(),
        document: PageDocument::default(),
        in_nav: false,
        nav_order: 0,
    }
}

#[tokio::test]
async fn requeue_returns_only_a_building_operation_to_the_queue() {
    use crate::post_documents::{self, CreateDocumentRequest, SaveMode};
    use sakka_content::content::source_envelope::SourceEnvelope;

    let pool = crate::test_support::pool().await;
    crate::test_support::seed(&pool).await;
    let actor = crate::test_support::writer(
        &pool,
        crate::users::create(&pool, "author", "test", crate::users::Role::User)
            .await
            .unwrap(),
    )
    .await;
    crate::permissions::set(&pool, actor.user_id, "game", "author")
        .await
        .unwrap();
    let first = post_documents::create_document(
        &pool,
        actor.grant(),
        CreateDocumentRequest {
            space: "game".into(),
            category: "articles".into(),
            slug: Some("entry".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            mode: SaveMode::default(),
            document: SourceEnvelope::parse(
                "---\ntitle='Entry'\ndate='2026-10-27'\ndraft=true\n---\nBody".into(),
            )
            .unwrap()
            .draft(),
        },
    )
    .await
    .unwrap();
    let op = posts::enqueue_post(
        &pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    start(&pool, &op.id, "g1").await.unwrap();
    requeue(&pool, &op.id).await.unwrap();
    let queued = get(&pool, &op.id).await.unwrap().unwrap();
    assert_eq!(queued.status, "queued");
    assert_eq!(queued.generation, None);
    start(&pool, &op.id, "g2").await.unwrap();
    assert_eq!(
        get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .generation
            .as_deref(),
        Some("g2")
    );
    terminal(&pool, &op.id, "failed", "Build failed.")
        .await
        .unwrap();
    requeue(&pool, &op.id).await.unwrap();
    let failed = get(&pool, &op.id).await.unwrap().unwrap();
    assert_eq!(failed.status, "failed");
    assert_eq!(failed.details.as_deref(), Some("Build failed."));
    assert_eq!(failed.generation.as_deref(), Some("g2"));
    crate::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn contextual_sidebar_requires_detachment_before_page_reassignment() {
    use sakka_content::sidebar_document::{SidebarDraft, SidebarTarget};
    let pool = crate::test_support::pool().await;
    crate::test_support::seed(&pool).await;
    let mut page = draft("Release");
    page.document.space = Some("game".into());
    crate::page_drafts::create(&pool, "release", &page, "blank-sections")
        .await
        .unwrap();
    let op = enqueue_page(&pool, "release", 0, "page-a")
        .await
        .unwrap()
        .unwrap();
    start(&pool, &op.id, "a").await.unwrap();
    succeed(&pool, &op.id).await.unwrap();
    let mut sidebar = SidebarDraft {
        title: "Links".into(),
        document: serde_json::from_value(
            serde_json::json!({"version":3,"theme":"vanilla-base","sections":[
                {"id":"links","name":"Links","type":"buttons","items":[
                    {"label":"Home","target":{"kind":"portal","scope":{"kind":"this_space"}}}
                ]}
            ]}),
        )
        .unwrap(),
        targets: vec![SidebarTarget::Page {
            slug: "release".into(),
        }],
    };
    crate::sidebars::create(&pool, "links", &sidebar)
        .await
        .unwrap();
    let pending = enqueue_sidebar(&pool, "links", 0, "sidebar-a")
        .await
        .unwrap()
        .unwrap();
    page.document.space = Some("other".into());
    crate::page_drafts::save(&pool, "release", &page, 0)
        .await
        .unwrap();
    assert!(
        enqueue_page(&pool, "release", 1, "blocked-pending")
            .await
            .is_err()
    );
    start(&pool, &pending.id, "sidebar-a").await.unwrap();
    succeed(&pool, &pending.id).await.unwrap();
    assert!(
        enqueue_page(&pool, "release", 1, "blocked-live")
            .await
            .is_err()
    );
    sidebar.targets.clear();
    crate::sidebars::save_state(&pool, "links", &sidebar, 0)
        .await
        .unwrap()
        .unwrap();
    // Saving a detachment does not remove the still-published sidebar.
    assert!(
        enqueue_page(&pool, "release", 1, "blocked-draft")
            .await
            .is_err()
    );
    let op = enqueue_sidebar(&pool, "links", 1, "detach")
        .await
        .unwrap()
        .unwrap();
    start(&pool, &op.id, "detach").await.unwrap();
    succeed(&pool, &op.id).await.unwrap();
    let op = enqueue_page(&pool, "release", 1, "page-b")
        .await
        .unwrap()
        .unwrap();
    sidebar.targets.push(SidebarTarget::Page {
        slug: "release".into(),
    });
    crate::sidebars::save_state(&pool, "links", &sidebar, 1)
        .await
        .unwrap()
        .unwrap();
    // The reverse admission order must not capture the old owner either.
    assert!(
        enqueue_sidebar(&pool, "links", 2, "blocked-reverse")
            .await
            .is_err()
    );
    start(&pool, &op.id, "b").await.unwrap();
    succeed(&pool, &op.id).await.unwrap();
    let op = enqueue_sidebar(&pool, "links", 2, "sidebar-b")
        .await
        .unwrap()
        .unwrap();
    start(&pool, &op.id, "sidebar-b").await.unwrap();
    succeed(&pool, &op.id).await.unwrap();
    let mut old = crate::spaces::get(&pool, "game").await.unwrap().unwrap();
    old.visibility = SpaceVisibility::Private;
    crate::spaces::update(&pool, "game", &old).await.unwrap();
    let mut current = crate::spaces::get(&pool, "other").await.unwrap().unwrap();
    current.visibility = SpaceVisibility::Private;
    assert!(
        crate::spaces::update(&pool, "other", &current)
            .await
            .is_err()
    );
    crate::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn sidebar_assigned_page_uses_published_space_not_newer_draft() {
    use sakka_content::sidebar_document::{SidebarDraft, SidebarTarget};
    let pool = crate::test_support::pool().await;
    crate::test_support::seed(&pool).await;
    let mut page = draft("Release");
    page.document.space = Some("game".into());
    crate::page_drafts::create(&pool, "release", &page, "blank-sections")
        .await
        .unwrap();
    let op = enqueue_page(&pool, "release", 0, "release-page")
        .await
        .unwrap()
        .unwrap();
    start(&pool, &op.id, "release-generation").await.unwrap();
    succeed(&pool, &op.id).await.unwrap();
    // Unpublished removal of the owner must not change a public sidebar's links.
    page.document.space = None;
    crate::page_drafts::save(&pool, "release", &page, 0)
        .await
        .unwrap();
    let sidebar = SidebarDraft {
        title: "Links".into(),
        document: serde_json::from_value(
            serde_json::json!({"version":3,"theme":"vanilla-base","sections":[
                {"id":"links","name":"Links","type":"buttons","items":[
                    {"label":"Home","target":{"kind":"portal","scope":{"kind":"this_space"}}}
                ]}
            ]}),
        )
        .unwrap(),
        targets: vec![SidebarTarget::Page {
            slug: "release".into(),
        }],
    };
    crate::sidebars::create(&pool, "links", &sidebar)
        .await
        .unwrap();
    let op = enqueue_sidebar(&pool, "links", 0, "release-sidebar")
        .await
        .unwrap()
        .unwrap();
    start(&pool, &op.id, "sidebar-generation").await.unwrap();
    succeed(&pool, &op.id).await.unwrap();
    assert_eq!(
        crate::sidebars::list_published(&pool).await.unwrap().len(),
        1
    );
    crate::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn accepted_snapshot_is_immutable_and_only_finalization_publishes() {
    let pool = crate::test_support::pool().await;
    crate::page_drafts::create(&pool, "game", &draft("Requested"), "blank-sections")
        .await
        .unwrap();
    let op = enqueue_page(&pool, "game", 0, "request-a")
        .await
        .unwrap()
        .unwrap();
    assert!(!crate::pages::delete(&pool, "game").await.unwrap());
    assert!(crate::pages::list_full(&pool).await.unwrap().is_empty());
    crate::page_drafts::save(&pool, "game", &draft("Later edit"), 0)
        .await
        .unwrap();
    assert_eq!(
        enqueue_page(&pool, "game", 0, "request-a")
            .await
            .unwrap()
            .unwrap()
            .id,
        op.id
    );
    assert!(
        enqueue_page(&pool, "game", 1, "request-b")
            .await
            .unwrap()
            .is_none()
    );
    start(&pool, &op.id, "generation-a").await.unwrap();
    assert!(crate::pages::list_full(&pool).await.unwrap().is_empty());
    succeed(&pool, &op.id).await.unwrap();
    let state = crate::page_drafts::get(&pool, "game")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(state.published_revision, Some(0));
    assert_eq!(state.revision, 1);
    assert_eq!(state.draft.title, "Later edit");
    assert_eq!(
        crate::pages::list_full(&pool).await.unwrap()[0].title,
        "Requested"
    );
    assert_eq!(
        get(&pool, &op.id).await.unwrap().unwrap().status,
        "succeeded"
    );
    // Lost acknowledgements remain idempotent even after completion.
    assert_eq!(
        enqueue_page(&pool, "game", 0, "request-a")
            .await
            .unwrap()
            .unwrap()
            .id,
        op.id
    );
}

#[tokio::test]
async fn requests_cannot_reuse_ids_for_other_resources_or_revisions() {
    let pool = crate::test_support::pool().await;
    for slug in ["one", "two"] {
        crate::page_drafts::create(&pool, slug, &draft(slug), "blank-sections")
            .await
            .unwrap();
    }
    let op = enqueue_page(&pool, "one", 0, "same-id")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        enqueue_page(&pool, "one", 0, "other-id")
            .await
            .unwrap()
            .unwrap()
            .id,
        op.id
    );
    assert!(
        enqueue_page(&pool, "two", 0, "same-id")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        enqueue_page(&pool, "one", 99, "same-id")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        enqueue_page(&pool, "missing", 0, "new-id")
            .await
            .unwrap()
            .is_none()
    );
    terminal(&pool, &op.id, "failed", "Build failed.")
        .await
        .unwrap();
    assert!(crate::pages::list_full(&pool).await.unwrap().is_empty());
}
