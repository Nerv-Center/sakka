//! Transaction-scoped sidebar authorization and queue capture.

use super::*;

fn draft(title: &str) -> SidebarDraft {
    SidebarDraft {
        title: title.into(),
        document: sakka_content::page_document::PageDocument {
            theme: Some("news".into()),
            ..Default::default()
        },
        targets: vec![],
    }
}

async fn operator(pool: &Pool) -> (i64, String) {
    let id = crate::users::create(
        pool,
        "sidebar-db-operator",
        "$2b$synthetic",
        crate::users::Role::Admin,
    )
    .await
    .unwrap();
    crate::operators::grant(pool, id).await.unwrap();
    let hash = sakka_auth::sha256_hex("sidebar-db-operator");
    crate::api_tokens::create(pool, id, "operator", &hash, "user", None)
        .await
        .unwrap();
    (id, hash)
}

#[tokio::test]
async fn revoked_operator_and_credential_cannot_begin_sidebar_write() {
    let pool = crate::test_support::pool().await;
    let (id, hash) = operator(&pool).await;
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
}

#[tokio::test]
async fn current_operator_can_create_save_and_enqueue_before_revocation() {
    let pool = crate::test_support::pool().await;
    let (id, hash) = operator(&pool).await;
    let actor = GrantActor::Personal {
        user_id: id,
        presenting_hash: &hash,
    };
    let BeginOperatorWrite::Granted(mut writer) = begin_operator_write(&pool, actor).await.unwrap()
    else {
        panic!("current operator denied");
    };
    writer.create("sidebar", &draft("Original")).await.unwrap();
    let saved = writer
        .save_state("sidebar", &draft("Updated"), 0)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved.revision, 1);
    let stored_revision: i64 =
        sqlx::query_scalar("SELECT revision FROM sidebars WHERE slug='sidebar'")
            .fetch_one(&mut **writer.tx)
            .await
            .unwrap();
    assert_eq!(stored_revision, 1);
    let eligible: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sidebars WHERE slug='sidebar' AND revision=1 AND (SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')) < 64")
        .fetch_one(&mut **writer.tx)
        .await
        .unwrap();
    assert_eq!(eligible, 1);
    let queued = writer
        .enqueue_publication("sidebar", 1, "sidebar-db-request")
        .await
        .unwrap();
    let inserted: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM publication_operations WHERE request_id='sidebar-db-request'",
    )
    .fetch_one(&mut **writer.tx)
    .await
    .unwrap();
    assert_eq!(inserted, 1, "publication insert was skipped");
    let queued = queued.expect("current revision publication accepted");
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
        "operator removal completed while sidebar writer held its lock"
    );
    writer.commit().await.unwrap();
    assert!(removal.await.unwrap().unwrap());
    let stored = get(&pool, "sidebar").await.unwrap().unwrap();
    assert_eq!(stored.revision, 1);
    assert_eq!(stored.draft.title, "Updated");
    assert_eq!(
        crate::publications::get(&pool, &queued.id)
            .await
            .unwrap()
            .unwrap()
            .revision,
        1
    );
}
