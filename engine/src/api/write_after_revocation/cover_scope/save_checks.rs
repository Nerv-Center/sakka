use super::*;

#[tokio::test]
async fn a_new_cover_requires_an_existing_file() {
    let world = World::build().await;
    let writer = world.account(Actor::Writer).session.clone();

    let (status, body) = create_post(&world, &writer, "new-cover", MISSING_IMAGE).await;

    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"], "Media file not found");
}

#[tokio::test]
async fn saving_an_unchanged_cover_preserves_the_post_after_visibility_changes() {
    let world = World::build().await;
    let name = "waw-public/unchanged.png";
    world
        .seed_media(name, &solid_png(BLUE), "image/png", Actor::Writer)
        .await;
    let writer = world.account(Actor::Writer).session.clone();
    let (status, body) = create_post(&world, &writer, "same-cover", name).await;
    assert!(status.is_success(), "create: {status} {body}");
    wait_for_builds(&world).await;
    sakka_db::media::set_visibility(&world.state.pool, name, true)
        .await
        .unwrap();

    let (status, body) = send_json(
        &world.app,
        &writer,
        "PUT",
        &format!("/spaces/{PUBLIC_SPACE}/{CATEGORY}/posts/same-cover"),
        Some(serde_json::json!({"title": "Edited title", "cover": name})),
    )
    .await;

    assert!(status.is_success(), "save: {status} {body}");
    assert_eq!(body["cover"], name);
    assert_eq!(body["title"], "Edited title");
}

#[tokio::test]
async fn a_legacy_meta_cover_can_be_saved() {
    let world = World::build().await;
    let name = "_meta/covers/waw-public.jpg";
    world
        .seed_media(name, &solid_png(BLUE), "image/png", Actor::Writer)
        .await;
    let (status, _) = read(&world, &format!("/media/{name}"), None).await;
    assert_eq!(status, StatusCode::OK);

    let admin = world.account(Actor::Admin).session.clone();
    let (status, body) = set_space_cover(&world, &admin, name).await;

    assert!(status.is_success(), "save: {status} {body}");
    assert_eq!(body["cover"], name);
}

#[tokio::test]
async fn an_unreadable_cover_is_not_found() {
    let world = World::build().await;
    let name = "restricted-cover.png";
    world
        .seed_media(name, &solid_png(BLUE), "image/png", Actor::Writer)
        .await;
    sakka_db::media::set_visibility(&world.state.pool, name, true)
        .await
        .unwrap();
    let writer = world.account(Actor::SpaceAdmin).session.clone();

    let (status, body) = create_post(&world, &writer, "cover-selection", name).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "Media file not found");
}

#[tokio::test]
async fn a_cover_the_writer_cannot_read_answers_like_a_missing_one() {
    let world = World::build().await;
    let name = "restricted-cover.png";
    world
        .seed_media(name, &solid_png(BLUE), "image/png", Actor::Writer)
        .await;
    sakka_db::media::set_visibility(&world.state.pool, name, true)
        .await
        .unwrap();
    let existing = format!("{PRIVATE_SPACE}/existing.png");
    world
        .seed_media(&existing, &solid_png(BLUE), "image/png", Actor::Writer)
        .await;
    // A writer in the page's space who did not upload the file and holds no
    // role in the private space.
    let writer = super::public_only(&world, "waw-public-cover-writer", "author").await;

    let mut answers = Vec::new();
    for (slug, cover) in [
        ("private-cover", name.to_owned()),
        ("other-spelling-cover", "RESTRICTED-COVER.PNG".to_owned()),
        ("missing-cover", "absent-cover.png".to_owned()),
        ("other-space-existing-cover", existing.clone()),
        (
            "other-space-missing-cover",
            format!("{PRIVATE_SPACE}/missing.png"),
        ),
        ("no-space-cover", "nosuchspace/a.png".to_owned()),
    ] {
        let (status, body) = create_post(&world, &writer, slug, &cover).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{cover}: {body}");
        assert_eq!(
            body,
            serde_json::json!({"error": "Media file not found"}),
            "{cover}"
        );
        answers.push((cover, body));
    }
    for (cover, body) in &answers {
        assert_eq!(body, &answers[0].1, "{cover} answered differently");
    }
}

