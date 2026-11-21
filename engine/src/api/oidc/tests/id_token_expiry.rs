//! An id_token's exp claim is compared with the clock without overflowing.

fn id_token(exp: u64) -> String {
    let claims = serde_json::json!({
        "sub": "subject",
        "aud": "client",
        "nonce": "nonce",
        "exp": exp,
    });
    format!(
        "e30.{}.signature",
        super::super::base64url_encode(claims.to_string().as_bytes())
    )
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[test]
fn exp_at_the_u64_maximum_is_in_the_future() {
    let result = super::super::validate_id_token(&id_token(u64::MAX), None, "client", "nonce");
    assert_eq!(result, Ok("subject".to_owned()));
}

#[test]
fn exp_two_minutes_ago_is_expired() {
    let result = super::super::validate_id_token(&id_token(now() - 120), None, "client", "nonce");
    assert!(
        result
            .as_ref()
            .is_err_and(|error| error.starts_with("id_token expired")),
        "{result:?}"
    );
}

#[test]
fn exp_thirty_seconds_ago_is_within_the_clock_skew() {
    let result = super::super::validate_id_token(&id_token(now() - 30), None, "client", "nonce");
    assert_eq!(result, Ok("subject".to_owned()));
}
