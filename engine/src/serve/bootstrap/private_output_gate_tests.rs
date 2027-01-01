//! Public-output responses must follow the shared privacy publication state.

use super::*;
use axum::body::{Body, to_bytes};
use axum::http::Request;

fn request(path: &str) -> Request<Body> {
    Request::builder().uri(path).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn private_edit_closes_public_output_on_every_server_until_safe_publication() {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("public");
    let pool = sakka_db::test_support::pool().await;
    sakka_db::test_support::seed(&pool).await;
    let stage = crate::publication::BuildGeneration::begin(&output).unwrap();
    std::fs::write(stage.path().join("index.html"), "CTF{stale_private_post}").unwrap();
    std::fs::write(stage.path().join("404.html"), "missing").unwrap();
    stage.publish().unwrap();
    let original_revision = sakka_db::build_revision::read(&pool).await.unwrap();
    let mut original = sakka_db::build_revision::guard(&pool, original_revision)
        .await
        .unwrap();
    sakka_db::build_revision::mark_published_in(&mut original, original_revision)
        .await
        .unwrap();
    original.commit().await.unwrap();

    let before = serve_public_output(pool.clone(), output.clone(), request("/")).await;
    assert_eq!(before.status(), StatusCode::OK);
    assert!(
        to_bytes(before.into_body(), 1024)
            .await
            .unwrap()
            .starts_with(b"CTF{stale_private_post}")
    );

    let mut changed = sakka_db::content_references::begin_write(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE spaces SET name='Private' WHERE slug='game'")
        .execute(&mut **changed)
        .await
        .unwrap();
    sakka_db::build_revision::mark_privacy_change_in(&mut changed)
        .await
        .unwrap();
    changed.commit().await.unwrap();

    for server_pool in [pool.clone(), pool.clone()] {
        let blocked = serve_public_output(server_pool, output.clone(), request("/")).await;
        assert_eq!(blocked.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(blocked.headers()[header::CACHE_CONTROL], "no-store");
        assert!(
            !to_bytes(blocked.into_body(), 1024)
                .await
                .unwrap()
                .windows(b"CTF{stale_private_post}".len())
                .any(|bytes| bytes == b"CTF{stale_private_post}")
        );
    }

    // A failed or stale build cannot reopen the old generation.
    let abandoned = crate::publication::BuildGeneration::begin(&output).unwrap();
    drop(abandoned);
    assert!(
        sakka_db::build_revision::guard(&pool, original_revision)
            .await
            .is_err()
    );
    assert!(
        !sakka_db::build_revision::public_pages_ready(&pool)
            .await
            .unwrap()
    );

    let safe = crate::publication::BuildGeneration::begin(&output).unwrap();
    std::fs::write(safe.path().join("index.html"), "safe").unwrap();
    std::fs::write(safe.path().join("404.html"), "missing").unwrap();
    safe.publish().unwrap();
    let current_revision = sakka_db::build_revision::read(&pool).await.unwrap();
    let mut current = sakka_db::build_revision::guard(&pool, current_revision)
        .await
        .unwrap();
    sakka_db::build_revision::mark_published_in(&mut current, current_revision)
        .await
        .unwrap();
    current.commit().await.unwrap();
    let after = serve_public_output(
        pool.clone(),
        output.clone(),
        request("/blogs/example/general/hello-world/"),
    )
    .await;
    assert_eq!(after.status(), StatusCode::NOT_FOUND);
    assert!(
        !to_bytes(after.into_body(), 1024)
            .await
            .unwrap()
            .windows(b"CTF{stale_private_post}".len())
            .any(|bytes| bytes == b"CTF{stale_private_post}")
    );

    pool.close().await;
    let unavailable = serve_public_output(pool, output, request("/")).await;
    assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(unavailable.headers()[header::CACHE_CONTROL], "no-store");
}
