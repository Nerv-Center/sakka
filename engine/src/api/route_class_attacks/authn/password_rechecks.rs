//! A signed-in caller guessing the account password at the two routes
//! that re-check it: `PUT /auth/password` and `DELETE /auth/totp`. A stolen
//! session can use either to learn the password, then remove TOTP with it.
//!
//! The router takes the production attempt budget of the anonymous
//! sign-in routes. Asserts that after that many wrong passwords from one
//! address, the next answers 429, as a wrong password at the sign-in form
//! does.

use axum::http::{Method, StatusCode};

use crate::api::admission_attacks::{WAN, request, session_for};
use crate::api::route_class_attacks::other::quota_pair::{ATTEMPT_BUDGET, QuotaPair, answer};
use sakka_db::users::Role;

/// Send wrong passwords to `method path` until the budget is spent, then
/// once more. A wrong password answers `wrong_status` with `wrong_message`
/// in the body; `body` builds the request body for a password.
async fn guess_until_refused(
    method: Method,
    path: &str,
    wrong_status: StatusCode,
    wrong_message: &str,
    body: impl Fn(&str) -> serde_json::Value,
) {
    let pair = QuotaPair::new("").await;
    let id = pair.user("session-holder", Role::User).await;
    let session = session_for(&pair.pool, id).await;
    for attempt in 0..ATTEMPT_BUDGET {
        let (status, reply) = answer(
            &pair.first,
            request(
                method.clone(),
                path,
                WAN,
                Some(&session),
                Some(body(&format!("wrong-{attempt}"))),
            ),
        )
        .await;
        assert!(
            status == wrong_status && reply.contains(wrong_message),
            "wrong password {attempt} at {method} {path} was not refused as a wrong password: \
             {status} {reply}"
        );
    }
    let (status, reply) = answer(
        &pair.first,
        request(
            method.clone(),
            path,
            WAN,
            Some(&session),
            Some(body("wrong-last")),
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "{method} {path} checked a password after {ATTEMPT_BUDGET} wrong ones from {WAN}: {reply}"
    );
}

#[tokio::test]
async fn password_change_guesses_are_limited_like_sign_in() {
    guess_until_refused(
        Method::PUT,
        "/auth/password",
        StatusCode::BAD_REQUEST,
        "current password is incorrect",
        |current| serde_json::json!({"current": current, "new": "Synthetic-Replacement-5521!"}),
    )
    .await;
}

#[tokio::test]
async fn totp_removal_password_guesses_are_limited_like_sign_in() {
    guess_until_refused(
        Method::DELETE,
        "/auth/totp",
        StatusCode::UNAUTHORIZED,
        "invalid password",
        |password| serde_json::json!({"password": password}),
    )
    .await;
}
