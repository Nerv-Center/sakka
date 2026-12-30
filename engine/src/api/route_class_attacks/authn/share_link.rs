//! Share links for a private post, minted by a system admin through
//! `POST /admin/posts/{space}/{category}/{slug}/share` with a lifetime in
//! hours.
//!
//! Asserts that a lifetime from one hour to the longest a link may have is
//! accepted, with an expiry in that range and a link that opens the post for
//! an anonymous reader, and that every other lifetime is refused with 400
//! and a message naming the limit, including ones whose expiry arithmetic
//! overflows. A dropped connection or a missing answer fails the test.

use axum::http::{Method, StatusCode, header};

use super::{CATEGORY, POST, SPACE, now, seed_private_post};
use crate::api::admission_attacks::{Harness, LOCAL, Reply, WAN, request};

/// The longest lifetime of a share link in hours.
pub(super) const SHARE_LINK_MAX_HOURS: u64 = 720;

pub(super) fn share_path() -> String {
    format!("/admin/posts/{SPACE}/{CATEGORY}/{POST}/share")
}

/// Ask for a link with `ttl_hours` as the harness operator. Fails the test
/// when the server drops the request or does not answer.
async fn ask(h: &Harness, ttl_hours: u64) -> Reply {
    let task = h.spawn(request(
        Method::POST,
        &share_path(),
        LOCAL,
        Some(&h.operator_session),
        Some(serde_json::json!({"ttl_hours": ttl_hours})),
    ));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, task)
        .await
        .expect("share link request finished")
        .unwrap_or_else(|error| {
            panic!("the server dropped the share link request for ttl_hours {ttl_hours}: {error}")
        })
}

/// Open a minted link as an anonymous reader from the WAN.
pub(super) async fn open(h: &Harness, url: &str) -> Reply {
    // The link is written for the server's `/api` mount; the harness router
    // is mounted without it.
    let path = url.strip_prefix("/api").unwrap_or(url);
    let mut reader = request(Method::GET, path, WAN, None, None);
    reader.headers_mut().insert(
        header::USER_AGENT,
        "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0"
            .parse()
            .unwrap(),
    );
    h.send(reader).await
}

#[tokio::test]
async fn a_share_link_lives_as_long_as_asked_up_to_the_maximum() {
    let h = Harness::new().await;
    seed_private_post(&h).await;

    for ttl_hours in [1, 24, SHARE_LINK_MAX_HOURS] {
        let before = now();
        let reply = ask(&h, ttl_hours).await;
        let after = now();
        assert_eq!(
            reply.status,
            StatusCode::OK,
            "ttl_hours {ttl_hours}: {}",
            reply.body
        );
        let link = reply.json();
        let expires_at = link["expires_at"].as_u64().expect("link expiry");
        assert!(
            (before + ttl_hours * 3600..=after + ttl_hours * 3600).contains(&expires_at),
            "ttl_hours {ttl_hours} gave a link that ends {} seconds after it was made",
            i128::from(expires_at) - i128::from(before)
        );
        let reader = open(&h, link["url"].as_str().expect("link url")).await;
        assert_eq!(
            reader.status,
            StatusCode::OK,
            "a link for {ttl_hours} hours does not open the post: {}",
            reader.body
        );
    }
}

/// Every lifetime outside the range is refused, whatever its expiry
/// arithmetic gives: the last three wrap to an hour from now, wrap to
/// sixteen seconds ago, and ask for about 114 years.
#[tokio::test]
async fn a_share_link_lifetime_outside_the_range_is_refused() {
    let h = Harness::new().await;
    seed_private_post(&h).await;

    for ttl_hours in [
        0,
        SHARE_LINK_MAX_HOURS + 1,
        1_000_000,
        5_124_095_576_030_432,
        5_124_095_576_030_431,
    ] {
        let reply = ask(&h, ttl_hours).await;
        assert!(
            reply.status == StatusCode::BAD_REQUEST
                && reply.body.contains(&SHARE_LINK_MAX_HOURS.to_string()),
            "ttl_hours {ttl_hours}: {} {}",
            reply.status,
            reply.body
        );
    }
}
