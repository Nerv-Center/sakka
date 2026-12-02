use super::*;
use crate::{Pool, grant_authority::GrantActor, media::MediaRow, users::Role};
use std::collections::HashMap;

async fn owner(pool: &Pool, name: &str) -> i64 {
    crate::users::create(pool, name, "*", Role::User)
        .await
        .unwrap()
}

fn media_row(owner: Option<i64>, filename: &str, size: i64) -> MediaRow {
    MediaRow {
        filename: filename.into(),
        content_type: "application/octet-stream".into(),
        size,
        sha256: format!("sha-{filename}"),
        uploaded_at: 1,
        uploaded_by: owner,
        backend: "local".into(),
        is_private: false,
        probe_json: None,
    }
}

async fn session_hash(pool: &Pool, user_id: i64, token: &str) -> String {
    crate::sessions::create(pool, token, user_id, 3600)
        .await
        .unwrap();
    sakka_auth::sha256_hex(token)
}

#[tokio::test]
async fn allowance_states_round_trip() {
    let pool = crate::test_support::pool().await;
    let user_id = owner(&pool, "allowance-states").await;

    assert_eq!(allowance(&pool, user_id).await.unwrap(), Allowance::Default);

    let result = set_allowance_authorized(
        &pool,
        user_id,
        Allowance::Bytes(2_097_152),
        GrantActor::GlobalToken,
    )
    .await
    .unwrap();
    assert_eq!(
        result,
        AllowanceUpdate::Applied {
            previous: Allowance::Default,
        }
    );
    assert_eq!(
        allowance(&pool, user_id).await.unwrap(),
        Allowance::Bytes(2_097_152)
    );
    assert_eq!(
        allowances_for(&pool, &[user_id, 999_999]).await.unwrap(),
        HashMap::from([(user_id, Allowance::Bytes(2_097_152))])
    );

    let result = set_allowance_authorized(
        &pool,
        user_id,
        Allowance::Unlimited,
        GrantActor::GlobalToken,
    )
    .await
    .unwrap();
    assert_eq!(
        result,
        AllowanceUpdate::Applied {
            previous: Allowance::Bytes(2_097_152),
        }
    );
    assert_eq!(
        allowance(&pool, user_id).await.unwrap(),
        Allowance::Unlimited
    );

    let result =
        set_allowance_authorized(&pool, user_id, Allowance::Default, GrantActor::GlobalToken)
            .await
            .unwrap();
    assert_eq!(
        result,
        AllowanceUpdate::Applied {
            previous: Allowance::Unlimited,
        }
    );
    assert_eq!(allowance(&pool, user_id).await.unwrap(), Allowance::Default);
    let count: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM upload_allowances WHERE user_id=$1",
    ))
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn allowance_under_one_mebibyte_is_refused() {
    let pool = crate::test_support::pool().await;
    let user_id = owner(&pool, "allowance-minimum").await;

    assert_eq!(
        set_allowance_authorized(
            &pool,
            user_id,
            Allowance::Bytes(1_048_575),
            GrantActor::GlobalToken,
        )
        .await
        .unwrap(),
        AllowanceUpdate::TooSmall
    );
    let count: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM upload_allowances WHERE user_id=$1",
    ))
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0);

    assert_eq!(
        set_allowance_authorized(
            &pool,
            user_id,
            Allowance::Bytes(1_048_576),
            GrantActor::GlobalToken,
        )
        .await
        .unwrap(),
        AllowanceUpdate::Applied {
            previous: Allowance::Default,
        }
    );
}

#[tokio::test]
async fn unknown_account_is_not_found() {
    let pool = crate::test_support::pool().await;

    assert_eq!(
        set_allowance_authorized(
            &pool,
            999_999,
            Allowance::Bytes(1_048_576),
            GrantActor::GlobalToken,
        )
        .await
        .unwrap(),
        AllowanceUpdate::NotFound
    );
}

