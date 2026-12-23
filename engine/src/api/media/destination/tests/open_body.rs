//! An upload whose body stays open keeps its storage locked no longer than
//! a request may run.

use super::*;
use crate::api::media::destination::lease::DestinationLease;
use crate::api::web_config::ROUTE_TIMEOUT;
use sakka_db::test_support::HANG_LIMIT;

#[tokio::test]
async fn an_upload_that_stops_sending_releases_its_storage_at_the_route_timeout() {
    let (project, state, session) = upload_fixture().await;
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(1);
    let first = format!("{}--{BOUNDARY}\r\n", file_part("first.pdf"));
    tx.send(Ok(Bytes::from(first))).await.unwrap();
    let body = Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx));
    let app = crate::api::router(state.clone());
    let upload = tokio::spawn(async move { app.oneshot(request(&session, body)).await.unwrap() });
    tokio::time::timeout(HANG_LIMIT, async {
        while sakka_db::media::find(&state.pool, "first.pdf")
            .await
            .unwrap()
            .is_none()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the first file is stored while the request is open");
    let refused = DestinationLease::exclusive(project.path(), "local").await;
    assert_eq!(refused.unwrap_err().status(), StatusCode::CONFLICT);

    tokio::time::pause();
    let paused = tokio::time::Instant::now();
    let answer = upload.await.unwrap();
    assert_eq!(answer.status(), StatusCode::GATEWAY_TIMEOUT);
    assert!(paused.elapsed() <= ROUTE_TIMEOUT);
    DestinationLease::exclusive(project.path(), "local")
        .await
        .expect("the storage is free after the timeout");
    drop(tx);
}
