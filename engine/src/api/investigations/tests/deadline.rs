//! A wall clock that steps backwards during creation must not fail a deadline
//! the request already passed.

use super::*;

#[tokio::test]
async fn creation_keeps_the_checked_deadline_when_the_clock_steps_back() {
    let f = Fixture::new().await;
    let now = sakka_content::dates::now_seconds();
    // The handler checks the deadline at `now`. The clock then reads two
    // seconds earlier when the grant is issued.
    crate::api::investigations::clock::scripted::script([now, now - 2]);
    let (status, _, body) = f
        .send(
            Some(&f.token),
            "POST",
            "/admin/investigations",
            serde_json::json!({
                "url": "/blogs/vault/general/secret/",
                "reason": "Report 817: inspect the reported private post",
                "expires_at": now + 3600,
            }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let grant: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(grant["created_at"], now);
    assert_eq!(grant["expires_at"], now + 3600);
}