#[tokio::test]
async fn revoked_or_non_admin_actor_cannot_set_an_allowance() {
    let pool = crate::test_support::pool().await;
    let target_id = owner(&pool, "allowance-target").await;
    let actor_id = owner(&pool, "allowance-actor").await;

    assert_eq!(
        set_allowance_authorized(
            &pool,
            target_id,
            Allowance::Bytes(1_048_576),
            GrantActor::Personal {
                user_id: actor_id,
                presenting_hash: "unknown-presenting-hash",
            },
        )
        .await
        .unwrap(),
        AllowanceUpdate::CredentialRevoked
    );
    let hash = session_hash(&pool, actor_id, "allowance-live-session").await;
    assert_eq!(
        set_allowance_authorized(
            &pool,
            target_id,
            Allowance::Bytes(1_048_576),
            GrantActor::Personal {
                user_id: actor_id,
                presenting_hash: &hash,
            },
        )
        .await
        .unwrap(),
        AllowanceUpdate::AuthorityRevoked
    );

    let count: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM upload_allowances WHERE user_id=$1",
    ))
    .bind(target_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn allowance_change_writes_one_audit_row_in_the_same_transaction() {
    let pool = crate::test_support::pool().await;
    let user_id = owner(&pool, "allowance-audit").await;

    assert!(matches!(
        set_allowance_authorized(
            &pool,
            user_id,
            Allowance::Bytes(2_097_152),
            GrantActor::GlobalToken,
        )
        .await
        .unwrap(),
        AllowanceUpdate::Applied {
            previous: Allowance::Default,
        }
    ));

    let count: i64 =
        sqlx::query_scalar(crate::sq("SELECT COUNT(*) FROM audit_log WHERE action=$1"))
            .bind(crate::audit::actions::UPLOAD_ALLOWANCE_CHANGE)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
    let row: (String, String, String) = sqlx::query_as(crate::sq(
        "SELECT resource_type, resource_id, detail
         FROM audit_log WHERE action=$1",
    ))
    .bind(crate::audit::actions::UPLOAD_ALLOWANCE_CHANGE)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        row,
        (
            "user".to_owned(),
            user_id.to_string(),
            "upload allowance changed from default to 2097152".to_owned(),
        )
    );
}

#[tokio::test]
async fn usage_sums_originals_per_account_and_site() {
    let pool = crate::test_support::pool().await;
    let user_a = owner(&pool, "usage-a").await;
    let user_b = owner(&pool, "usage-b").await;
    let user_c = owner(&pool, "usage-c").await;

    crate::media::upsert(&pool, &media_row(Some(user_a), "usage-a-100", 100))
        .await
        .unwrap();
    crate::media::upsert(&pool, &media_row(Some(user_a), "usage-a-200", 200))
        .await
        .unwrap();
    crate::media::upsert(&pool, &media_row(Some(user_b), "usage-b-50", 50))
        .await
        .unwrap();
    crate::media::upsert(&pool, &media_row(None, "usage-global-25", 25))
        .await
        .unwrap();

    assert!(used_by(&pool, &[]).await.unwrap().is_empty());
    assert_eq!(
        used_by(&pool, &[user_a, user_b, user_c]).await.unwrap(),
        HashMap::from([(user_a, 300), (user_b, 50)])
    );
    assert_eq!(used_by_user(&pool, user_a).await.unwrap(), 300);
    assert_eq!(used_by_global_token(&pool).await.unwrap(), 25);
    assert_eq!(site_used(&pool).await.unwrap(), 375);
}

#[tokio::test]
async fn deleting_an_account_removes_its_override_and_moves_usage_to_the_site() {
    let pool = crate::test_support::pool().await;
    let user_id = owner(&pool, "usage-deleted").await;

    assert!(matches!(
        set_allowance_authorized(
            &pool,
            user_id,
            Allowance::Bytes(1_048_576),
            GrantActor::GlobalToken,
        )
        .await
        .unwrap(),
        AllowanceUpdate::Applied {
            previous: Allowance::Default,
        }
    ));
    crate::media::upsert(&pool, &media_row(Some(user_id), "usage-deleted-100", 100))
        .await
        .unwrap();

    crate::users::delete(&pool, user_id).await.unwrap();

    let count: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM upload_allowances WHERE user_id=$1",
    ))
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
    assert_eq!(site_used(&pool).await.unwrap(), 100);
    assert_eq!(used_by_global_token(&pool).await.unwrap(), 100);
}

#[tokio::test]
async fn reads_run_inside_a_write_transaction() {
    let pool = crate::test_support::pool().await;
    let user_id = owner(&pool, "transaction-reads").await;
    let row = media_row(Some(user_id), "transaction-700", 700);
    let mut tx = crate::begin_write(&pool).await.unwrap();

    crate::media::upsert(&mut **tx, &row).await.unwrap();
    assert_eq!(used_by_user(&mut **tx, user_id).await.unwrap(), 700);
    assert_eq!(site_used(&mut **tx).await.unwrap(), 700);
    assert_eq!(
        allowance(&mut **tx, user_id).await.unwrap(),
        Allowance::Default
    );

    drop(tx);
    assert_eq!(site_used(&pool).await.unwrap(), 0);
}
