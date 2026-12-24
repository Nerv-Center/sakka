//! A worker's output that is refused before it was read.

use super::*;
use crate::api::rest_of_body::tests::{Client, LARGE};

#[tokio::test]
async fn an_output_without_a_claim_is_answered_after_all_of_it_was_sent() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;
    let head = Request::put("/api/v1/baitai/jobs/1/variant/avif")
        .header("authorization", format!("Bearer {raw}"))
        .body(())
        .unwrap();
    let mut client = Client::connect(&state).await;
    let (status, body) = client.exchange(&head, &vec![b'x'; LARGE]).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(body.contains("claim token is required"), "{body}");
}
