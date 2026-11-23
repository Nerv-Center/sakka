//! Sakka's record of a job a remote hub runs: admitted like a local job,
//! never claimed locally, and able to act only while its creator holds its
//! authority and the record is in flight.

use super::fixture::{avif, grant, media, session, space, user};
use super::*;

/// An admin's encode of a private file in space `vault`, admitted for the
/// hub. Returns `(record, admin)`.
async fn hub_job(pool: &Pool) -> (i64, i64) {
    space(pool, "vault", "private").await;
    media(pool, "vault/photo.png", None, true).await;
    let admin = user(pool, "hub-admin", true).await;
    grant(pool, admin, "vault", "editor").await;
    let presented = session(pool, admin).await;
    let admission = Admission {
        route: JobRoute::Hub,
        ..avif(
            JobAuthority::Admin(admin),
            Some(&presented),
            "vault/photo.png",
        )
    };
    match admit(pool, admission).await.unwrap() {
        Admit::Admitted(id) => (id, admin),
        other => panic!("hub job was not admitted: {other:?}"),
    }
}

async fn local_worker(pool: &Pool) -> i64 {
    let uid = user(pool, "local-worker", true).await;
    grant(pool, uid, "vault", "reader").await;
    crate::api_tokens::create(pool, uid, "w", "hash-local-worker", "baitai", None)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_hub_record_is_never_claimed_locally() {
    let pool = test_database().await;
    let (id, _) = hub_job(&pool).await;
    let token = local_worker(&pool).await;

    assert!(
        claim_next(&pool, token, 600, &[]).await.unwrap().is_none(),
        "a local worker claimed a hub record before the hub accepted it"
    );
    assert!(set_hub_job_id(&pool, id, 41).await.unwrap());
    assert!(
        claim_next(&pool, token, 600, &[]).await.unwrap().is_none(),
        "a local worker claimed a hub record"
    );
    assert_eq!(get(&pool, id).await.unwrap().unwrap().status, "pending");
}

#[tokio::test]
async fn a_hub_record_acts_only_once_accepted_and_while_its_creator_holds() {
    let pool = test_database().await;
    let (id, admin) = hub_job(&pool).await;
    assert!(
        prove_hub_record(&pool, id).await.unwrap().is_none(),
        "a record the hub has not accepted acted"
    );

    assert!(set_hub_job_id(&pool, id, 41).await.unwrap());
    let record = prove_hub_record(&pool, id).await.unwrap().unwrap();
    assert_eq!(record.hub_job_id.as_deref(), Some("41"));
    assert_eq!(find_by_hub_job_id(&pool, 41).await.unwrap().unwrap().id, id);
    assert!(find_by_hub_job_id(&pool, 42).await.unwrap().is_none());

    crate::permissions::delete(&pool, admin, "vault")
        .await
        .unwrap();
    assert!(
        prove_hub_record(&pool, id).await.unwrap().is_none(),
        "the record acted after its creator lost the space"
    );
}

#[tokio::test]
async fn an_ended_hub_record_does_not_act_or_end_again() {
    let pool = test_database().await;
    let (id, _) = hub_job(&pool).await;
    assert!(set_hub_job_id(&pool, id, 41).await.unwrap());

    assert!(
        end_hub_record(&pool, id, HubEnd::Canceled, None)
            .await
            .unwrap()
    );
    assert!(!end_hub_record(&pool, id, HubEnd::Done, None).await.unwrap());
    assert!(prove_hub_record(&pool, id).await.unwrap().is_none());
    assert!(!set_hub_job_id(&pool, id, 43).await.unwrap());
    let row = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(row.status, "canceled");
    assert!(row.completed_at.is_some());
}

#[tokio::test]
async fn a_retry_requeues_a_record_only_for_the_route_it_was_admitted_for() {
    let pool = test_database().await;
    let (id, admin) = hub_job(&pool).await;
    assert!(set_hub_job_id(&pool, id, 41).await.unwrap());
    assert!(
        end_hub_record(&pool, id, HubEnd::Failed, Some("encoder crashed"))
            .await
            .unwrap()
    );
    let presented = session(&pool, admin).await;
    let retry = |route| Admission {
        retry_of: Some(id),
        route,
        ..avif(
            JobAuthority::Admin(admin),
            Some(&presented),
            "vault/photo.png",
        )
    };

    assert_eq!(
        admit(&pool, retry(JobRoute::Local)).await.unwrap(),
        Admit::Hidden,
        "a local retry took over a hub record"
    );
    assert_eq!(
        admit(&pool, retry(JobRoute::Hub)).await.unwrap(),
        Admit::Admitted(id)
    );
    let row = get(&pool, id).await.unwrap().unwrap();
    assert_eq!((row.status.as_str(), row.hub_routed), ("pending", true));
    assert_eq!(row.hub_job_id.as_deref(), Some("41"));
}
