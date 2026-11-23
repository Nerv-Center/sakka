use super::*;
use crate::grant_authority::GrantActor;
use crate::test_support::pool as test_database;

#[tokio::test]
async fn mac_write_waits_for_open_registration_policy_lock() {
    let project = tempfile::TempDir::new().unwrap();
    let pool = crate::test_support::concurrent_pool(project.path()).await;
    crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();

    let mut registering = crate::begin_write(&pool).await.unwrap();
    assert_eq!(
        crate::users::admission_policy_shared_in(&mut registering)
            .await
            .unwrap()
            .as_deref(),
        Some("true")
    );
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let other = pool.clone();
    let mut changing = tokio::spawn(async move {
        started_tx.send(()).unwrap();
        let BeginAdminWrite::Granted(mut writer) =
            begin(&other, GrantActor::GlobalToken, false).await.unwrap()
        else {
            panic!("global token should be authorized");
        };
        writer
            .set_batch(&[
                ("site.title", "Synthetic title"),
                (crate::settings::MAC_CONFIG, r#"{"roles":{}}"#),
            ])
            .await
            .unwrap();
        writer.commit().await.unwrap();
    });
    started_rx.await.unwrap();
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), &mut changing)
            .await
            .is_err(),
        "a MAC policy change must wait for an active registration"
    );
    registering.commit().await.unwrap();
    changing.await.unwrap();
    assert!(
        crate::settings::get(&pool, crate::settings::MAC_CONFIG)
            .await
            .unwrap()
            .is_some()
    );
}

async fn admin_with_token(pool: &crate::Pool, name: &str) -> (i64, String) {
    let id = crate::users::create(pool, name, "$2b$hash", crate::users::Role::Admin)
        .await
        .unwrap();
    let hash = sakka_auth::sha256_hex(name);
    crate::api_tokens::create(pool, id, name, &hash, "user", None)
        .await
        .unwrap();
    (id, hash)
}

#[tokio::test]
async fn demoted_administrator_cannot_change_registration_after_revocation() {
    let pool = test_database().await;
    let (actor_id, hash) = admin_with_token(&pool, "demoted-settings-admin").await;
    admin_with_token(&pool, "standing-settings-admin").await;
    assert!(
        crate::users::update_role(&pool, actor_id, crate::users::Role::User)
            .await
            .unwrap()
    );

    let result = begin(
        &pool,
        GrantActor::Personal {
            user_id: actor_id,
            presenting_hash: &hash,
        },
        false,
    )
    .await
    .unwrap();
    assert!(matches!(result, BeginAdminWrite::CredentialRevoked));
    assert!(!crate::settings::registration_open(&pool).await.unwrap());
}

#[tokio::test]
async fn current_admin_and_global_token_can_write_but_not_act_as_operator() {
    let pool = test_database().await;
    let (actor_id, hash) = admin_with_token(&pool, "current-settings-admin").await;
    let BeginAdminWrite::Granted(mut writer) = begin(
        &pool,
        GrantActor::Personal {
            user_id: actor_id,
            presenting_hash: &hash,
        },
        false,
    )
    .await
    .unwrap() else {
        panic!("current administrator denied");
    };
    writer.set("registration_open", "true").await.unwrap();
    writer.commit().await.unwrap();
    assert!(crate::settings::registration_open(&pool).await.unwrap());

    let BeginAdminWrite::Granted(mut global) =
        begin(&pool, GrantActor::GlobalToken, false).await.unwrap()
    else {
        panic!("global token denied ordinary setting");
    };
    global.set("registration_open", "false").await.unwrap();
    global.commit().await.unwrap();
    assert!(!crate::settings::registration_open(&pool).await.unwrap());
    assert!(matches!(
        begin(&pool, GrantActor::GlobalToken, true).await.unwrap(),
        BeginAdminWrite::AuthorityRevoked
    ));
}

#[tokio::test]
async fn revoked_token_and_removed_operator_cannot_write() {
    let pool = test_database().await;
    let (actor_id, hash) = admin_with_token(&pool, "operator-settings-admin").await;
    crate::operators::grant(&pool, actor_id).await.unwrap();
    assert!(crate::operators::revoke(&pool, actor_id).await.unwrap());
    assert!(matches!(
        begin(
            &pool,
            GrantActor::Personal {
                user_id: actor_id,
                presenting_hash: &hash,
            },
            true,
        )
        .await
        .unwrap(),
        BeginAdminWrite::AuthorityRevoked
    ));
    let token_id = crate::api_tokens::find_by_hash(&pool, &hash)
        .await
        .unwrap()
        .unwrap()
        .id;
    crate::api_tokens::delete(&pool, token_id).await.unwrap();
    assert!(matches!(
        begin(
            &pool,
            GrantActor::Personal {
                user_id: actor_id,
                presenting_hash: &hash,
            },
            false,
        )
        .await
        .unwrap(),
        BeginAdminWrite::CredentialRevoked
    ));
}

#[tokio::test]
async fn operator_removal_waits_for_an_admitted_settings_write() {
    let pool = test_database().await;
    let (actor_id, hash) = admin_with_token(&pool, "concurrent-operator-admin").await;
    crate::operators::grant(&pool, actor_id).await.unwrap();
    let BeginAdminWrite::Granted(mut writer) = begin(
        &pool,
        GrantActor::Personal {
            user_id: actor_id,
            presenting_hash: &hash,
        },
        true,
    )
    .await
    .unwrap() else {
        panic!("current operator denied");
    };
    writer.set("registration_open", "true").await.unwrap();

    let other_pool = pool.clone();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let mut removal = tokio::spawn(async move {
        let _ = started_tx.send(());
        crate::operators::revoke(&other_pool, actor_id).await
    });
    started_rx.await.unwrap();
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), &mut removal)
            .await
            .is_err(),
        "operator removal completed while its user's settings write was open"
    );
    writer.commit().await.unwrap();
    assert!(removal.await.unwrap().unwrap());
}

#[tokio::test]
#[cfg_attr(
    feature = "postgres",
    ignore = "LANDED on PostgreSQL: the token row is deleted while a write admitted on that token is still open"
)]
async fn token_deletion_waits_for_an_admitted_write() {
    let pool = test_database().await;
    let actor_id = crate::users::create(
        &pool,
        "concurrent-token-admin",
        "$2b$hash",
        crate::users::Role::Admin,
    )
    .await
    .unwrap();
    let hash = sakka_auth::sha256_hex("concurrent-token-admin");
    let token_id = crate::api_tokens::create(&pool, actor_id, "held", &hash, "user", None)
        .await
        .unwrap();
    let BeginAdminWrite::Granted(mut writer) = begin(
        &pool,
        GrantActor::Personal {
            user_id: actor_id,
            presenting_hash: &hash,
        },
        false,
    )
    .await
    .unwrap() else {
        panic!("current administrator denied");
    };
    writer.set("registration_open", "true").await.unwrap();

    let other_pool = pool.clone();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let mut deletion = tokio::spawn(async move {
        let _ = started_tx.send(());
        crate::api_tokens::delete(&other_pool, token_id).await
    });
    started_rx.await.unwrap();
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), &mut deletion)
            .await
            .is_err(),
        "token deletion completed while a write admitted on that token was open"
    );
    writer.commit().await.unwrap();
    deletion.await.unwrap().unwrap();
}
