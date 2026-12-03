//! Transaction-level operator checks for stored Git remote mutations.

use super::*;

async fn operator(pool: &Pool, username: &str) -> (i64, String) {
    let user_id = crate::users::create(pool, username, "$2b$synthetic", crate::users::Role::Admin)
        .await
        .unwrap();
    crate::operators::grant(pool, user_id).await.unwrap();
    let hash = sakka_auth::sha256_hex(username);
    crate::api_tokens::create(pool, user_id, username, &hash, "user", None)
        .await
        .unwrap();
    (user_id, hash)
}

fn row() -> GitRemoteRow {
    GitRemoteRow {
        codename: "synthetic-remote".into(),
        remote_url: "https://example.invalid/synthetic.git".into(),
        auth_method: "none".into(),
        username: "original".into(),
        token: String::new(),
        created_at: 1,
        updated_at: 1,
    }
}

#[tokio::test]
async fn revoked_credential_or_assignment_cannot_write_remote() {
    let pool = crate::test_support::pool().await;
    let (user_id, hash) = operator(&pool, "remote-revoked-operator").await;
    let actor = GrantActor::Personal {
        user_id,
        presenting_hash: &hash,
    };
    assert!(crate::operators::revoke(&pool, user_id).await.unwrap());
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
    assert!(get(&pool, "synthetic-remote").await.unwrap().is_none());
    assert!(matches!(
        begin_operator_write(&pool, GrantActor::GlobalToken)
            .await
            .unwrap(),
        BeginOperatorWrite::AuthorityRevoked
    ));
}

#[tokio::test]
async fn current_operator_mutates_remote_and_holds_revocation_until_commit() {
    let pool = crate::test_support::pool().await;
    let (user_id, hash) = operator(&pool, "remote-standing-operator").await;
    let BeginOperatorWrite::Granted(mut writer) = begin_operator_write(
        &pool,
        GrantActor::Personal {
            user_id,
            presenting_hash: &hash,
        },
    )
    .await
    .unwrap() else {
        panic!("current operator denied");
    };
    writer.insert(&row(), Some(user_id)).await.unwrap();

    let other_pool = pool.clone();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let mut removal = tokio::spawn(async move {
        let _ = started_tx.send(());
        crate::operators::revoke(&other_pool, user_id).await
    });
    started_rx.await.unwrap();
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), &mut removal)
            .await
            .is_err(),
        "operator removal completed while its remote write was open"
    );
    writer.commit().await.unwrap();
    assert!(removal.await.unwrap().unwrap());
    assert_eq!(
        get(&pool, "synthetic-remote")
            .await
            .unwrap()
            .unwrap()
            .username,
        "original"
    );
}
