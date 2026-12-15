use super::*;
use crate::{
    Pool,
    grant_authority::GrantActor,
    media::{
        MediaRow,
        uploads::{self, AuthorizedReserve, UploadActor},
    },
    users::Role,
};
use std::{collections::HashMap, time::Duration};

async fn owner(pool: &Pool, name: &str) -> i64 {
    crate::users::create(pool, name, "*", Role::User)
        .await
        .unwrap()
}

#[test]
fn effective_allowance_uses_role_override_and_default() {
    let limits = UploadLimits {
        site_cap_bytes: 10_000,
        default_allowance_bytes: 2_000,
    };
    assert_eq!(
        effective_allowance(Role::Admin.as_str(), Allowance::Bytes(1), limits),
        None
    );
    assert_eq!(
        effective_allowance("user", Allowance::Bytes(1_234), limits),
        Some(1_234)
    );
    assert_eq!(
        effective_allowance("user", Allowance::Unlimited, limits),
        None
    );
    assert_eq!(
        effective_allowance("user", Allowance::Default, limits),
        Some(2_000)
    );
    assert_eq!(
        effective_allowance(
            "user",
            Allowance::Default,
            UploadLimits {
                default_allowance_bytes: 0,
                ..limits
            }
        ),
        None
    );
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

async fn writer(pool: &Pool, name: &str) -> (i64, String) {
    let user_id = owner(pool, name).await;
    sqlx::query(crate::sq(
        "INSERT INTO spaces (slug,name,visibility) VALUES ('notes','Notes','public')
         ON CONFLICT(slug) DO NOTHING",
    ))
    .execute(pool)
    .await
    .unwrap();
    crate::permissions::set(pool, user_id, "notes", "author")
        .await
        .unwrap();
    let hash = session_hash(pool, user_id, &format!("{name}-session")).await;
    (user_id, hash)
}

async fn reserve_personal(
    pool: &Pool,
    row: &MediaRow,
    user_id: i64,
    presenting_hash: &str,
    limits: UploadLimits,
) -> AuthorizedReserve {
    uploads::reserve_authorized(
        pool,
        row,
        UploadActor::Personal {
            user_id,
            presenting_hash,
        },
        limits,
    )
    .await
    .unwrap()
}

async fn reject_reserved(result: AuthorizedReserve) {
    let AuthorizedReserve::Reserved(claim, previous, row) = result else {
        panic!("expected a reserved upload");
    };
    uploads::reject(claim, previous.as_ref(), &row.filename)
        .await
        .unwrap();
}

async fn retain_existing(pool: &Pool, row: &MediaRow, owner: i64) {
    crate::media::upsert(pool, row).await.unwrap();
    let mut claim = uploads::acquire(
        pool,
        std::slice::from_ref(&row.filename),
        Some(owner),
        false,
        false,
        false,
    )
    .await
    .unwrap()
    .unwrap();
    let mut tx = claim.transaction().await.unwrap();
    claim.retain_replica(&mut tx).await.unwrap();
    claim.release(&mut tx, true).await.unwrap();
    tx.commit().await.unwrap();
    claim.committed();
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

#[tokio::test]
async fn allowance_refuses_an_upload_over_it() {
    let pool = crate::test_support::pool().await;
    let (user_id, hash) = writer(&pool, "allowance-refusal").await;
    crate::media::upsert(&pool, &media_row(Some(user_id), "allowance-existing", 900))
        .await
        .unwrap();

    let row = media_row(Some(user_id), "allowance-refused", 200);
    assert_limit_refusal(
        reserve_personal(
            &pool,
            &row,
            user_id,
            &hash,
            UploadLimits {
                site_cap_bytes: 0,
                default_allowance_bytes: 1_000,
            },
        )
        .await,
        LimitRefusal {
            kind: LimitKind::Account,
            used_bytes: 900,
            limit_bytes: 1_000,
            file_bytes: 200,
        },
    );
    assert!(
        crate::media::find(&pool, &row.filename)
            .await
            .unwrap()
            .is_none()
    );
    let claims: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM media_uploads WHERE filename=$1",
    ))
    .bind(&row.filename)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(claims, 0);
}

