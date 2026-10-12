use super::*;
use sakka_content::page_document::PageDocument;

fn draft(title: &str) -> PageDraft {
    PageDraft {
        title: title.into(),
        document: PageDocument::default(),
        in_nav: true,
        nav_order: 3,
    }
}

#[tokio::test]
async fn draft_is_private_until_publish_and_stale_save_cannot_overwrite() {
    let pool = crate::init_in_memory().await.unwrap();
    create(&pool, "game", &draft("First"), "blank-sections")
        .await
        .unwrap();
    assert!(crate::pages::list_full(&pool).await.unwrap().is_empty());
    assert!(save(&pool, "game", &draft("Draft"), 0).await.unwrap());
    assert!(!save(&pool, "game", &draft("Stale"), 0).await.unwrap());
    let state = get(&pool, "game").await.unwrap().unwrap();
    assert_eq!(state.revision, 1);
    assert_eq!(state.draft.title, "Draft");
    assert!(promote(&pool, "game", 0).await.unwrap().is_none());
    let previous = promote(&pool, "game", 1).await.unwrap().unwrap();
    assert!(previous.published_json.is_none());
    let published = crate::pages::list_full(&pool).await.unwrap();
    assert_eq!(published[0].title, "Draft");
    assert!(published[0].in_nav);
    save(&pool, "game", &draft("Unpublished"), 1).await.unwrap();
    assert_eq!(
        crate::pages::list_full(&pool).await.unwrap()[0].title,
        "Draft"
    );
    assert_eq!(list_published(&pool).await.unwrap()[0].draft.title, "Draft");
}

#[tokio::test]
async fn failed_build_rollback_preserves_previous_snapshot_and_new_draft() {
    let pool = crate::init_in_memory().await.unwrap();
    create(&pool, "game", &draft("Published"), "blank-sections")
        .await
        .unwrap();
    promote(&pool, "game", 0).await.unwrap().unwrap();
    save(&pool, "game", &draft("Candidate"), 0).await.unwrap();
    let previous = promote(&pool, "game", 1).await.unwrap().unwrap();
    save(&pool, "game", &draft("Further edits"), 1)
        .await
        .unwrap();
    assert!(
        restore_published(&pool, "game", 1, &previous)
            .await
            .unwrap()
    );
    let state = get(&pool, "game").await.unwrap().unwrap();
    assert_eq!(state.draft.title, "Further edits");
    assert_eq!(state.published_revision, Some(0));
    assert_eq!(
        list_published(&pool).await.unwrap()[0].draft.title,
        "Published"
    );
}

#[tokio::test]
async fn deleting_page_cascades_draft_and_legacy_update_cannot_change_sections() {
    let pool = crate::init_in_memory().await.unwrap();
    create(&pool, "game", &draft("Game"), "blank-sections")
        .await
        .unwrap();
    assert!(
        !crate::pages::update(&pool, "game", "Legacy", "block", "[]", "default", false, 0)
            .await
            .unwrap()
    );
    assert_eq!(
        crate::pages::get_by_slug(&pool, "game")
            .await
            .unwrap()
            .unwrap()
            .mode,
        "sections"
    );
    crate::pages::delete(&pool, "game").await.unwrap();
    assert!(get(&pool, "game").await.unwrap().is_none());
    assert!(list_published(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn save_response_remains_the_exact_write_after_another_save() {
    let pool = crate::init_in_memory().await.unwrap();
    create(&pool, "game", &draft("Original"), "blank-sections")
        .await
        .unwrap();
    let first = save_state(&pool, "game", &draft("First tab"), 0)
        .await
        .unwrap()
        .unwrap();
    save_state(&pool, "game", &draft("Second tab"), 1)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.draft.title, "First tab");
    assert_eq!(first.revision, 1);
    assert_eq!(
        get(&pool, "game").await.unwrap().unwrap().draft.title,
        "Second tab"
    );
}

#[tokio::test]
async fn administrative_list_tracks_saved_draft_without_changing_public_metadata() {
    let pool = crate::init_in_memory().await.unwrap();
    create(&pool, "game", &draft("Published"), "blank-sections")
        .await
        .unwrap();
    promote(&pool, "game", 0).await.unwrap().unwrap();
    let mut edited = draft("New draft title");
    edited.in_nav = false;
    edited.nav_order = 9;
    save(&pool, "game", &edited, 0).await.unwrap();
    assert!(!save(&pool, "game", &draft("Stale"), 0).await.unwrap());
    let listed = crate::pages::list(&pool).await.unwrap();
    assert_eq!(listed[0].title, "New draft title");
    assert!(!listed[0].in_nav);
    assert_eq!(listed[0].nav_order, 9);
    let public = crate::pages::list_full(&pool).await.unwrap();
    assert_eq!(public[0].title, "Published");
    assert!(public[0].in_nav);
    assert_eq!(public[0].nav_order, 3);
}
