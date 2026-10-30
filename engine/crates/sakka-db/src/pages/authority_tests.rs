//! Operator authority and atomic page/draft writes.

use super::*;

async fn operator(pool: &Pool, name: &str) -> (i64, String) {
    let id = crate::users::create(pool, name, "$2b$synthetic", crate::users::Role::Admin)
        .await
        .unwrap();
    crate::operators::grant(pool, id).await.unwrap();
    let hash = sakka_auth::sha256_hex(name);
    crate::api_tokens::create(pool, id, name, &hash, "user", None)
        .await
        .unwrap();
    (id, hash)
}

#[tokio::test]
async fn revoked_credential_assignment_and_global_token_cannot_write_page() {
    let pool = crate::test_support::pool().await;
    let (id, hash) = operator(&pool, "page-revoked-operator").await;
    let actor = GrantActor::Personal {
        user_id: id,
        presenting_hash: &hash,
    };
    assert!(crate::operators::revoke(&pool, id).await.unwrap());
    assert!(matches!(
        begin_operator_write(&pool, actor).await.unwrap(),
        BeginOperatorWrite::AuthorityRevoked
    ));
    let token_id = crate::api_tokens::find_by_hash(&pool, &hash)
        .await
        .unwrap()
        .unwrap()
        .id;
    crate::api_tokens::delete(&pool, token_id).await.unwrap();
    assert!(matches!(
        begin_operator_write(&pool, actor).await.unwrap(),
        BeginOperatorWrite::CredentialRevoked
    ));
    assert!(matches!(
        begin_operator_write(&pool, GrantActor::GlobalToken)
            .await
            .unwrap(),
        BeginOperatorWrite::AuthorityRevoked
    ));
    assert!(
        get_by_slug(&pool, "synthetic-page")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn authorized_legacy_and_section_create_hold_operator_until_commit() {
    let pool = crate::test_support::pool().await;
    let (id, hash) = operator(&pool, "page-standing-operator").await;
    let BeginOperatorWrite::Granted(mut writer) = begin_operator_write(
        &pool,
        GrantActor::Personal {
            user_id: id,
            presenting_hash: &hash,
        },
    )
    .await
    .unwrap() else {
        panic!("current operator denied");
    };
    writer
        .create(
            "synthetic-page",
            "Original",
            "block",
            "[]",
            "default",
            false,
            0,
            Some("blank-block"),
        )
        .await
        .unwrap();
    let draft = sakka_content::page_document::PageDraft {
        title: "Sections".into(),
        document: Default::default(),
        in_nav: false,
        nav_order: 0,
    };
    writer
        .create_section("section-page", &draft, "blank-sections")
        .await
        .unwrap();

    let other_pool = pool.clone();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let mut removal = tokio::spawn(async move {
        let _ = started_tx.send(());
        crate::operators::revoke(&other_pool, id).await
    });
    started_rx.await.unwrap();
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), &mut removal)
            .await
            .is_err(),
        "operator removal completed while a page write was open"
    );
    writer.commit().await.unwrap();
    assert!(removal.await.unwrap().unwrap());
    assert_eq!(
        get_by_slug(&pool, "synthetic-page")
            .await
            .unwrap()
            .unwrap()
            .title,
        "Original"
    );
    assert!(
        crate::page_drafts::get(&pool, "section-page")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn draft_save_and_publication_hold_operator_until_commit() {
    let pool = crate::test_support::pool().await;
    let (id, hash) = operator(&pool, "page-editor-standing-operator").await;
    let original = sakka_content::page_document::PageDraft {
        title: "Original".into(),
        document: Default::default(),
        in_nav: false,
        nav_order: 0,
    };
    crate::page_drafts::create(&pool, "editor-page", &original, "blank-sections")
        .await
        .unwrap();
    let BeginOperatorWrite::Granted(mut writer) = begin_operator_write(
        &pool,
        GrantActor::Personal {
            user_id: id,
            presenting_hash: &hash,
        },
    )
    .await
    .unwrap() else {
        panic!("current operator denied");
    };
    let changed = sakka_content::page_document::PageDraft {
        title: "Updated".into(),
        ..original
    };
    let saved = writer
        .save_draft("editor-page", &changed, 0)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved.revision, 1);
    let queued = writer
        .enqueue_publication("editor-page", 1, "synthetic-publication-request")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(queued.revision, 1);

    let other_pool = pool.clone();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let mut removal = tokio::spawn(async move {
        let _ = started_tx.send(());
        crate::operators::revoke(&other_pool, id).await
    });
    started_rx.await.unwrap();
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), &mut removal)
            .await
            .is_err(),
        "operator removal completed while editor writes were open"
    );
    writer.commit().await.unwrap();
    assert!(removal.await.unwrap().unwrap());
    let current = crate::page_drafts::get(&pool, "editor-page")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(current.draft.title, "Updated");
    assert_eq!(current.revision, 1);
    assert_eq!(
        crate::publications::get(&pool, &queued.id)
            .await
            .unwrap()
            .unwrap()
            .snapshot_json,
        serde_json::to_string(&changed).unwrap()
    );
    assert!(matches!(
        begin_operator_write(
            &pool,
            GrantActor::Personal {
                user_id: id,
                presenting_hash: &hash,
            }
        )
        .await
        .unwrap(),
        BeginOperatorWrite::AuthorityRevoked
    ));
}