#[tokio::test]
async fn unchanged_missing_space_covers_can_be_kept_in_both_settings_routes() {
    let world = World::build().await;
    let name = "waw-public/retained-cover.png";
    world
        .seed_media(name, &solid_png(BLUE), "image/png", Actor::Writer)
        .await;
    let admin = world.account(Actor::Admin).session.clone();
    let (status, body) = set_space_cover(&world, &admin, name).await;
    assert!(status.is_success(), "save: {status} {body}");
    wait_for_builds(&world).await;
    world
        .state
        .backend("local")
        .unwrap()
        .delete(name)
        .await
        .unwrap();

    for (method, route) in [
        ("PUT", format!("/spaces/{PUBLIC_SPACE}")),
        ("PATCH", format!("/settings/space/{PUBLIC_SPACE}")),
    ] {
        let (status, body) = send_json(
            &world.app,
            &admin,
            method,
            &route,
            Some(serde_json::json!({"cover":name,"description":"Edited description"})),
        )
        .await;
        assert!(status.is_success(), "{method}: {status} {body}");
        let row = sakka_db::spaces::get(&world.state.pool, PUBLIC_SPACE)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.cover.as_deref(), Some(name));
        assert_eq!(row.description.as_deref(), Some("Edited description"));
        wait_for_builds(&world).await;
    }
}

#[tokio::test]
async fn a_space_cover_can_be_selected_as_its_space_becomes_public() {
    let world = World::build().await;
    world
        .seed_media(PRIVATE_IMAGE, &solid_png(BLUE), "image/png", Actor::Writer)
        .await;
    world.grant_space_admin(Actor::Admin, PRIVATE_SPACE).await;
    let admin = world.account(Actor::Admin).session.clone();
    let (status, body) = send_json(
        &world.app,
        &admin,
        "PUT",
        &format!("/spaces/{PRIVATE_SPACE}"),
        Some(serde_json::json!({"visibility":"public","cover":PRIVATE_IMAGE})),
    )
    .await;
    assert!(status.is_success(), "{status}: {body}");
    assert_eq!(body["cover"], PRIVATE_IMAGE);
}

#[tokio::test]
async fn cover_updates_require_write_authority() {
    let world = World::build().await;
    let account = world.account(Actor::Writer);
    // Retain ownership and read access to the seeded post, not write access.
    sakka_db::permissions::set(&world.state.pool, account.id, PUBLIC_SPACE, "reader")
        .await
        .unwrap();
    world
        .seed_media(PUBLIC_IMAGE, &solid_png(BLUE), "image/png", Actor::Writer)
        .await;
    // A private file another account uploaded, which this account cannot read.
    let private = "restricted-cover.png";
    world
        .seed_media(private, &solid_png(BLUE), "image/png", Actor::Admin)
        .await;
    sakka_db::media::set_visibility(&world.state.pool, private, true)
        .await
        .unwrap();
    for (method, route) in [
        (
            "PUT",
            format!(
                "/spaces/{PUBLIC_SPACE}/{CATEGORY}/posts/{}",
                super::super::world::PUBLIC_POST
            ),
        ),
        ("PATCH", format!("/settings/space/{PUBLIC_SPACE}")),
    ] {
        let (baseline, baseline_body) = send_json(
            &world.app,
            &account.session,
            method,
            &route,
            Some(serde_json::json!({})),
        )
        .await;
        for cover in [PUBLIC_IMAGE, private, MISSING_IMAGE] {
            let (status, body) = send_json(
                &world.app,
                &account.session,
                method,
                &route,
                Some(serde_json::json!({"cover":cover})),
            )
            .await;
            assert!(baseline.is_client_error());
            assert_eq!(status, baseline, "{method} {cover}: {body}");
            assert_eq!(body, baseline_body, "{method} {cover}");
        }
    }
}

/// A backend name outside the local set: its files are not under `media/`.
const REMOTE_BACKEND: &str = "s3";

/// Record a media row for `filename` on `REMOTE_BACKEND`, uploaded by
/// `owner`, with no file under `media/`.
async fn seed_remote_row(world: &World, filename: &str, private: bool, owner: Actor) {
    assert!(!world.state.local_media_backends.contains(REMOTE_BACKEND));
    sakka_db::media::upsert(
        &world.state.pool,
        &sakka_db::media::MediaRow {
            filename: filename.into(),
            content_type: "image/png".into(),
            size: 1,
            sha256: "0".repeat(64),
            uploaded_at: 1,
            uploaded_by: Some(world.account(owner).id),
            backend: REMOTE_BACKEND.into(),
            is_private: private,
            probe_json: None,
        },
    )
    .await
    .expect("remote media row");
}

#[tokio::test]
async fn a_readable_cover_on_a_remote_backend_can_be_saved() {
    let world = World::build().await;
    let name = "waw-public/remote-cover.png";
    seed_remote_row(&world, name, false, Actor::Writer).await;
    assert!(!world.state.project_dir.join("media").join(name).exists());
    let writer = world.account(Actor::Writer).session.clone();

    let (status, body) = send_json(
        &world.app,
        &writer,
        "PUT",
        &format!(
            "/spaces/{PUBLIC_SPACE}/{CATEGORY}/posts/{}",
            super::super::world::PUBLIC_POST
        ),
        Some(serde_json::json!({"cover": name})),
    )
    .await;
    assert!(status.is_success(), "PUT post: {status} {body}");
    assert_eq!(body["cover"], name);

    let admin = world.account(Actor::Admin).session.clone();
    let (status, body) = set_space_cover(&world, &admin, name).await;
    assert!(status.is_success(), "space cover: {status} {body}");
    assert_eq!(body["cover"], name);
}

