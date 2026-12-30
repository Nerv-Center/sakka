//! The fence: which workers may claim a job, and when a claim stops being
//! live.

use super::fixture::{avif, grant, media, owner_readable_key, session, space, submit_key, user};
use super::*;

async fn admitted(pool: &Pool, admission: Admission<'_>) -> i64 {
    match admit(pool, admission).await.unwrap() {
        Admit::Admitted(id) => id,
        other => panic!("job was not admitted: {other:?}"),
    }
}

async fn system_job(pool: &Pool, filename: &str) -> i64 {
    admitted(pool, avif(JobAuthority::System, None, filename)).await
}

/// A `baitai` token for a new user; returns `(user, token)`.
async fn worker(pool: &Pool, name: &str, admin: bool, scope: &str) -> (i64, i64) {
    let uid = user(pool, name, admin).await;
    let token = crate::api_tokens::create(pool, uid, name, &format!("hash-{name}"), scope, None)
        .await
        .unwrap();
    (uid, token)
}

async fn exec(pool: &Pool, sql: &str) {
    sqlx::query(crate::sq(sql)).execute(pool).await.unwrap();
}

async fn status(pool: &Pool, id: i64) -> (String, Option<String>) {
    let row = get(pool, id).await.unwrap().unwrap();
    (row.status, row.last_error)
}

#[tokio::test]
async fn only_a_current_baitai_token_of_an_admin_claims() {
    let pool = test_database().await;
    media(&pool, "photo.png", None, false).await;
    let id = system_job(&pool, "photo.png").await;

    let (_, user_token) = worker(&pool, "plain", false, "baitai").await;
    let (_, wrong_scope) = worker(&pool, "scoped", true, "user").await;
    let (_, expired) = worker(&pool, "expired", true, "baitai").await;
    exec(
        &pool,
        "UPDATE api_tokens SET expires_at = 1 WHERE name = 'expired'",
    )
    .await;
    for token in [user_token, wrong_scope, expired] {
        assert!(claim_next(&pool, token, 600, &[]).await.unwrap().is_none());
    }
    assert_eq!(status(&pool, id).await.0, "pending");

    let (_, good) = worker(&pool, "good", true, "baitai").await;
    let claim = claim_next(&pool, good, 600, &[]).await.unwrap().unwrap();
    assert_eq!(claim.id, id);
}

#[tokio::test]
async fn a_job_the_workers_owner_cannot_read_stays_queued() {
    let pool = test_database().await;
    space(&pool, "vault", "private").await;
    media(&pool, "vault/photo.png", None, true).await;
    let id = system_job(&pool, "vault/photo.png").await;
    let (owner, token) = worker(&pool, "outsider", true, "baitai").await;

    assert!(claim_next(&pool, token, 600, &[]).await.unwrap().is_none());
    assert_eq!(status(&pool, id).await, ("pending".to_string(), None));

    grant(&pool, owner, "vault", "reader").await;
    let claim = claim_next(&pool, token, 600, &[]).await.unwrap().unwrap();
    assert_eq!(claim.id, id);
}

#[tokio::test]
async fn a_job_whose_creator_lost_its_authority_fails_at_claim() {
    let pool = test_database().await;
    media(&pool, "photo.png", None, false).await;
    let admin = user(&pool, "admin", true).await;
    let presented = session(&pool, admin).await;
    let id = admitted(
        &pool,
        avif(JobAuthority::Admin(admin), Some(&presented), "photo.png"),
    )
    .await;
    exec(
        &pool,
        "UPDATE users SET role = 'user' WHERE username = 'admin'",
    )
    .await;

    let (_, token) = worker(&pool, "worker", true, "baitai").await;
    let before = sakka_content::dates::now_seconds();
    assert!(claim_next(&pool, token, 600, &[]).await.unwrap().is_none());
    assert_eq!(
        status(&pool, id).await,
        ("failed".to_string(), Some(CREATOR_REVOKED.to_string()))
    );
    let ended = get(&pool, id).await.unwrap().unwrap().completed_at;
    assert!(
        ended.is_some_and(|t| (before..=sakka_content::dates::now_seconds()).contains(&t)),
        "a job failed at claim records its end time"
    );
}

#[cfg(feature = "sqlite")]
#[tokio::test]
async fn a_failure_at_claim_is_dated_after_waiting_for_the_writer() {
    let pool = test_database().await;
    media(&pool, "photo.png", None, false).await;
    let id = system_job(&pool, "photo.png").await;
    exec(&pool, "UPDATE baitai_jobs SET authority = 'unrecorded'").await;
    let (_, token) = worker(&pool, "worker", true, "baitai").await;
    let writer = crate::begin_write(&pool).await.unwrap();
    let mut claim = std::pin::pin!(claim_next(&pool, token, 600, &[]));
    // The stored timestamp is in seconds. Poll the claim before crossing
    // that boundary, while it cannot yet update the job.
    tokio::select! {
        biased;
        _ = &mut claim => panic!("a second writer finished before the first"),
        _ = tokio::time::sleep(std::time::Duration::from_millis(1100)) => {}
    }
    let released = sakka_content::dates::now_seconds();
    writer.commit().await.unwrap();
    assert!(claim.await.unwrap().is_none());
    let job = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(job.status, "failed");
    assert!(
        job.completed_at.is_some_and(|at| at >= released),
        "completion was dated before the write"
    );
}