#[tokio::test]
async fn site_cap_refuses_across_accounts() {
    let pool = crate::test_support::pool().await;
    let (user_a, _) = writer(&pool, "site-cap-a").await;
    let (user_b, hash_b) = writer(&pool, "site-cap-b").await;
    crate::media::upsert(&pool, &media_row(Some(user_a), "site-existing", 900))
        .await
        .unwrap();

    let row = media_row(Some(user_b), "site-refused", 200);
    assert_limit_refusal(
        reserve_personal(
            &pool,
            &row,
            user_b,
            &hash_b,
            UploadLimits {
                site_cap_bytes: 1_000,
                default_allowance_bytes: 0,
            },
        )
        .await,
        LimitRefusal {
            kind: LimitKind::Site,
            used_bytes: 900,
            limit_bytes: 1_000,
            file_bytes: 200,
        },
    );
}

#[tokio::test]
async fn allowance_admits_one_of_two_concurrent_uploads() {
    let pool = crate::test_support::pool().await;
    let (user_id, hash) = writer(&pool, "allowance-concurrent").await;
    let limits = UploadLimits {
        site_cap_bytes: 0,
        default_allowance_bytes: 1_000,
    };
    let first_row = media_row(Some(user_id), "allowance-concurrent-a", 600);
    let second_row = media_row(Some(user_id), "allowance-concurrent-b", 600);
    let (first, second) = tokio::join!(
        reserve_personal(&pool, &first_row, user_id, &hash, limits),
        reserve_personal(&pool, &second_row, user_id, &hash, limits),
    );

    let reserved = [
        matches!(&first, AuthorizedReserve::Reserved(..)),
        matches!(&second, AuthorizedReserve::Reserved(..)),
    ]
    .into_iter()
    .filter(|value| *value)
    .count();
    let refused = [
        matches!(&first, AuthorizedReserve::OverLimit(_)),
        matches!(&second, AuthorizedReserve::OverLimit(_)),
    ]
    .into_iter()
    .filter(|value| *value)
    .count();
    assert_eq!(reserved, 1);
    assert_eq!(refused, 1);
    for result in [first, second] {
        if matches!(&result, AuthorizedReserve::Reserved(..)) {
            reject_reserved(result).await;
        }
    }
}

#[tokio::test]
async fn site_cap_admits_one_of_two_concurrent_uploads() {
    let pool = crate::test_support::pool().await;
    let (user_a, hash_a) = writer(&pool, "site-concurrent-a").await;
    let (user_b, hash_b) = writer(&pool, "site-concurrent-b").await;
    let limits = UploadLimits {
        site_cap_bytes: 1_000,
        default_allowance_bytes: 0,
    };
    let first_row = media_row(Some(user_a), "site-concurrent-a", 600);
    let second_row = media_row(Some(user_b), "site-concurrent-b", 600);
    let (first, second) = tokio::join!(
        reserve_personal(&pool, &first_row, user_a, &hash_a, limits),
        reserve_personal(&pool, &second_row, user_b, &hash_b, limits),
    );

    let reserved = [
        matches!(&first, AuthorizedReserve::Reserved(..)),
        matches!(&second, AuthorizedReserve::Reserved(..)),
    ]
    .into_iter()
    .filter(|value| *value)
    .count();
    let refused = [
        matches!(&first, AuthorizedReserve::OverLimit(_)),
        matches!(&second, AuthorizedReserve::OverLimit(_)),
    ]
    .into_iter()
    .filter(|value| *value)
    .count();
    assert_eq!(reserved, 1);
    assert_eq!(refused, 1);
    for result in [first, second] {
        if matches!(&result, AuthorizedReserve::Reserved(..)) {
            reject_reserved(result).await;
        }
    }
}

