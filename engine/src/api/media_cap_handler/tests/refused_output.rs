//! An output that is refused before it was read.

use super::*;
use crate::api::rest_of_body::tests::{Client, LARGE};

#[tokio::test]
async fn an_output_without_a_free_place_is_answered_after_all_of_it_was_sent() {
    let tmp = TempDir::new().unwrap();
    let state = test_state(tmp.path()).await;
    let backend = state.default_backend.clone();
    let variant = "blog/.variants/cat.png.avif";
    let cap = bound_cap(&state, &backend, variant, CapOp::Write, now() + 3600).await;
    let slots = state.upload_semaphore.clone();
    let _busy: Vec<_> = std::iter::from_fn(|| slots.clone().try_acquire_owned().ok()).collect();
    let head = Request::put(format!("/api/media-cap/{cap}"))
        .body(())
        .unwrap();
    let mut client = Client::connect(&state).await;
    let (status, body) = client.exchange(&head, &vec![b'x'; LARGE]).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(body.contains("media upload capacity is busy"), "{body}");
}
