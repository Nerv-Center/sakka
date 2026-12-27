//! The cover of a space and the icon of a category stay on a file that the
//! media routes rename or move, except into another space that not everyone
//! can read.

use super::*;

/// The cover, cover video and category icon that `PUBLIC_SPACE` names.
async fn named_files(world: &World) -> [Option<String>; 3] {
    let space = sakka_db::spaces::get(&world.state.pool, PUBLIC_SPACE)
        .await
        .unwrap()
        .unwrap();
    let icon = sakka_db::categories::list_all(&world.state.pool)
        .await
        .unwrap()
        .into_iter()
        .find(|row| row.space == PUBLIC_SPACE && row.slug == CATEGORY)
        .unwrap()
        .icon;
    [space.cover, space.cover_video, icon]
}

#[tokio::test]
async fn a_moved_file_stays_the_cover_and_icon_it_was() {
    let world = World::build().await;
    let old = "waw-public/before.png";
    world
        .seed_media(old, &solid_png(BLUE), "image/png", Actor::Writer)
        .await;
    world.grant_space_admin(Actor::Admin, PUBLIC_SPACE).await;
    let admin = world.account(Actor::Admin).session.clone();
    for (route, body) in [
        (
            format!("/spaces/{PUBLIC_SPACE}"),
            serde_json::json!({"cover": old, "cover_video": old}),
        ),
        (
            format!("/spaces/{PUBLIC_SPACE}/categories/{CATEGORY}"),
            serde_json::json!({"icon": old}),
        ),
    ] {
        let (status, answer) = send_json(&world.app, &admin, "PUT", &route, Some(body)).await;
        assert!(status.is_success(), "{route}: {status} {answer}");
    }
    assert_eq!(
        named_files(&world).await,
        [(); 3].map(|()| Some(old.to_owned()))
    );

    let renamed = "waw-public/after.png";
    let (status, answer) = send_json(
        &world.app,
        &admin,
        "POST",
        "/admin/media/move",
        Some(serde_json::json!({"from": old, "to": renamed})),
    )
    .await;
    assert!(status.is_success(), "rename: {status} {answer}");
    assert_eq!(
        named_files(&world).await,
        [(); 3].map(|()| Some(renamed.to_owned()))
    );

    let (status, answer) = send_json(
        &world.app,
        &admin,
        "POST",
        "/admin/media/bulk-move",
        Some(serde_json::json!({"filenames": [renamed], "target_space": ""})),
    )
    .await;
    assert!(
        status.is_success(),
        "move out of the space: {status} {answer}"
    );
    assert_eq!(
        named_files(&world).await,
        [(); 3].map(|()| Some("after.png".to_owned()))
    );

    world.grant_space_admin(Actor::Admin, PRIVATE_SPACE).await;
    let (status, answer) = send_json(
        &world.app,
        &admin,
        "POST",
        "/admin/media/bulk-move",
        Some(serde_json::json!({"filenames": ["after.png"], "target_space": PRIVATE_SPACE})),
    )
    .await;
    assert!(
        status.is_success(),
        "move into the private space: {status} {answer}"
    );
    assert_eq!(
        named_files(&world).await,
        [(); 3].map(|()| Some("after.png".to_owned()))
    );
    wait_for_builds(&world).await;
}
