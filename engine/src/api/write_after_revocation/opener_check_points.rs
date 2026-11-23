//! The authorized opener's check point sits before its write transaction,
//! so a request paused there holds no database connection or write lock.

use super::check_points;
use super::world::{Actor, World};
use axum::body::Body;
use axum::http::{Request, header};
use std::time::Duration;
use tower::ServiceExt;

const IP: &str = "203.0.113.77";

fn unblock_request(world: &World) -> Request<Body> {
    Request::builder()
        .method("DELETE")
        .uri(format!("/admin/honeypot/{IP}"))
        .header(
            header::COOKIE,
            format!("sakka_session={}", world.account(Actor::Admin).session),
        )
        .body(Body::empty())
        .expect("request")
}

#[tokio::test]
async fn the_opener_check_point_fires_outside_any_transaction() {
    let world = World::build().await;
    sakka_db::honeypot::record_hit(&world.state.pool, IP, "synthetic-crawler")
        .await
        .expect("honeypot hit");
    let counted = check_points::count(Actor::Admin.username());
    let response = world
        .app
        .clone()
        .oneshot(unblock_request(&world))
        .await
        .expect("router");
    assert!(
        response.status().is_success(),
        "control: {}",
        response.status()
    );
    let hits = counted.hits();
    drop(counted);
    let at = hits
        .iter()
        .position(|label| *label == "write_authority::begin")
        .unwrap_or_else(|| panic!("no opener check point in {hits:?}"));

    sakka_db::honeypot::record_hit(&world.state.pool, IP, "synthetic-crawler")
        .await
        .expect("honeypot hit");
    let (armed, pause) = check_points::pause_at(Actor::Admin.username(), at);
    let request = unblock_request(&world);
    let app = world.app.clone();
    let held = tokio::spawn(async move { app.oneshot(request).await.expect("router") });
    let (_, label) = tokio::time::timeout(Duration::from_secs(10), pause.started)
        .await
        .expect("request reached the opener")
        .expect("pause started");
    assert_eq!(label, "write_authority::begin");

    // The world's database has one connection: a request holding a
    // transaction here would keep this one from opening.
    let probe = tokio::time::timeout(Duration::from_secs(2), async {
        let tx = sakka_db::begin_write(&world.state.pool).await?;
        tx.commit().await
    })
    .await;
    assert!(
        matches!(probe, Ok(Ok(()))),
        "a write transaction could not open while the request was paused at the opener"
    );

    pause.resume.send(()).expect("resume");
    let response = held.await.expect("request task");
    drop(armed);
    assert!(
        response.status().is_success(),
        "released: {}",
        response.status()
    );
}
