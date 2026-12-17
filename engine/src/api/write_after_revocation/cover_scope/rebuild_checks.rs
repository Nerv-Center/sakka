use super::*;

#[tokio::test]
async fn moving_media_queues_the_build_after_reference_updates() {
    assert_reference_update_build(false).await;
}

#[tokio::test]
async fn bulk_moving_media_queues_the_build_after_reference_updates() {
    assert_reference_update_build(true).await;
}

async fn assert_reference_update_build(bulk: bool) {
    let world = World::build().await;
    world.grant_space_admin(Actor::Admin, PUBLIC_SPACE).await;
    let (old, new) = if bulk {
        ("old.png", "waw-public/old.png")
    } else {
        ("waw-public/old.png", "waw-public/new.png")
    };
    world
        .seed_media(old, &solid_png(BLUE), "image/png", Actor::Writer)
        .await;
    let path = world.state.project_dir.join(format!(
        "content/{PUBLIC_SPACE}/{CATEGORY}/{}.typ",
        super::super::world::PUBLIC_POST
    ));
    let mut source = std::fs::read_to_string(&path).unwrap();
    source.push_str(&format!("\n#media(\"{old}\")\n"));
    std::fs::write(&path, source).unwrap();

    let before = world.state.build_queue.requested();
    let (started, resume) = crate::api::auth::credential_race_tests::install(
        "media-reference-admission",
        &world.state.project_dir.to_string_lossy(),
    );
    let app = world.app.clone();
    let admin = world.account(Actor::Admin).session.clone();
    let (route, payload) = if bulk {
        (
            "/admin/media/bulk-move",
            serde_json::json!({"filenames":[old], "target_space":PUBLIC_SPACE}),
        )
    } else {
        (
            "/admin/media/move",
            serde_json::json!({"from":old,"to":new}),
        )
    };
    let request =
        tokio::spawn(async move { send_json(&app, &admin, "POST", route, Some(payload)).await });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    let at_reference_update = world.state.build_queue.requested();
    resume.send(()).unwrap();
    let (status, body) = request.await.unwrap();
    assert!(status.is_success(), "move: {status} {body}");
    assert!(std::fs::read_to_string(path).unwrap().contains(new));
    assert_eq!(
        at_reference_update, before,
        "build queued before references committed"
    );
    assert_eq!(world.state.build_queue.requested(), before + 1);
}

#[tokio::test]
async fn a_partially_completed_bulk_delete_is_audited_and_rebuilt() {
    assert_partial_batch(false).await;
}

#[tokio::test]
async fn a_partially_completed_migration_is_audited_and_rebuilt() {
    assert_partial_batch(true).await;
}

async fn assert_partial_batch(migrate: bool) {
    let world = World::build().await;
    let names = ["batch-one.png", "batch-two.png"];
    for name in names {
        world
            .seed_media(name, &solid_png(BLUE), "image/png", Actor::Writer)
            .await;
    }
    let admin = world.account(Actor::Admin);
    let before = world.state.build_queue.requested();
    let (flow, route, payload, action) = if migrate {
        (
            "media-migrate-file-committed",
            "/admin/media/migrate",
            serde_json::json!({"source":"local", "destination":super::super::world::OTHER_BACKEND,"filenames":names}),
            sakka_db::audit::actions::SETTINGS_UPDATE,
        )
    } else {
        (
            "media-bulk-delete-file-committed",
            "/admin/media/bulk-delete",
            serde_json::json!({"filenames":names}),
            sakka_db::audit::actions::MEDIA_DELETE,
        )
    };
    let (started, resume) =
        crate::api::auth::credential_race_tests::install(flow, Actor::Admin.username());
    let app = world.app.clone();
    let session = admin.session.clone();
    let request =
        tokio::spawn(async move { send_json(&app, &session, "POST", route, Some(payload)).await });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();

    // The first file has already committed. End this fixture's session before
    // the next file gets authority, then let the request finish normally.
    assert_committed_batch(&world, names, migrate, action).await;
    sakka_db::sessions::delete(&world.state.pool, &admin.session)
        .await
        .unwrap();
    resume.send(()).unwrap();
    let (status, body) = request.await.unwrap();
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_committed_batch(&world, names, migrate, action).await;
    assert_eq!(world.state.build_queue.requested(), before + 1);
    wait_for_builds(&world).await;
}