/// Record a media row for `filename` on `backend`, uploaded by the writer,
/// with no file under `media/`.
async fn seed_fileless_row(world: &World, filename: &str, backend: &str, private: bool) {
    sakka_db::media::upsert(
        &world.state.pool,
        &sakka_db::media::MediaRow {
            filename: filename.into(),
            content_type: "image/webp".into(),
            size: 1,
            sha256: "0".repeat(64),
            uploaded_at: 1,
            uploaded_by: Some(world.account(Actor::Writer).id),
            backend: backend.into(),
            is_private: private,
            probe_json: None,
        },
    )
    .await
    .expect("fileless media row");
}

/// Store `filename` under `media/`, then point its row at `REMOTE_BACKEND`,
/// as a migration that keeps the source copy leaves it.
async fn seed_migrated_keeping_copy(world: &World, filename: &str, private: bool, owner: Actor) {
    world
        .seed_media(filename, &solid_png(BLUE), "image/png", owner)
        .await;
    seed_remote_row(world, filename, private, owner).await;
    // An upsert keeps an existing row's visibility.
    sakka_db::media::set_visibility(&world.state.pool, filename, private)
        .await
        .unwrap();
    assert!(
        world
            .state
            .project_dir
            .join("media")
            .join(filename)
            .exists()
    );
}

#[tokio::test]
async fn a_migrated_cover_that_kept_its_local_copy_can_be_saved() {
    let world = World::build().await;
    let name = "waw-public/kept-copy.png";
    seed_migrated_keeping_copy(&world, name, false, Actor::Writer).await;
    let writer = world.account(Actor::Writer).session.clone();

    let (status, body) = create_post(&world, &writer, "kept-copy", name).await;

    assert!(status.is_success(), "create: {status} {body}");
    assert_eq!(body["cover"], name);
}

#[tokio::test]
async fn an_unreadable_cover_on_a_remote_backend_answers_like_a_missing_one() {
    let world = World::build().await;
    // An unscoped private remote row.
    seed_remote_row(&world, "remote-private-cover.png", true, Actor::Writer).await;
    // A migrated private file that kept its local copy.
    seed_migrated_keeping_copy(&world, "kept-private.png", true, Actor::Writer).await;
    // Variant names whose original is a private remote row: in another
    // public space, and unscoped.
    crate::api::rbac_http_test::seed_space(
        &world.state.pool,
        &world.state.project_dir,
        "waw-open",
        "public",
    )
    .await;
    seed_remote_row(&world, "waw-open/x.png", true, Actor::Writer).await;
    seed_remote_row(&world, "y.png", true, Actor::Writer).await;
    // A fileless local variant row in front of a readable remote original:
    // the first candidate with a row decides, as on `/media`.
    seed_fileless_row(&world, "z.webp", "local", false).await;
    seed_remote_row(&world, "z.png", false, Actor::Writer).await;
    // A writer in the page's space who did not upload the files.
    let writer = world.account(Actor::SpaceAdmin).session.clone();
    let (status, _) = read(&world, "/media/z.webp", Some(&writer)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "/media/z.webp");

    let (missing_status, missing_body) =
        create_post(&world, &writer, "remote-missing", "absent-remote-cover.png").await;
    assert_eq!(missing_status, StatusCode::NOT_FOUND, "{missing_body}");
    assert_eq!(
        missing_body,
        serde_json::json!({"error": "Media file not found"})
    );
    for (slug, cover) in [
        ("remote-private", "remote-private-cover.png"),
        ("kept-private", "kept-private.png"),
        ("other-space-variant", "waw-open/x.webp"),
        ("plain-variant", "y.webp"),
        ("fileless-local-variant", "z.webp"),
    ] {
        let (status, body) = create_post(&world, &writer, slug, cover).await;
        assert_eq!(status, missing_status, "{cover}: {body}");
        assert_eq!(body, missing_body, "{cover}");
    }
}

#[tokio::test]
async fn a_private_remote_variant_of_the_page_space_meets_the_private_row_rule() {
    let world = World::build().await;
    seed_remote_row(&world, "waw-public/x.png", true, Actor::Writer).await;
    // A write role in the page's space reads its private files, so the
    // public page refuses the private original behind the variant.
    let writer = world.account(Actor::SpaceAdmin).session.clone();

    let (status, body) =
        create_post(&world, &writer, "page-space-variant", "waw-public/x.webp").await;

    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["error"],
        "cover 'waw-public/x.webp' is a private file and space 'waw-public' is readable by anyone"
    );
}