#[tokio::test]
async fn site_cap_check_waits_for_a_reservation_in_flight() {
    let pool = crate::test_support::pool().await;
    let (user_id, hash) = writer(&pool, "site-waiting").await;
    let limits = UploadLimits {
        site_cap_bytes: 1_000,
        default_allowance_bytes: 0,
    };
    let first_row = media_row(Some(user_id), "site-waiting-first", 600);
    let mut tx = crate::begin_write(&pool).await.unwrap();
    assert!(
        admit(&mut tx, limits, &first_row, None)
            .await
            .unwrap()
            .is_none()
    );
    crate::media::upsert(&mut **tx, &first_row).await.unwrap();

    let second_row = media_row(Some(user_id), "site-waiting-second", 600);
    let task_pool = pool.clone();
    let task_hash = hash.clone();
    let task = tokio::spawn(async move {
        uploads::reserve_authorized(
            &task_pool,
            &second_row,
            UploadActor::Personal {
                user_id,
                presenting_hash: &task_hash,
            },
            limits,
        )
        .await
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!task.is_finished());
    tx.commit().await.unwrap();

    assert_limit_refusal(
        task.await.unwrap().unwrap(),
        LimitRefusal {
            kind: LimitKind::Site,
            used_bytes: 600,
            limit_bytes: 1_000,
            file_bytes: 600,
        },
    );
}

#[tokio::test]
async fn site_cap_admits_at_the_boundary_and_refuses_one_byte_over() {
    let pool = crate::test_support::pool().await;
    crate::media::upsert(&pool, &media_row(None, "site-boundary-existing", 900))
        .await
        .unwrap();
    let limits = UploadLimits {
        site_cap_bytes: 1_000,
        default_allowance_bytes: 0,
    };

    let equal = media_row(None, "site-boundary-equal", 100);
    let mut tx = crate::begin_write(&pool).await.unwrap();
    assert_eq!(admit(&mut tx, limits, &equal, None).await.unwrap(), None);
    drop(tx);

    let over = media_row(None, "site-boundary-over", 101);
    let mut tx = crate::begin_write(&pool).await.unwrap();
    assert_eq!(
        admit(&mut tx, limits, &over, None).await.unwrap(),
        Some(LimitRefusal {
            kind: LimitKind::Site,
            used_bytes: 900,
            limit_bytes: 1_000,
            file_bytes: 101,
        })
    );
    drop(tx);
}

#[tokio::test]
async fn account_allowance_admits_at_the_boundary_and_refuses_one_byte_over() {
    let pool = crate::test_support::pool().await;
    let user_id = owner(&pool, "allowance-boundary").await;
    crate::media::upsert(
        &pool,
        &media_row(Some(user_id), "allowance-boundary-existing", 900),
    )
    .await
    .unwrap();
    let limits = UploadLimits {
        site_cap_bytes: 0,
        default_allowance_bytes: 1_000,
    };

    let equal = media_row(Some(user_id), "allowance-boundary-equal", 100);
    let mut tx = crate::begin_write(&pool).await.unwrap();
    assert_eq!(admit(&mut tx, limits, &equal, None).await.unwrap(), None);
    drop(tx);

    let over = media_row(Some(user_id), "allowance-boundary-over", 101);
    let mut tx = crate::begin_write(&pool).await.unwrap();
    assert_eq!(
        admit(&mut tx, limits, &over, None).await.unwrap(),
        Some(LimitRefusal {
            kind: LimitKind::Account,
            used_bytes: 900,
            limit_bytes: 1_000,
            file_bytes: 101,
        })
    );
    drop(tx);
}

#[tokio::test]
async fn admin_is_exempt_from_allowance_but_not_cap() {
    let pool = crate::test_support::pool().await;
    let admin_id = crate::users::create(&pool, "upload-admin", "*", Role::Admin)
        .await
        .unwrap();
    let hash = session_hash(&pool, admin_id, "upload-admin-session").await;
    assert!(matches!(
        set_allowance_authorized(
            &pool,
            admin_id,
            Allowance::Bytes(1_048_576),
            GrantActor::GlobalToken,
        )
        .await
        .unwrap(),
        AllowanceUpdate::Applied { .. }
    ));
    crate::media::upsert(
        &pool,
        &media_row(Some(admin_id), "admin-existing", 2 * 1_048_576),
    )
    .await
    .unwrap();

    let admitted = reserve_personal(
        &pool,
        &media_row(Some(admin_id), "admin-without-cap", 1),
        admin_id,
        &hash,
        UploadLimits::default(),
    )
    .await;
    assert!(matches!(&admitted, AuthorizedReserve::Reserved(..)));
    reject_reserved(admitted).await;

    let row = media_row(Some(admin_id), "admin-over-cap", 1);
    assert_limit_refusal(
        reserve_personal(
            &pool,
            &row,
            admin_id,
            &hash,
            UploadLimits {
                site_cap_bytes: 2 * 1_048_576,
                default_allowance_bytes: 0,
            },
        )
        .await,
        LimitRefusal {
            kind: LimitKind::Site,
            used_bytes: 2 * 1_048_576,
            limit_bytes: 2 * 1_048_576,
            file_bytes: 1,
        },
    );
}

#[tokio::test]
async fn global_token_counts_toward_site_cap_only() {
    let pool = crate::test_support::pool().await;
    let first_row = media_row(None, "global-first", 500);
    let first = uploads::reserve_authorized(
        &pool,
        &first_row,
        UploadActor::GlobalToken,
        UploadLimits {
            site_cap_bytes: 0,
            default_allowance_bytes: 100,
        },
    )
    .await
    .unwrap();
    assert!(matches!(&first, AuthorizedReserve::Reserved(..)));

    let second_row = media_row(None, "global-refused", 200);
    assert_limit_refusal(
        uploads::reserve_authorized(
            &pool,
            &second_row,
            UploadActor::GlobalToken,
            UploadLimits {
                site_cap_bytes: 600,
                default_allowance_bytes: 100,
            },
        )
        .await
        .unwrap(),
        LimitRefusal {
            kind: LimitKind::Site,
            used_bytes: 500,
            limit_bytes: 600,
            file_bytes: 200,
        },
    );
    reject_reserved(first).await;
}

#[tokio::test]
async fn override_beats_default() {
    let pool = crate::test_support::pool().await;
    let (user_a, hash_a) = writer(&pool, "override-unlimited").await;
    let (user_b, hash_b) = writer(&pool, "override-bytes").await;
    assert!(matches!(
        set_allowance_authorized(&pool, user_a, Allowance::Unlimited, GrantActor::GlobalToken,)
            .await
            .unwrap(),
        AllowanceUpdate::Applied { .. }
    ));
    assert!(matches!(
        set_allowance_authorized(
            &pool,
            user_b,
            Allowance::Bytes(2_097_152),
            GrantActor::GlobalToken,
        )
        .await
        .unwrap(),
        AllowanceUpdate::Applied { .. }
    ));

    let admitted = reserve_personal(
        &pool,
        &media_row(Some(user_a), "override-unlimited-file", 5_000),
        user_a,
        &hash_a,
        UploadLimits {
            site_cap_bytes: 0,
            default_allowance_bytes: 1_000,
        },
    )
    .await;
    assert!(matches!(&admitted, AuthorizedReserve::Reserved(..)));
    reject_reserved(admitted).await;

    let row = media_row(Some(user_b), "override-bytes-refused", 2_097_153);
    assert_limit_refusal(
        reserve_personal(&pool, &row, user_b, &hash_b, UploadLimits::default()).await,
        LimitRefusal {
            kind: LimitKind::Account,
            used_bytes: 0,
            limit_bytes: 2_097_152,
            file_bytes: 2_097_153,
        },
    );
}

#[tokio::test]
async fn retained_replacement_counts_the_size_difference() {
    let pool = crate::test_support::pool().await;
    let (user_a, hash_a) = writer(&pool, "retained-a").await;
    let old = media_row(Some(user_a), "retained-a-file", 800);
    retain_existing(&pool, &old, user_a).await;

    let replacement = media_row(Some(user_a), "retained-a-file", 900);
    let admitted = reserve_personal(
        &pool,
        &replacement,
        user_a,
        &hash_a,
        UploadLimits {
            site_cap_bytes: 0,
            default_allowance_bytes: 1_000,
        },
    )
    .await;
    assert!(matches!(&admitted, AuthorizedReserve::Reserved(..)));
    reject_reserved(admitted).await;

    let too_large = media_row(Some(user_a), "retained-a-file", 1_100);
    assert_limit_refusal(
        reserve_personal(
            &pool,
            &too_large,
            user_a,
            &hash_a,
            UploadLimits {
                site_cap_bytes: 0,
                default_allowance_bytes: 1_000,
            },
        )
        .await,
        LimitRefusal {
            kind: LimitKind::Account,
            used_bytes: 0,
            limit_bytes: 1_000,
            file_bytes: 1_100,
        },
    );

    let (claim_user, _) = writer(&pool, "retained-claim-owner").await;
    let admin_user = crate::users::create(&pool, "retained-admin", "*", Role::Admin)
        .await
        .unwrap();
    let admin_hash = session_hash(&pool, admin_user, "retained-admin-session").await;
    let previous = media_row(Some(claim_user), "retained-other-owner", 800);
    retain_existing(&pool, &previous, claim_user).await;

    // The retained writer is already over the allowance, but the instance
    // admin is exempt from account allowances while still subject to the cap.
    let replacement = media_row(Some(admin_user), "retained-other-owner", 900);
    let admitted = reserve_personal(
        &pool,
        &replacement,
        admin_user,
        &admin_hash,
        UploadLimits {
            site_cap_bytes: 0,
            default_allowance_bytes: 500,
        },
    )
    .await;
    assert!(matches!(&admitted, AuthorizedReserve::Reserved(..)));
    reject_reserved(admitted).await;

    let too_large = media_row(Some(admin_user), "retained-other-owner", 1_100);
    assert_limit_refusal(
        reserve_personal(
            &pool,
            &too_large,
            admin_user,
            &admin_hash,
            UploadLimits {
                site_cap_bytes: 1_000,
                default_allowance_bytes: 500,
            },
        )
        .await,
        LimitRefusal {
            kind: LimitKind::Site,
            used_bytes: 800,
            limit_bytes: 1_000,
            file_bytes: 1_100,
        },
    );
}

#[tokio::test]
async fn lowered_allowance_refuses_new_uploads_and_keeps_files() {
    let pool = crate::test_support::pool().await;
    let (user_id, hash) = writer(&pool, "lowered-allowance").await;
    let existing = media_row(Some(user_id), "lowered-existing", 900);
    crate::media::upsert(&pool, &existing).await.unwrap();

    let row = media_row(Some(user_id), "lowered-refused", 10);
    assert_limit_refusal(
        reserve_personal(
            &pool,
            &row,
            user_id,
            &hash,
            UploadLimits {
                site_cap_bytes: 0,
                default_allowance_bytes: 500,
            },
        )
        .await,
        LimitRefusal {
            kind: LimitKind::Account,
            used_bytes: 900,
            limit_bytes: 500,
            file_bytes: 10,
        },
    );
    assert!(
        crate::media::find(&pool, &existing.filename)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        crate::media::find(&pool, &row.filename)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn admit_with_no_limits_refuses_nothing() {
    let pool = crate::test_support::pool().await;
    let row = media_row(None, "no-limits", 10 * 1_073_741_824);
    let mut tx = crate::begin_write(&pool).await.unwrap();
    assert_eq!(
        admit(&mut tx, UploadLimits::default(), &row, None)
            .await
            .unwrap(),
        None
    );
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn admit_with_no_limits_does_not_wait_for_the_site_lock() {
    let pool = crate::test_support::pool().await;
    let mut holder = pool.begin().await.unwrap();
    sqlx::query(crate::sq("SELECT pg_advisory_xact_lock($1)"))
        .bind(UPLOAD_LIMIT_LOCK_KEY)
        .execute(&mut *holder)
        .await
        .unwrap();

    let row = media_row(None, "no-limits-lock", 10);
    let mut tx = crate::begin_write(&pool).await.unwrap();
    let result = tokio::time::timeout(
        crate::test_support::HANG_LIMIT,
        admit(&mut tx, UploadLimits::default(), &row, None),
    )
    .await
    .expect("no-limit admission waited for the advisory lock")
    .unwrap();
    assert_eq!(result, None);
    drop(tx);
    holder.rollback().await.unwrap();
}

fn assert_limit_refusal(result: AuthorizedReserve, expected: LimitRefusal) {
    let AuthorizedReserve::OverLimit(actual) = result else {
        panic!("expected upload limit refusal");
    };
    assert_eq!(actual, expected);
}
