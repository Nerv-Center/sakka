//! The user a browser page expects its requests to run as. A page that
//! holds work for one user sends that user's id in
//! `X-Sakka-Expected-User`; a request whose credential belongs to anyone
//! else is refused with 401 before any handler runs. Requests without the
//! header are not checked. The session and its cookie are left as they are.

use crate::api::{auth, errors::user_changed_response};
use axum::http::HeaderMap;
use kiban::host::AuthFailure;

const EXPECTED_USER_HEADER: &str = "x-sakka-expected-user";

/// Refuses `user` when the request names another user in
/// `X-Sakka-Expected-User`. A value that is not exactly `user.id` in
/// decimal, or the header sent more than once, is refused too.
pub(super) fn check(headers: &HeaderMap, user: &auth::AuthUser) -> Result<(), AuthFailure> {
    let mut values = headers.get_all(EXPECTED_USER_HEADER).iter();
    let Some(value) = values.next() else {
        return Ok(());
    };
    if values.next().is_some() {
        return Err(AuthFailure::new(user_changed_response()));
    }
    let expected = user.id.to_string();
    if value.as_bytes() == expected.as_bytes() {
        Ok(())
    } else {
        Err(AuthFailure::new(user_changed_response()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::to_bytes,
        http::{HeaderValue, StatusCode},
        response::IntoResponse,
    };

    fn user() -> auth::AuthUser {
        auth::AuthUser {
            id: 7,
            username: "seven".into(),
            role: "user".into(),
        }
    }

    fn headers(value: &'static str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(EXPECTED_USER_HEADER, HeaderValue::from_static(value));
        headers
    }

    #[test]
    fn no_header_is_not_checked() {
        assert!(check(&HeaderMap::new(), &user()).is_ok());
    }

    #[test]
    fn the_named_user_passes() {
        assert!(check(&headers("7"), &user()).is_ok());
    }

    #[tokio::test]
    async fn another_user_is_refused_with_user_changed() {
        let response = check(&headers("8"), &user()).unwrap_err().into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let body: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(body["code"], "user_changed");
        assert_eq!(body["error"], "A different user is signed in.");
    }

    #[test]
    fn a_value_that_is_not_the_decimal_id_is_refused() {
        for value in ["07", "+7", "abc", "7,7"] {
            let response = check(&headers(value), &user()).unwrap_err().into_response();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{value}");
        }
    }

    #[test]
    fn a_repeated_header_is_refused() {
        let mut headers = HeaderMap::new();
        headers.append(EXPECTED_USER_HEADER, HeaderValue::from_static("7"));
        headers.append(EXPECTED_USER_HEADER, HeaderValue::from_static("7"));
        let response = check(&headers, &user()).unwrap_err().into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}