#[tokio::test]
async fn an_unknown_authority_fails_at_claim() {
    let pool = test_database().await;
    media(&pool, "photo.png", None, false).await;
    let id = system_job(&pool, "photo.png").await;
    exec(&pool, "UPDATE baitai_jobs SET authority = 'unrecorded'").await;

    let (_, token) = worker(&pool, "worker", true, "baitai").await;
    assert!(claim_next(&pool, token, 600, &[]).await.unwrap().is_none());
    assert_eq!(status(&pool, id).await.0, "failed");
}

/// An owner-readable key reaches each space its owner can read and no other;
/// a key that lists spaces reaches only those; a key with no owner reaches
/// what an anonymous caller can read.
#[tokio::test]
async fn each_space_scope_reaches_what_it_names() {
    let pool = test_database().await;
    space(&pool, "open", "public").await;
    space(&pool, "vault", "private").await;
    space(&pool, "other", "private").await;
    media(&pool, "open/pic.png", None, false).await;
    media(&pool, "vault/pic.png", None, true).await;
    media(&pool, "other/pic.png", None, true).await;
    let owner = user(&pool, "key-owner", false).await;
    grant(&pool, owner, "vault", "reader").await;
    let readable = owner_readable_key(&pool, owner).await;
    let listed = submit_key(&pool, owner, &["vault"], false).await;
    let ownerless = owner_readable_key(&pool, owner).await;
    media(&pool, "loose.png", None, false).await;
    media(&pool, "hidden.png", None, true).await;
    sqlx::query(crate::sq(
        "UPDATE baitai_api_keys SET owner_user_id = NULL, instance_media = TRUE WHERE id = $1",
    ))
    .bind(ownerless.0)
    .execute(&pool)
    .await
    .unwrap();

    let cases = [
        (&readable, "open/pic.png", true),
        (&readable, "vault/pic.png", true),
        (&readable, "other/pic.png", false),
        (&listed, "vault/pic.png", true),
        (&listed, "open/pic.png", false),
        (&ownerless, "open/pic.png", true),
        (&ownerless, "vault/pic.png", false),
        (&ownerless, "loose.png", true),
        (&ownerless, "hidden.png", false),
        (&ownerless, "open/missing.png", false),
    ];
    for ((key, hash), filename, reaches) in cases {
        let outcome = admit(
            &pool,
            avif(JobAuthority::SubmitKey(*key), Some(hash), filename),
        )
        .await
        .unwrap();
        assert_eq!(
            matches!(outcome, Admit::Admitted(_)),
            reaches,
            "key {key}, {filename}: {outcome:?}"
        );
    }
}

/// A live claim on a job in the private `vault` space, queued by a submit key
/// whose owner can write there, claimed by a worker who can read it.
async fn live_vault_claim(pool: &Pool) -> LiveClaim {
    space(pool, "vault", "private").await;
    media(pool, "vault/photo.png", None, true).await;
    let owner = user(pool, "key-owner", false).await;
    grant(pool, owner, "vault", "author").await;
    let (key, hash) = submit_key(pool, owner, &["vault"], false).await;
    admitted(
        pool,
        avif(JobAuthority::SubmitKey(key), Some(&hash), "vault/photo.png"),
    )
    .await;
    let (worker_owner, token) = worker(pool, "worker", true, "baitai").await;
    grant(pool, worker_owner, "vault", "reader").await;
    claim_next(pool, token, 600, &[]).await.unwrap().unwrap()
}

