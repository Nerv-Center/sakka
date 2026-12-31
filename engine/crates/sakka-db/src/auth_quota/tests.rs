use super::*;

const NOW: i64 = 1_800_000_000_000;
const PERIOD: std::time::Duration = std::time::Duration::from_secs(90);

async fn pools() -> (tempfile::TempDir, crate::Pool, crate::Pool) {
    let dir = tempfile::tempdir().unwrap();
    let first = crate::test_support::concurrent_pool(dir.path()).await;
    let second = crate::test_support::reopen(&first, dir.path()).await;
    (dir, first, second)
}

fn ip(last: u8) -> std::net::IpAddr {
    std::net::IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, last))
}

#[tokio::test]
async fn two_pools_share_ten_request_burst_and_isolate_ips() {
    let (_dir, first, second) = pools().await;
    for index in 0..10 {
        let pool = if index % 2 == 0 { &first } else { &second };
        assert_eq!(
            spend_at(pool, ip(11), 10, PERIOD, NOW).await.unwrap(),
            Admission::Allowed
        );
    }
    assert_eq!(
        spend_at(&second, ip(11), 10, PERIOD, NOW).await.unwrap(),
        Admission::Limited {
            retry_after: PERIOD
        }
    );
    assert_eq!(
        spend_at(&second, ip(12), 10, PERIOD, NOW).await.unwrap(),
        Admission::Allowed
    );
}

#[tokio::test]
async fn simultaneous_final_slot_has_one_winner() {
    let (_dir, first, second) = pools().await;
    for _ in 0..9 {
        assert_eq!(
            spend_at(&first, ip(21), 10, PERIOD, NOW).await.unwrap(),
            Admission::Allowed
        );
    }
    let (a, b) = tokio::join!(
        spend_at(&first, ip(21), 10, PERIOD, NOW),
        spend_at(&second, ip(21), 10, PERIOD, NOW)
    );
    let values = [a.unwrap(), b.unwrap()];
    assert_eq!(
        values.iter().filter(|v| **v == Admission::Allowed).count(),
        1
    );
    assert_eq!(
        values
            .iter()
            .filter(|v| matches!(v, Admission::Limited { .. }))
            .count(),
        1
    );
}

#[tokio::test]
async fn one_slot_refills_after_ninety_seconds() {
    let (_dir, first, _) = pools().await;
    for _ in 0..10 {
        assert_eq!(
            spend_at(&first, ip(31), 10, PERIOD, NOW).await.unwrap(),
            Admission::Allowed
        );
    }
    assert_eq!(
        spend_at(&first, ip(31), 10, PERIOD, NOW + 89_999)
            .await
            .unwrap(),
        Admission::Limited {
            retry_after: std::time::Duration::from_millis(1)
        }
    );
    assert_eq!(
        spend_at(&first, ip(31), 10, PERIOD, NOW + 90_000)
            .await
            .unwrap(),
        Admission::Allowed
    );
    assert_eq!(
        spend_at(&first, ip(31), 10, PERIOD, NOW + 90_000)
            .await
            .unwrap(),
        Admission::Limited {
            retry_after: PERIOD
        }
    );
}

#[tokio::test]
async fn malformed_future_state_fails_closed() {
    let (_dir, first, _) = pools().await;
    sqlx::query(crate::sq("INSERT INTO auth_quota(ip,tat_ms) VALUES($1,$2)"))
        .bind(ip(41).to_string())
        .bind(i64::MAX)
        .execute(&first)
        .await
        .unwrap();
    assert!(spend_at(&first, ip(41), 10, PERIOD, NOW).await.is_err());
}

#[tokio::test]
async fn cleanup_removes_only_expired_buckets() {
    let (_dir, first, _) = pools().await;
    assert_eq!(
        spend_at(&first, ip(51), 10, PERIOD, NOW).await.unwrap(),
        Admission::Allowed
    );
    assert_eq!(
        spend_at(&first, ip(52), 10, PERIOD, NOW + 100_000)
            .await
            .unwrap(),
        Admission::Allowed
    );
    assert_eq!(prune_idle_at(&first, NOW + 90_000, 100).await.unwrap(), 0);
    assert_eq!(prune_idle_at(&first, NOW + 90_001, 100).await.unwrap(), 1);
    assert_eq!(
        spend_at(&first, ip(52), 10, PERIOD, NOW + 100_000)
            .await
            .unwrap(),
        Admission::Allowed
    );
}

#[tokio::test]
async fn instance_tokens_and_sign_in_attempts_are_counted_apart() {
    let (_dir, first, second) = pools().await;
    assert_eq!(
        spend_instance_token(&first, ip(41), 1, PERIOD)
            .await
            .unwrap(),
        Admission::Allowed
    );
    assert!(matches!(
        spend_instance_token(&second, ip(41), 1, PERIOD)
            .await
            .unwrap(),
        Admission::Limited { .. }
    ));
    assert_eq!(
        spend(&second, ip(41), 1, PERIOD).await.unwrap(),
        Admission::Allowed
    );
}

/// Rows of clients that left are removed in one pass however many there are, so
/// the table does not grow while new addresses arrive faster than one batch.
#[tokio::test]
async fn cleanup_goes_on_until_no_expired_bucket_is_left() {
    let (_dir, first, _) = pools().await;
    for last in 61..66 {
        spend_at(&first, ip(last), 10, PERIOD, NOW).await.unwrap();
    }
    assert_eq!(prune_idle_at(&first, NOW + 90_001, 2).await.unwrap(), 5);
}

/// A client that spent its budget is refused while another connection writes
/// to the database and to the client's own row.
#[tokio::test]
async fn a_client_without_an_attempt_left_waits_for_no_writer() {
    let (_dir, first, second) = pools().await;
    assert_eq!(
        spend_at(&first, ip(71), 1, PERIOD, NOW).await.unwrap(),
        Admission::Allowed
    );
    let mut writer = crate::begin_write(&first).await.unwrap();
    sqlx::query(crate::sq(
        "UPDATE auth_quota SET tat_ms = tat_ms WHERE ip = $1",
    ))
    .bind(ip(71).to_string())
    .execute(&mut **writer)
    .await
    .unwrap();

    let refused = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        spend_at(&second, ip(71), 1, PERIOD, NOW),
    )
    .await
    .expect("the refusal waits for the writer")
    .unwrap();
    assert_eq!(
        refused,
        Admission::Limited {
            retry_after: PERIOD
        }
    );
    drop(writer);
}