async fn assert_committed_batch(world: &World, names: [&str; 2], migrate: bool, action: &str) {
    let pool = &world.state.pool;
    let first = sakka_db::media::find(pool, names[0]).await.unwrap();
    if migrate {
        assert_eq!(first.unwrap().backend, super::super::world::OTHER_BACKEND);
        let destination = world
            .state
            .backend(super::super::world::OTHER_BACKEND)
            .unwrap();
        assert!(destination.get(names[0]).await.is_ok());
        assert!(destination.get(names[1]).await.is_err());
    } else {
        assert!(first.is_none());
        assert!(
            world
                .state
                .backend("local")
                .unwrap()
                .get(names[0])
                .await
                .is_err()
        );
    }
    assert_eq!(
        sakka_db::media::find(pool, names[1])
            .await
            .unwrap()
            .unwrap()
            .backend,
        "local"
    );
    assert!(
        world
            .state
            .backend("local")
            .unwrap()
            .get(names[1])
            .await
            .is_ok()
    );
    let audit = sakka_db::audit::list(pool, 100, 0).await.unwrap();
    let rows: Vec<_> = audit
        .iter()
        .filter(|row| row.action == action && row.resource_type.as_deref() == Some("media"))
        .map(|row| (row.resource_id.as_deref(), row.user_id))
        .collect();
    assert_eq!(
        rows,
        [(Some(names[0]), Some(world.account(Actor::Admin).id))]
    );
}

#[tokio::test]
async fn a_bulk_delete_dropped_after_its_commit_still_queues_a_build() {
    assert_dropped_after_commit(Committed::BulkDelete).await;
}

#[tokio::test]
async fn a_migration_dropped_after_its_commit_still_queues_a_build() {
    assert_dropped_after_commit(Committed::Migration).await;
}

#[tokio::test]
async fn a_move_dropped_after_its_commit_still_queues_a_build() {
    assert_dropped_after_commit(Committed::Move).await;
}

#[tokio::test]
async fn a_bulk_move_dropped_after_its_commit_still_queues_a_build() {
    assert_dropped_after_commit(Committed::BulkMove).await;
}

/// The media change whose request is dropped after its commit.
#[derive(Clone, Copy)]
enum Committed {
    BulkDelete,
    Migration,
    Move,
    BulkMove,
}

/// The client leaves while a commit returns: the request future is dropped
/// there, after the database applied the commit. The media change runs in a
/// task of its own, which goes on once the pause is released.
async fn assert_dropped_after_commit(change: Committed) {
    let world = World::build().await;
    let name = match change {
        Committed::Move => format!("{PUBLIC_SPACE}/dropped-request.png"),
        _ => "dropped-request.png".to_string(),
    };
    world
        .seed_media(&name, &solid_png(BLUE), "image/png", Actor::Writer)
        .await;
    let admin = world.account(Actor::Admin);
    let before = world.state.build_queue.requested();
    let (flow, route, payload, moved_to) = match change {
        Committed::BulkDelete => (
            "media-bulk-delete-commit-returned",
            "/admin/media/bulk-delete",
            serde_json::json!({"filenames":[&name]}),
            None,
        ),
        Committed::Migration => (
            "media-migrate-commit-returned",
            "/admin/media/migrate",
            serde_json::json!({"source":"local", "destination":super::super::world::OTHER_BACKEND,"filenames":[&name]}),
            None,
        ),
        Committed::Move => {
            let to = format!("{PUBLIC_SPACE}/dropped-moved.png");
            (
                "media-move-commit-returned",
                "/admin/media/move",
                serde_json::json!({"from":&name, "to":&to}),
                Some(to),
            )
        }
        Committed::BulkMove => (
            "media-bulk-move-commit-returned",
            "/admin/media/bulk-move",
            serde_json::json!({"filenames":[&name], "target_space":PUBLIC_SPACE}),
            Some(format!("{PUBLIC_SPACE}/{name}")),
        ),
    };
    if moved_to.is_some() {
        world.grant_space_admin(Actor::Admin, PUBLIC_SPACE).await;
    }
    let (started, resume) =
        crate::api::auth::credential_race_tests::install(flow, Actor::Admin.username());
    let app = world.app.clone();
    let session = admin.session.clone();
    let request =
        tokio::spawn(async move { send_json(&app, &session, "POST", route, Some(payload)).await });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());
    drop(resume);
    let deadline = tokio::time::Instant::now() + sakka_db::test_support::HANG_LIMIT;
    while world.state.build_queue.requested() == before {
        assert!(
            tokio::time::Instant::now() < deadline,
            "no build was requested after the dropped request"
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    let row = sakka_db::media::find(&world.state.pool, &name)
        .await
        .unwrap();
    match (change, moved_to) {
        (Committed::Migration, _) => {
            assert_eq!(row.unwrap().backend, super::super::world::OTHER_BACKEND);
        }
        (_, Some(to)) => {
            assert!(row.is_none());
            let moved = sakka_db::media::find(&world.state.pool, &to).await.unwrap();
            assert!(moved.is_some(), "{to} has no media row");
        }
        (_, None) => assert!(row.is_none()),
    }
    assert_eq!(world.state.build_queue.requested(), before + 1);
    wait_for_builds(&world).await;
}