async fn presented_again(pool: &Pool, claim: &LiveClaim) -> Option<LiveClaim> {
    let token = claim.claimed_by.unwrap();
    let claim_token = claim.claim_token.clone().unwrap();
    LiveClaim::prove(
        pool,
        Presented::Worker {
            job: claim.id,
            token,
            claim: &claim_token,
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn a_claim_stops_being_live_when_any_authority_ends() {
    let ends: [(&str, &str); 8] = [
        (
            "worker owner demoted",
            "UPDATE users SET role = 'user' WHERE username = 'worker'",
        ),
        (
            "worker owner disabled",
            "UPDATE users SET disabled = TRUE WHERE username = 'worker'",
        ),
        (
            "creator key's owner disabled",
            "UPDATE users SET disabled = TRUE WHERE username = 'key-owner'",
        ),
        (
            "worker owner loses its grant",
            "DELETE FROM space_permissions WHERE user_id = (SELECT id FROM users WHERE username = 'worker')",
        ),
        (
            "worker token expired",
            "UPDATE api_tokens SET expires_at = 1",
        ),
        (
            "creator loses its grant",
            "DELETE FROM space_permissions WHERE user_id = (SELECT id FROM users WHERE username = 'key-owner')",
        ),
        (
            "creator key revoked",
            "UPDATE baitai_api_keys SET revoked = TRUE",
        ),
        (
            "creator key leaves the space",
            "DELETE FROM baitai_api_key_spaces",
        ),
    ];
    for (end, sql) in ends {
        let pool = test_database().await;
        let claim = live_vault_claim(&pool).await;
        assert!(claim.recheck().await.unwrap(), "{end}: live before");
        exec(&pool, sql).await;
        assert!(!claim.recheck().await.unwrap(), "{end}: still live");
        assert!(
            presented_again(&pool, &claim).await.is_none(),
            "{end}: proven"
        );
        let id = claim.id;
        assert!(!claim.renew(50).await.unwrap(), "{end}: renewed");
        assert_eq!(status(&pool, id).await.0, "processing", "{end}");
    }
}

#[tokio::test]
async fn complete_and_fail_refuse_once_the_claim_is_not_live() {
    for complete in [true, false] {
        let pool = test_database().await;
        let claim = live_vault_claim(&pool).await;
        let id = claim.id;
        exec(&pool, "UPDATE baitai_api_keys SET revoked = TRUE").await;
        let acted = if complete {
            claim.complete().await.unwrap()
        } else {
            claim
                .fail(Failure {
                    summary: "boom",
                    stage: "encode",
                    exit_code: None,
                    log: "",
                    max_attempts: 3,
                })
                .await
                .unwrap()
        };
        assert!(!acted);
        let row = get(&pool, id).await.unwrap().unwrap();
        assert_eq!((row.status.as_str(), row.attempts), ("processing", 0));
    }
}

#[tokio::test]
async fn a_wrong_claim_token_proves_nothing() {
    let pool = test_database().await;
    let claim = live_vault_claim(&pool).await;
    let presented = Presented::Worker {
        job: claim.id,
        token: claim.claimed_by.unwrap(),
        claim: "not-the-claim",
    };
    assert!(LiveClaim::prove(&pool, presented).await.unwrap().is_none());
    assert!(presented_again(&pool, &claim).await.is_some());
}

#[tokio::test]
async fn a_capability_proves_only_the_claim_it_was_minted_for() {
    let pool = test_database().await;
    let claim = live_vault_claim(&pool).await;
    let id = claim.id;
    let digest = claim_digest(claim.claim_token.as_deref().unwrap());

    let proven = LiveClaim::prove(
        &pool,
        Presented::Capability {
            job: id,
            claim_digest: digest,
        },
    )
    .await
    .unwrap();
    assert!(proven.is_some());
    let wrong = claim_digest("another-claim");
    let refused = LiveClaim::prove(
        &pool,
        Presented::Capability {
            job: id,
            claim_digest: wrong,
        },
    )
    .await
    .unwrap();
    assert!(refused.is_none());

    // The lease lapses and the same worker reclaims: the old digest is dead.
    exec(&pool, "UPDATE baitai_jobs SET claimed_at = 1").await;
    let token = claim.claimed_by.unwrap();
    let again = claim_next(&pool, token, 600, &[]).await.unwrap().unwrap();
    assert_eq!(again.id, id);
    let stale = LiveClaim::prove(
        &pool,
        Presented::Capability {
            job: id,
            claim_digest: digest,
        },
    )
    .await
    .unwrap();
    assert!(stale.is_none());
}

/// A disable locks the owner and then deletes its tokens. A worker acting at
/// that moment waits for the owner without holding the token.
#[cfg(feature = "postgres")]
#[tokio::test]
async fn a_worker_waits_for_its_owner_before_locking_its_token() {
    let pool = test_database().await;
    let claim = live_vault_claim(&pool).await;
    let owner: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'worker'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut disable = pool.begin().await.unwrap();
    let holder: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *disable)
        .await
        .unwrap();
    crate::grant_authority::lock_user(&mut disable, owner)
        .await
        .unwrap();
    let renewing = tokio::spawn(async move { claim.renew(50).await });
    tokio::time::timeout(crate::test_support::HANG_LIMIT, async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
                  WHERE application_name = current_setting('application_name')
                    AND $1 = ANY(pg_blocking_pids(pid)))",
            )
            .bind(holder)
            .fetch_one(&pool)
            .await
            .unwrap();
            if waiting {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the worker never waited for its owner");
    let deleted = sqlx::query("DELETE FROM api_tokens WHERE user_id = $1")
        .bind(owner)
        .execute(&mut *disable)
        .await
        .map(|done| done.rows_affected());
    assert_eq!(
        deleted.ok(),
        Some(1),
        "the disable deadlocked with the worker"
    );
    disable.commit().await.unwrap();
    assert!(!renewing.await.unwrap().unwrap());
}
